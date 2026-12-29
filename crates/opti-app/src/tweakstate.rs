//! Стан оптимізацій і їх застосування — спільне для сторінки «Оптимізація» й Головної.
//!
//! Зміни, яким потрібні права адміністратора, виконує окремий процес — той самий
//! `Opti.exe --apply-tweaks <файл результату> <запит>`, запущений через UAC. Одним запитом на всю
//! пачку, і лише на час застосування: сама програма працює без прав.

use crate::{helperfile, state};
use opti_core::tweaks::catalog::{Kind, Tweak};
use opti_core::tweaks::engine::{self, is_recommended};
use opti_core::tweaks::{Env, Journal, Reason, TWEAKS};
use opti_win::{system, tweaksys};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const FLAG: &str = "--apply-tweaks";
const RESULT_FILE: &str = "tweak-result.json";

#[derive(Debug, Clone)]
pub struct TweakState {
    pub tweak: &'static Tweak,
    pub applied: bool,
    pub partial: bool,
    pub available: Result<(), Reason>,
    pub recommended: bool,
}

impl TweakState {
    /// Діє лише частина значень реєстру: решти не знала стара версія Opti або відкат зупинився
    /// посередині. Зміну можна й доповнити, і вимкнути.
    pub fn has_partial_values(&self) -> bool {
        self.partial && matches!(self.tweak.kind, Kind::Reg(_) | Kind::Ucpd(_))
    }

    /// Чи є що робити, щоб дійти до стану `want`.
    pub fn needs_change(&self, want: bool) -> bool {
        self.applied != want || (want && self.has_partial_values())
    }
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
        .map(|t| {
            let applied = engine::state(t, sys.as_mut(), &env, &journal);
            TweakState {
                tweak: t,
                applied,
                partial: engine::is_partial(t, sys.as_ref(), &env, &journal, applied),
                available: engine::available(t, sys.as_ref(), &env),
                recommended: is_recommended(t, &env),
            }
        })
        .collect();
    (env, states)
}

/// (застосовано рекомендованих, усього доступних рекомендованих) — для оцінки на Головній.
pub fn recommended_progress(states: &[TweakState]) -> (u32, u32) {
    let rec: Vec<_> = states.iter().filter(|s| s.recommended && s.available.is_ok()).collect();
    (rec.iter().filter(|s| s.applied && !s.partial).count() as u32, rec.len() as u32)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    /// Застосовані зміни: (id, увімкнено).
    pub done: Vec<(String, bool)>,
    /// Помилки: (id, текст).
    pub errors: Vec<(String, String)>,
    pub journal_save_failed: bool,
    /// `Some(текст)` — точку відновлення не створено.
    pub restore_error: Option<String>,
    /// Користувач відмовився в запиті UAC.
    pub cancelled: bool,
}

impl Outcome {
    fn apply_changes(
        &mut self,
        changes: &[(String, bool)],
        journal: &mut Journal,
        mut change: impl FnMut(&Tweak, bool, &mut Journal) -> Result<(), String>,
    ) {
        for (id, on) in changes {
            let Some(t) = opti_core::tweaks::catalog::tweak(id) else { continue };
            let result = change(t, *on, journal);
            if journal.save_failed {
                if let Err(error) = result {
                    self.errors.push((id.clone(), error));
                }
                self.journal_save_failed = true;
                break;
            }
            if let Err(e) = journal.flush() {
                let error = result.err().map(|msg| format!("{msg}; ")).unwrap_or_default();
                self.errors.push((id.clone(), format!("{error}{e}")));
                self.journal_save_failed = true;
                break;
            }
            match result {
                Ok(()) => self.done.push((id.clone(), *on)),
                Err(e) => self.errors.push((id.clone(), e)),
            }
        }
    }

    fn merge(&mut self, other: Outcome) {
        self.done.extend(other.done);
        self.errors.extend(other.errors);
        self.journal_save_failed |= other.journal_save_failed;
        self.restore_error = self.restore_error.take().or(other.restore_error);
        self.cancelled |= other.cancelled;
    }
}

