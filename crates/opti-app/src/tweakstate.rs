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

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    changes: Vec<(String, bool)>,
    restore_point: bool,
    journal: PathBuf,
    result: PathBuf,
}

/// Застосовує зміни тут-таки (без прав адміністратора або коли вони вже є).
fn apply_here(changes: &[(String, bool)], restore_point: bool, journal_file: &Path) -> Outcome {
    let env = tweaksys::env();
    let mut sys = tweaksys::sys();
    let mut journal = Journal::load(journal_file);
    let mut outcome = Outcome::default();
    if restore_point && !changes.is_empty() && !tweaksys::sandbox() {
        if let Err(code) = tweaksys::create_restore_point("Opti") {
            outcome.restore_error = Some(format!("{code}"));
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
        outcome.merge(apply_elevated(elevated, restore_point, &journal));
    }
    outcome
}

fn apply_elevated(changes: Vec<(String, bool)>, restore_point: bool, journal: &Path) -> Outcome {
    let dir = state::data_dir();
    let request_file = dir.join("tweak-request.json");
    let result_file = dir.join("tweak-result.json");
    let _ = std::fs::remove_file(&result_file);
    let ids: Vec<(String, bool)> = changes.clone();
    let request = Request { changes, restore_point, journal: journal.to_path_buf(), result: result_file.clone() };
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
    let code = system::run_elevated(&exe, &params, 300_000);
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
    let Some(request) =
        std::fs::read_to_string(request_file).ok().and_then(|t| serde_json::from_str::<Request>(&t).ok())
    else {
        return;
    };
    let outcome = apply_here(&request.changes, request.restore_point, &request.journal);
    if let Ok(text) = serde_json::to_string(&outcome) {
        let _ = std::fs::write(&request.result, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
