//! Стан оптимізацій і їх застосування — спільне для сторінки «Оптимізація» й Головної.
//!
//! Зміни, яким потрібні права адміністратора, виконує окремий процес — той самий
//! `Opti.exe --apply-tweaks <запит.json>`, запущений через UAC. Одним запитом на всю пачку,
//! і лише на час застосування: сама програма працює без прав.

use crate::state;
use opti_core::tweaks::catalog::Tweak;
use opti_core::tweaks::engine::{self, is_recommended};
use opti_core::tweaks::{Env, Journal, Reason, TWEAKS};
use opti_win::{system, tweaksys};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FLAG: &str = "--apply-tweaks";
const REQUEST_FILE: &str = "tweak-request.json";
const RESULT_FILE: &str = "tweak-result.json";

#[derive(Debug, Clone)]
pub struct TweakState {
    pub tweak: &'static Tweak,
    pub applied: bool,
    pub available: Result<(), Reason>,
    pub recommended: bool,
}

pub fn journal_path() -> PathBuf {
    state::data_dir().join(if tweaksys::sandbox() { "backup-sandbox.json" } else { "backup.json" })
}

/// Стан усіх оптимізацій. Кілька десятків читань реєстру й один запуск `powercfg` —
/// ~100 мс, тож викликати з фонового потоку.
pub fn scan() -> (Env, Vec<TweakState>) {
    let env = tweaksys::env();
    let mut sys = tweaksys::sys();
    let journal = Journal::load(&journal_path());
    let states = TWEAKS
        .iter()
        .map(|t| TweakState {
            tweak: t,
            applied: engine::state(t, sys.as_mut(), &env, &journal),
            available: engine::available(t, sys.as_ref(), &env),
            recommended: is_recommended(t, &env),
        })
        .collect();
    (env, states)
}

/// (застосовано рекомендованих, усього доступних рекомендованих) — для оцінки на Головній.
pub fn recommended_progress(states: &[TweakState]) -> (u32, u32) {
    let rec: Vec<_> = states.iter().filter(|s| s.recommended && s.available.is_ok()).collect();
    (rec.iter().filter(|s| s.applied).count() as u32, rec.len() as u32)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    /// Застосовані зміни: (id, увімкнено).
    pub done: Vec<(String, bool)>,
    /// Помилки: (id, текст).
    pub errors: Vec<(String, String)>,
    /// `Some(текст)` — точку відновлення не створено.
    pub restore_error: Option<String>,
    /// Користувач відмовився в запиті UAC.
    pub cancelled: bool,
}

impl Outcome {
    fn merge(&mut self, other: Outcome) {
        self.done.extend(other.done);
        self.errors.extend(other.errors);
        self.restore_error = self.restore_error.take().or(other.restore_error);
        self.cancelled |= other.cancelled;
    }
}

/// Запит до виконавця. Шляхів у ньому навмисно немає: файл лежить у теці користувача, і будь-яка
/// його програма могла б підставити шлях, куди виконавець з правами адміністратора щось запише.
#[derive(Debug, Serialize, Deserialize)]
struct Request {
    changes: Vec<(String, bool)>,
    restore_point: bool,
}

/// Тека запиту до виконавця з правами — спільна перевірка для всіх виконавців: файл зветься
/// `name` і лежить у теці даних Opti (`data_dir` або будь-яка `…\Opti\v3` — у виконавця
/// з іншим обліковим записом тека інша). Інакше `None`.
pub(crate) fn request_dir<'a>(request_file: &'a Path, name: &str, data_dir: &Path) -> Option<&'a Path> {
    let name_ok = request_file.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    let dir = request_file.parent()?;
    let tail: Vec<String> =
        dir.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let dir_ok = dir == data_dir || tail == ["v3", "opti"];
    (name_ok && dir_ok).then_some(dir)
}

/// Журнал і файл результату для виконавця: лише поруч із запитом (див. [`request_dir`]).
fn helper_paths(request_file: &Path, data_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = request_dir(request_file, REQUEST_FILE, data_dir)?;
    let journal_name = journal_path().file_name()?.to_os_string();
    Some((dir.join(journal_name), dir.join(RESULT_FILE)))
}

/// Застосовує зміни тут-таки (без прав адміністратора або коли вони вже є).
fn apply_here(changes: &[(String, bool)], restore_point: bool, journal_file: &Path) -> Outcome {
    let env = tweaksys::env();
    let mut sys = tweaksys::sys();
    let mut outcome = Outcome::default();
    // Журнал не прочитався — нічого не змінюємо: його перезапис стер би дані для відкату.
    let mut journal = match Journal::load_checked(journal_file) {
        Ok(journal) => journal,
        Err(e) => {
            outcome.errors = changes.iter().map(|(id, _)| (id.clone(), e.clone())).collect();
            return outcome;
        }
    };
    let mut point = None;
    if restore_point && !changes.is_empty() && !tweaksys::sandbox() {
        match tweaksys::create_restore_point("Opti") {
            Ok(sequence) => point = Some(sequence),
            Err(code) => outcome.restore_error = Some(format!("{code}")),
        }
    }
    for (id, on) in changes {
        let Some(t) = opti_core::tweaks::catalog::tweak(id) else { continue };
        let result = if *on {
            engine::apply(t, sys.as_mut(), &env, &mut journal)
        } else {
            engine::revert(t, sys.as_mut(), &env, &mut journal)
        };
        // Журнал — після кожної зміни: якщо процес обірветься, відкат усе одно знатиме, що повертати.
        let _ = journal.save(journal_file);
        match result {
            Ok(()) => outcome.done.push((id.clone(), *on)),
            Err(e) => outcome.errors.push((id.clone(), e)),
        }
    }
    // Точку відновлення закриваємо після всіх змін: так вимагає Windows.
    if let Some(sequence) = point {
        tweaksys::end_restore_point(sequence);
    }
    state::log(&format!("tweaks: done {:?} errors {:?}", outcome.done, outcome.errors));
    outcome
}