/// Запит до виконавця — у його командному рядку (див. [`helperfile::encode`]). Шляхів у ньому
/// навмисно немає: виконавець з правами адміністратора пише лише в теку даних.
#[derive(Debug, Serialize, Deserialize)]
struct Request {
    changes: Vec<(String, bool)>,
    restore_point: bool,
    /// Чий `HKCU` змінювати: в UAC міг увійти інший адміністратор.
    user: String,
}

/// Атрибут `FILE_ATTRIBUTE_REPARSE_POINT`: з'єднання (junction) або символьне посилання.
const REPARSE_POINT: u32 = 0x400;
/// Скільки останніх тек шляху запиту перевіряти на посилання: `v3`, `Opti`, `Local`, `AppData`
/// і сам профіль — усе, що користувач може підмінити без прав адміністратора.
const CHECKED_LEVELS: usize = 5;

/// Тека файлу результату виконавця з правами — спільна перевірка для всіх виконавців: файл зветься
/// `name` і лежить у теці даних Opti (`data_dir` або будь-яка `…\Opti\v3` — у виконавця
/// з іншим обліковим записом тека інша). Повертає справжній шлях теки, інакше `None`.
///
/// Тека належить користувачеві, тож будь-яка його програма могла б підмінити її посиланням
/// (наприклад, на `\RPC Control`), і виконавець записав би результат і резервні копії
/// куди завгодно. Тому жодна з останніх тек шляху не може бути посиланням, а справжній шлях
/// після розкриття — так само тека даних.
pub(crate) fn helper_dir(file: &Path, name: &str, data_dir: &Path) -> Option<PathBuf> {
    let name_ok = file.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    let dir = file.parent()?;
    if !name_ok || dir.ancestors().take(CHECKED_LEVELS).any(is_reparse_point) {
        return None;
    }
    let real = dir.canonicalize().ok()?;
    let tail: Vec<String> =
        real.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let dir_ok = data_dir.canonicalize().is_ok_and(|data| data == real) || tail == ["v3", "opti"];
    dir_ok.then_some(real)
}

/// Чи це з'єднання або символьне посилання (а не звичайна тека чи файл).
pub(crate) fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_attributes() & REPARSE_POINT != 0)
}

/// Пише файл виконавця з правами наново: старий файл (або посилання на його місці) видаляється,
/// а новий лише створюється — запис не піде за посиланням, підставленим замість файлу.
pub(crate) fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    remove_result(path)?;
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(text.as_bytes())
}

/// Запускає виконавця з правами й читає його відповідь; файл відповіді прибирає до й після.
/// Старий файл не прибирається — виконавця не запускаємо: давній успіх здався б новою відповіддю.
pub(crate) fn ask_helper(
    result_file: &Path,
    launch: impl FnOnce() -> system::Launch,
) -> (system::Launch, Option<String>) {
    if let Err(e) = remove_result(result_file) {
        state::log(&format!("helper not started, the old result stays: {result_file:?}: {e}"));
        return (system::Launch::Failed(e.raw_os_error().unwrap_or_default() as u32), None);
    }
    let launch = launch();
    let text = std::fs::read_to_string(result_file).ok();
    let _ = remove_result(result_file);
    (launch, text)
}