/// Застосовує зміни: звичайні — тут, ті, що потребують прав, — через виконавця з UAC.
/// Блокує, тож викликати з фонового потоку.
pub fn apply(changes: Vec<(String, bool)>, restore_point: bool) -> Outcome {
    let env = tweaksys::env();
    let needs_admin = |id: &str| opti_core::tweaks::catalog::tweak(id).is_some_and(|t| t.admin) && !env.admin;
    let (elevated, here): (Vec<_>, Vec<_>) = changes.into_iter().partition(|(id, _)| needs_admin(id));
    let journal = journal_path();
    // Точку відновлення може створити лише адміністратор: або ми, або виконавець.
    let mut outcome = apply_here(&here, restore_point && env.admin, &journal);
    if !elevated.is_empty() {
        outcome.merge(apply_elevated(elevated, restore_point));
    }
    outcome
}

/// Виконавець сам бере журнал поруч із запитом (див. [`helper_paths`]), тобто `journal_path()`.
fn apply_elevated(changes: Vec<(String, bool)>, restore_point: bool) -> Outcome {
    let dir = state::data_dir();
    let request_file = dir.join(REQUEST_FILE);
    let result_file = dir.join(RESULT_FILE);
    let _ = std::fs::remove_file(&result_file);
    let ids: Vec<(String, bool)> = changes.clone();
    let request = Request { changes, restore_point };
    let failed = |text: &str| Outcome {
        errors: ids.iter().map(|(id, _)| (id.clone(), text.to_string())).collect(),
        ..Default::default()
    };
    let Ok(text) = serde_json::to_string(&request) else { return failed("request") };
    if std::fs::write(&request_file, text).is_err() {
        return failed("request");
    }
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let params = format!("{FLAG} \"{}\"", request_file.to_string_lossy());
    state::log(&format!("tweaks: elevated {:?}", ids));
    // Без обмеження: інакше після тайм-ауту виконавець ще працював би, а інтерфейс уже вважав би все завершеним.
    // Викликається з фонового потоку (`tweakpage::apply`), тож інтерфейс не блокується.
    let code = system::run_elevated(&exe, &params, system::WAIT_FOREVER);
    let _ = std::fs::remove_file(&request_file);
    match code {
        None => Outcome { cancelled: true, ..Default::default() },
        Some(_) => {
            let outcome = std::fs::read_to_string(&result_file)
                .ok()
                .and_then(|t| serde_json::from_str::<Outcome>(&t).ok())
                .unwrap_or_else(|| failed("no result"));
            let _ = std::fs::remove_file(&result_file);
            outcome
        }
    }
}

/// Тіло виконавця (`Opti.exe --apply-tweaks <запит.json>`), запущеного з правами адміністратора.
pub fn run_helper(request_file: &str) {
    let Some((journal, result)) = helper_paths(Path::new(request_file), &state::data_dir()) else {
        state::log(&format!("tweaks: helper refused a request outside the data folder: {request_file}"));
        return;
    };
    let Some(request) =
        std::fs::read_to_string(request_file).ok().and_then(|t| serde_json::from_str::<Request>(&t).ok())
    else {
        return;
    };
    let outcome = apply_here(&request.changes, request.restore_point, &journal);
    if let Ok(text) = serde_json::to_string(&outcome) {
        let _ = std::fs::write(&result, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_paths_accept_only_the_data_folder() {
        let data = Path::new(r"C:\Users\u\AppData\Local\Opti\v3");
        let journal = journal_path().file_name().expect("ім'я").to_os_string();
        let paths = helper_paths(&data.join(REQUEST_FILE), data).expect("тека даних");
        assert_eq!(paths, (data.join(&journal), data.join(RESULT_FILE)));
        // Тека даних іншого облікового запису (UAC з іншим адміністратором).
        let other = Path::new(r"C:\Users\admin\AppData\Local\Opti\v3");
        assert!(helper_paths(&other.join(REQUEST_FILE), data).is_some());
        assert!(helper_paths(&data.join("evil.json"), data).is_none());
        assert!(helper_paths(Path::new(r"C:\Windows\System32\tweak-request.json"), data).is_none());
    }

    #[test]
    fn outcomes_merge_errors_and_cancellation() {
        let mut a = Outcome { done: vec![("a".into(), true)], ..Default::default() };
        a.merge(Outcome { errors: vec![("b".into(), "x".into())], cancelled: true, ..Default::default() });
        assert_eq!(a.done.len(), 1);
        assert_eq!(a.errors.len(), 1);
        assert!(a.cancelled);
    }

    #[test]
    fn progress_counts_only_available_recommended_tweaks() {
        let t = |id| opti_core::tweaks::catalog::tweak(id).expect("є");
        let states = vec![
            TweakState { tweak: t("menu_delay"), applied: true, available: Ok(()), recommended: true },
            TweakState { tweak: t("ads"), applied: false, available: Ok(()), recommended: true },
            TweakState { tweak: t("recall"), applied: false, available: Err(Reason::NewerWindows), recommended: true },
            TweakState { tweak: t("dark_mode"), applied: true, available: Ok(()), recommended: false },
        ];
        assert_eq!(recommended_progress(&states), (1, 2));
    }
}