/// Прибирає файл результату; відсутній — не помилка.
fn remove_result(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Журнал і файл результату для виконавця: лише в теці даних (див. [`helper_dir`]).
fn helper_paths(result_file: &Path, data_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = helper_dir(result_file, RESULT_FILE, data_dir)?;
    let journal_name = journal_path().file_name()?.to_os_string();
    Some((dir.join(journal_name), dir.join(RESULT_FILE)))
}

/// Застосовує зміни тут-таки (без прав адміністратора або коли вони вже є).
fn apply_here(changes: &[(String, bool)], restore_point: bool, journal_file: &Path) -> Outcome {
    let mut sys = tweaksys::sys();
    let mut outcome = Outcome::default();
    // Журнал не прочитався — нічого не змінюємо: його перезапис стер би дані для відкату.
    let mut journal = match Journal::load_checked(journal_file) {
        Ok(journal) => journal,
        Err(e) => {
            outcome.errors = changes.iter().map(|(id, _)| (id.clone(), e.clone())).collect();
            outcome.restore_error = restore_point.then_some(e);
            return outcome;
        }
    };
    let mut point = None;
    if restore_point && !tweaksys::sandbox() {
        match opti_win::health::begin_protected_change() {
            Ok(sequence) => point = Some(sequence),
            // Захист системи буває вимкнений: зміни має чим відкотити журнал, а про точку скаже підсумок.
            Err(code) => outcome.restore_error = Some(format!("{code:?}")),
        }
    }
    let mut env = tweaksys::env();
    outcome.apply_changes(changes, &mut journal, |t, on, journal| {
        if on && matches!(t.kind, opti_core::tweaks::catalog::Kind::Services(_, Some(_))) {
            env.hardware = Some(tweaksys::hardware());
        }
        if on {
            engine::apply(t, sys.as_mut(), &env, journal)
        } else {
            engine::revert(t, sys.as_mut(), &env, journal)
        }
    });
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
    let journal = journal_path();
    let outcome = apply_batch(
        changes,
        restore_point,
        tweaksys::env().admin,
        |changes, point| apply_here(changes, point, &journal),
        apply_elevated,
    );
    if outcome.done.iter().any(|(id, _)| id == "power_plan") {
        crate::play::power_chosen_by_user();
    }
    outcome
}

fn apply_batch(
    changes: Vec<(String, bool)>,
    restore_point: bool,
    admin: bool,
    local: impl FnOnce(&[(String, bool)], bool) -> Outcome,
    elevate: impl FnOnce(Vec<(String, bool)>, bool) -> Outcome,
) -> Outcome {
    if changes.is_empty() {
        return Outcome::default();
    }
    let needs_admin = |id: &str| opti_core::tweaks::catalog::tweak(id).is_some_and(|t| t.admin) && !admin;
    let (elevated, here): (Vec<_>, Vec<_>) = changes.into_iter().partition(|(id, _)| needs_admin(id));
    // Навіть для суто локальних змін виконавець спершу створює точку. HKCU змінюємо самі.
    if restore_point && !admin {
        let mut outcome = elevate(elevated, true);
        if !here.is_empty() && !outcome.cancelled && !outcome.journal_save_failed {
            outcome.merge(local(&here, false));
        }
        return outcome;
    }
    let mut outcome = local(&here, restore_point);
    if !outcome.journal_save_failed && !elevated.is_empty() {
        outcome.merge(elevate(elevated, false));
    }
    outcome
}

/// Виконавець сам бере журнал поруч із файлом результату (див. [`helper_paths`]), тобто `journal_path()`.
fn apply_elevated(changes: Vec<(String, bool)>, restore_point: bool) -> Outcome {
    let result_file = state::data_dir().join(RESULT_FILE);
    let ids: Vec<(String, bool)> = changes.clone();
    let failed = |text: &str| Outcome {
        errors: ids.iter().map(|(id, _)| (id.clone(), text.to_string())).collect(),
        restore_error: restore_point.then(|| text.to_string()),
        ..Default::default()
    };
    let Some(user) = tweaksys::user_sid() else { return failed("user SID") };
    let request = Request { changes, restore_point, user };
    let Some(arg) = helperfile::encode(&request) else { return failed("request") };
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let params = format!("{FLAG} \"{}\" {arg}", result_file.to_string_lossy());
    state::log(&format!("tweaks: elevated {:?}", ids));
    // Без обмеження: інакше після тайм-ауту виконавець ще працював би, а інтерфейс уже вважав би все завершеним.
    // Викликається з фонового потоку (`tweakpage::apply`), тож інтерфейс не блокується.
    let (launch, text) = ask_helper(&result_file, || system::launch_elevated(&exe, &params, system::WAIT_FOREVER));
    match launch {
        system::Launch::Cancelled => Outcome { cancelled: true, ..Default::default() },
        system::Launch::Failed(_) | system::Launch::Exited(1..) => failed("helper"),
        system::Launch::Exited(0) => {
            text.and_then(|t| serde_json::from_str::<Outcome>(&t).ok()).unwrap_or_else(|| failed("no result"))
        }
    }
}

/// Тіло виконавця (`Opti.exe --apply-tweaks <файл результату> <запит>`), запущеного з правами
/// адміністратора. `Err` — результату не записано: процес завершується з помилкою.
pub fn run_helper(result_file: &str, request: &str) -> std::io::Result<()> {
    let Some((journal, result)) = helper_paths(Path::new(result_file), &state::data_dir()) else {
        state::log(&format!("tweaks: helper refused a result file outside the data folder: {result_file}"));
        return Err(ErrorKind::PermissionDenied.into());
    };
    let Some(request) = helperfile::decode::<Request>(request) else { return Err(ErrorKind::InvalidInput.into()) };
    let outcome = match tweaksys::use_registry_of(&request.user) {
        Ok(()) => apply_here(&request.changes, request.restore_point, &journal),
        // Краще нічого не змінити, ніж змінити налаштування іншого користувача.
        Err(code) => Outcome {
            errors: request.changes.iter().map(|(id, _)| (id.clone(), format!("HKCU: {code}"))).collect(),
            restore_error: request.restore_point.then(|| format!("HKCU: {code}")),
            ..Default::default()
        },
    };
    write_new(&result, &serde_json::to_string(&outcome)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Тимчасова тека тесту; прибирається й тоді, коли тест упав.
    pub(crate) struct TempDir(pub(crate) PathBuf);

    impl TempDir {
        pub(crate) fn new(test: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("opti-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("тимчасова тека");
            TempDir(dir)
        }

        /// Тека всередині (створюється разом із проміжними).
        pub(crate) fn folder(&self, path: &str) -> PathBuf {
            let dir = self.0.join(path);
            std::fs::create_dir_all(&dir).expect("тека");
            dir
        }

        /// З'єднання (junction) `link` → `target`: його може створити будь-яка програма без прав.
        pub(crate) fn junction(&self, link: &str, target: &Path) -> PathBuf {
            let link = self.0.join(link);
            std::fs::create_dir_all(link.parent().expect("батьківська тека")).expect("тека");
            let status = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("mklink");
            assert!(status.success(), "mklink /J {link:?}");
            link
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // `remove_dir_all` прибирає з'єднання, не заходячи в них.
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn helper_paths_accept_only_the_data_folder() {
        let temp = TempDir::new("tweak-helper-paths");
        let data = temp.folder(r"u\AppData\Local\Opti\v3");
        let real = data.canonicalize().expect("справжній шлях");
        let journal = journal_path().file_name().expect("ім'я").to_os_string();
        let paths = helper_paths(&data.join(RESULT_FILE), &data).expect("тека даних");
        assert_eq!(paths, (real.join(&journal), real.join(RESULT_FILE)));
        // Тека даних іншого облікового запису (UAC з іншим адміністратором).
        let other = temp.folder(r"admin\AppData\Local\Opti\v3");
        assert!(helper_paths(&other.join(RESULT_FILE), &data).is_some());
        assert!(helper_paths(&data.join("evil.json"), &data).is_none());
        assert!(helper_paths(Path::new(r"C:\Windows\System32\tweak-result.json"), &data).is_none());
        // Теки немає.
        assert!(helper_paths(&temp.0.join(r"x\Opti\v3").join(RESULT_FILE), &data).is_none());
    }

    #[test]
    fn helper_dir_rejects_reparse_points() {
        let temp = TempDir::new("tweak-reparse");
        let target = temp.folder("target");
        // Звичайна тека з довільним ім'ям проходить, лише коли це сама тека даних.
        assert_eq!(helper_dir(&target.join(RESULT_FILE), RESULT_FILE, &target), target.canonicalize().ok());
        let other = temp.folder("other");
        assert!(helper_dir(&target.join(RESULT_FILE), RESULT_FILE, &other).is_none());
        // З'єднання замість `v3`, замість `Opti` (тоді `v3` — звичайна тека за ним) і замість самої теки даних.
        for (link, below) in [(r"a\Opti\v3", ""), (r"b\Opti", "v3"), ("c", "")] {
            let link = temp.junction(link, &target);
            let dir = if below.is_empty() { link } else { link.join(below) };
            std::fs::create_dir_all(&dir).expect("тека за посиланням");
            for data in [&dir, &target] {
                assert!(helper_dir(&dir.join(RESULT_FILE), RESULT_FILE, data).is_none(), "{dir:?} / {data:?}");
            }
        }
    }

    #[test]
    fn write_new_replaces_the_old_file_and_refuses_a_link() {
        let temp = TempDir::new("tweak-write-new");
        let file = temp.0.join(RESULT_FILE);
        std::fs::write(&file, "старий").expect("старий файл");
        write_new(&file, "новий").expect("запис");
        assert_eq!(std::fs::read_to_string(&file).expect("файл"), "новий");
        // На місці файлу — з'єднання з текою: запис не проходить крізь нього.
        let target = temp.folder("target");
        let link = temp.junction("link.json", &target);
        assert!(write_new(&link, "x").is_err());
        assert_eq!(std::fs::read_dir(&target).expect("тека").count(), 0);
    }

    /// Файл, який інша програма тримає відкритим і не дає видалити.
    pub(crate) fn locked(path: &Path, text: &str) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        std::fs::write(path, text).expect("файл");
        std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path).expect("відкрито")
    }

    #[test]
    fn an_old_answer_is_never_taken_for_the_new_one() {
        use system::Launch;
        let temp = TempDir::new("tweak-ask");
        let file = temp.0.join(RESULT_FILE);
        let held = locked(&file, "старий");
        let answer = ask_helper(&file, || panic!("старий результат лишився, а виконавця запущено"));
        assert_eq!(answer, (Launch::Failed(32), None));
        drop(held);
        // Старий файл прибрано до запуску: виконавець, що нічого не записав, лишився без відповіді.
        assert_eq!(ask_helper(&file, || Launch::Exited(0)), (Launch::Exited(0), None));
        let write = || {
            std::fs::write(&file, "новий").expect("запис");
            Launch::Exited(0)
        };
        assert_eq!(ask_helper(&file, write), (Launch::Exited(0), Some("новий".into())));
        assert!(!file.exists());
        // Теки даних ще немає — не перешкода.
        assert_eq!(ask_helper(&temp.0.join("none").join(RESULT_FILE), || Launch::Cancelled).0, Launch::Cancelled);
    }

    #[test]
    fn helper_fails_when_it_cannot_write_the_result() {
        let temp = TempDir::new("tweak-helper-write");
        let file = temp.folder(r"Opti\v3").join(RESULT_FILE);
        let path = file.to_string_lossy();
        // Такого користувача немає: виконавець нічого не змінює, лише пише про це.
        let user = "S-1-5-21-0-0-0-1".to_string();
        let request = Request { changes: Vec::new(), restore_point: false, user };
        let request = helperfile::encode(&request).expect("запит");
        let held = locked(&file, "старий");
        assert!(run_helper(&path, &request).is_err());
        drop(held);
        assert!(run_helper(&path, &request).is_ok());
        assert!(serde_json::from_str::<Outcome>(&std::fs::read_to_string(&file).expect("результат")).is_ok());
        assert!(run_helper(&path, "7b7d").is_err(), "не той запит");
        assert!(run_helper(r"C:\Windows\tweak-result.json", &request).is_err(), "чужа тека");
    }

    #[test]
    fn failed_journal_save_stops_the_batch() {
        let dir = TempDir::new("journal-save");
        let path = dir.0.join("backup.json");
        dir.folder("backup.json.tmp");
        let changes = [("menu_delay".to_string(), true), ("menu_delay".to_string(), false)];
        let mut outcome = Outcome::default();
        let mut calls = Vec::new();
        outcome.apply_changes(&changes, &mut Journal::load_checked(&path).expect("журнал"), |t, on, journal| {
            calls.push(on);
            journal.set(t.id, serde_json::json!(on));
            Ok(())
        });
        assert_eq!(calls, [true]);
        assert!(outcome.done.is_empty());
        assert!(outcome.journal_save_failed);
        assert_eq!(outcome.errors[0].0, "menu_delay");
    }

    #[test]
    fn a_restore_point_precedes_user_changes_even_without_admin_tweaks() {
        for mixed in [false, true] {
            let mut changes = vec![("menu_delay".into(), true)];
            if mixed {
                changes.push(("widgets".into(), true));
            }
            let point = std::cell::Cell::new(false);
            let outcome = apply_batch(
                changes,
                true,
                false,
                |local, restore| {
                    assert!(point.get());
                    assert!(!restore);
                    Outcome { done: local.to_vec(), ..Default::default() }
                },
                |admin, restore| {
                    assert_eq!(admin.len(), usize::from(mixed));
                    point.set(restore);
                    Outcome { done: admin, ..Default::default() }
                },
            );
            assert_eq!(outcome.done.len(), 1 + usize::from(mixed));
        }
    }

    #[test]
    fn user_changes_stop_if_the_restore_step_did_not_finish() {
        for failure in [
            Outcome { cancelled: true, ..Default::default() },
            Outcome { journal_save_failed: true, ..Default::default() },
        ] {
            apply_batch(
                vec![("menu_delay".into(), true), ("widgets".into(), true)],
                true,
                false,
                |_, _| panic!("локальні зміни після збою"),
                |_, _| failure,
            );
        }
    }

    #[test]
    fn changes_go_on_without_a_point_and_the_summary_knows_it() {
        let outcome = apply_batch(
            vec![("menu_delay".into(), true), ("widgets".into(), true)],
            true,
            false,
            |local, _| Outcome { done: local.to_vec(), ..Default::default() },
            |admin, _| Outcome { done: admin, restore_error: Some("off".into()), ..Default::default() },
        );
        assert_eq!(outcome.done.len(), 2);
        assert!(outcome.restore_error.is_some());
    }

    #[test]
    fn outcomes_merge_errors_and_cancellation() {
        let mut a = Outcome { done: vec![("a".into(), true)], ..Default::default() };
        a.merge(Outcome {
            errors: vec![("b".into(), "x".into())],
            journal_save_failed: true,
            cancelled: true,
            ..Default::default()
        });
        assert!(a.journal_save_failed);
        assert_eq!(a.done.len(), 1);
        assert_eq!(a.errors.len(), 1);
        assert!(a.cancelled);
    }

    #[test]
    fn progress_counts_only_available_recommended_tweaks() {
        let t = |id| opti_core::tweaks::catalog::tweak(id).expect("є");
        let states = vec![
            TweakState { partial: false, tweak: t("menu_delay"), applied: true, available: Ok(()), recommended: true },
            TweakState { partial: false, tweak: t("ads"), applied: false, available: Ok(()), recommended: true },
            TweakState {
                partial: false,
                tweak: t("recall"),
                applied: false,
                available: Err(Reason::NewerWindows),
                recommended: true,
            },
            TweakState { partial: false, tweak: t("dark_mode"), applied: true, available: Ok(()), recommended: false },
        ];
        assert_eq!(recommended_progress(&states), (1, 2));
    }
}
