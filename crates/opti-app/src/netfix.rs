//! Виправлення Wi-Fi з відкатом (ruling 2: усі три — лише через процес з правами).
//!
//! Opti пише [`Task`] у тимчасовий файл, запускає `Opti.exe --net-elevated <файл>` (з UAC або без
//! нього, якщо Opti вже з правами), читає з того самого файлу [`TaskResult`], зберігає копію для
//! відкату в `<тека даних>/net-backup.json` і прибирає файл. Сторожа тут не чіпаємо: про
//! перезапуск адаптера попереджає й повідомляє вкладка.

use crate::{helperfile, state, tweakstate};
use opti_core::fsutil;
use opti_core::net::fixes::{self, Backup, Change, Fix, FixState, Task, TaskResult};
use opti_win::power;
use opti_win::system::{self, Launch};
use opti_win::wifipower::{self, SchemeValue};
use opti_win::wlan;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub const FLAG: &str = "--net-elevated";
/// Префікс тимчасових файлів процесу з правами (див. [`helperfile`]).
const PREFIX: &str = "opti-net-";
/// Копія старих значень для відкату — у теці даних.
const BACKUP_FILE: &str = "net-backup.json";
/// Скільки чекати процес з правами.
pub const ELEVATED_TIMEOUT_MS: u32 = 60_000;
/// Коди помилок Windows.
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_GEN_FAILURE: u32 = 31;
const ERROR_NOT_FOUND: u32 = 1168;

/// Підсумок виправлення.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Відмова в запиті UAC — не помилка.
    Cancelled,
    /// Код помилки Windows.
    Failed(u32),
    /// `net-backup.json` є, але не прочитався: нічого не змінювали, щоб не стерти старі значення.
    BackupBroken,
}

/// Що з виправлень уже діє. Лише читання, без прав.
pub fn state(adapter: &str) -> FixState {
    let values: Vec<(u32, u32)> = wifipower::power_values().iter().map(|v| (v.ac, v.dc)).collect();
    FixState { power_ok: fixes::power_ok(&values), sleep_ok: fixes::sleep_ok(wifipower::pnp(adapter).flatten()) }
}

/// Копія для відкату: що Opti вже змінила й може повернути. Лише читання файлу.
pub fn backup() -> Backup {
    Backup::load(&state::data_dir().join(BACKUP_FILE))
}

/// Застосувати (`undo == false`) чи відкотити виправлення для адаптера `adapter` (GUID).
/// Блокує до 60 с — лише з фонового потоку.
pub fn apply(fix: Fix, undo: bool, adapter: &str) -> Outcome {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    // Два виправлення водночас прочитали б ту саму копію, і друге стерло б записане першим.
    static BUSY: Mutex<()> = Mutex::new(());
    let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());

    helperfile::remove_stale(PREFIX);
    let backup_path = state::data_dir().join(BACKUP_FILE);
    // Копія не прочиталась — нічого не змінюємо: нова копія замість неї стерла б старі значення.
    let Some(backup) = Backup::load_checked(&backup_path) else {
        state::log("net: net-backup.json unreadable, fix refused");
        return Outcome::BackupBroken;
    };
    let task = Task { fix, undo, adapter: adapter.to_string(), backup };
    let file = helperfile::temp_file(
        &std::env::temp_dir(),
        PREFIX,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed),
    );
    let written =
        serde_json::to_string(&task).map_err(std::io::Error::other).and_then(|t| tweakstate::write_new(&file, &t));
    if let Err(e) = written {
        state::log(&format!("net: task file {e}"));
        return Outcome::Failed(e.raw_os_error().map_or(ERROR_GEN_FAILURE, |c| c as u32));
    }
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let params = format!("{FLAG} \"{}\"", file.to_string_lossy());
    let launch = system::launch_elevated(&exe, &params, ELEVATED_TIMEOUT_MS);
    // Файл видаляється в будь-якому разі, навіть зіпсований.
    let text = std::fs::read_to_string(&file).ok();
    let _ = std::fs::remove_file(&file);
    let (outcome, backup) = outcome_of(launch, text.as_deref());
    state::log(&format!("net: fix {:?} undo={undo} {launch:?} → {outcome:?}", task.fix));
    if let Some(backup) = backup.filter(|b| *b != task.backup) {
        if let Err(e) = backup.save(&backup_path) {
            // Без копії відкотити не вийде — це не «готово».
            state::log(&format!("net: backup {e}"));
            return Outcome::Failed(e.raw_os_error().map_or(ERROR_GEN_FAILURE, |c| c as u32));
        }
    }
    outcome
}

/// Підсумок запуску й прочитаний файл → підсумок і копія для збереження (`None` — не змінювати).
fn outcome_of(launch: Launch, text: Option<&str>) -> (Outcome, Option<Backup>) {
    match launch {
        Launch::Exited(code) => match text.and_then(|t| serde_json::from_str::<TaskResult>(t).ok()) {
            Some(result) => {
                let outcome = if result.ok { Outcome::Done } else { Outcome::Failed(result.code) };
                (outcome, Some(result.backup))
            }
            // Відповіді немає: процес упав або минув тайм-аут (тоді код — STILL_ACTIVE).
            None => (Outcome::Failed(if code == 0 { ERROR_GEN_FAILURE } else { code }), None),
        },
        // «Скасовано» — лише відмова в UAC; інший збій запуску — «не вдалося».
        Launch::Cancelled => (Outcome::Cancelled, None),
        Launch::Failed(code) => (Outcome::Failed(code), None),
    }
}

/// Тіло процесу з правами (`Opti.exe --net-elevated <файл>`): читає [`Task`], виконує,
/// пише [`TaskResult`] у той самий файл і виходить.
pub fn run_helper(file: &str) {
    let path = Path::new(file);
    if !helperfile::helper_file_ok(path, PREFIX) {
        state::log(&format!("net: helper refused the file {file}"));
        return;
    }
    let Some(task) = fsutil::read_json::<Task>(path) else {
        state::log(&format!("net: helper could not read {file}"));
        return;
    };
    let result = execute(task);
    if let Ok(text) = serde_json::to_string(&result) {
        let _ = tweakstate::write_new(path, &text);
    }
}

/// Застосування: старі значення — в копію (якщо їх там ще немає), далі запис. Відкат: запис
/// збереженого, і лише після вдалого запису пункт прибирається з копії.
///
/// Файл завдання міг підмінити будь-який процес користувача, тож спершу перевірка (див.
/// `fixes::adapter_ok`, `power_restore_ok`, `pnp_restore`): не пройшло — нічого не пишемо.
fn execute(task: Task) -> TaskResult {
    let Task { fix, undo, adapter, mut backup } = task;
    let failed = |code, backup| TaskResult { ok: false, code, backup };
    if !fixes::adapter_ok(&adapter, &wlan::interfaces()) {
        return failed(ERROR_INVALID_DATA, backup);
    }
    // Профіль має бути на цьому інтерфейсі — і для застосування, і для відкату.
    let profile_auto = match &fix {
        Fix::ProfileAuto { name } => match wlan::profiles(&adapter).into_iter().find(|p| p.name == *name) {
            Some(profile) => Some(profile.auto),
            None => return failed(ERROR_INVALID_DATA, backup),
        },
        Fix::Power | Fix::DeviceSleep => None,
    };
    if undo {
        let Some((change, rest)) = fixes::undo(&fix, &adapter, &backup) else {
            return failed(ERROR_NOT_FOUND, backup);
        };
        let change = match change {
            Change::Power(values) if !fixes::power_restore_ok(&values) => return failed(ERROR_INVALID_DATA, backup),
            // Схеми, яких уже немає, пропускаються: решта відновлюється, і копія звільняється.
            Change::Power(values) => {
                let present: Vec<String> = power::schemes().into_iter().map(|(scheme, _)| scheme).collect();
                Change::Power(fixes::restore_power(&values, &present))
            }
            // Від поточного значення змінюються лише біти 0x18.
            Change::Pnp { adapter, value } => match wifipower::pnp(&adapter) {
                Some(current) => Change::Pnp { value: fixes::pnp_restore(current, value), adapter },
                None => return failed(ERROR_NOT_FOUND, backup),
            },
            change => change,
        };
        return match write(&change) {
            Ok(()) => TaskResult { ok: true, code: 0, backup: rest },
            Err(code) => failed(code, backup),
        };
    }
    let change = match (&fix, profile_auto) {
        (Fix::Power, _) => {
            let current: Vec<_> = wifipower::power_values().into_iter().map(|v| (v.scheme, v.ac, v.dc)).collect();
            if current.is_empty() {
                return failed(ERROR_NOT_FOUND, backup);
            }
            fixes::apply_power(&mut backup, &current)
        }
        (Fix::DeviceSleep, _) => match wifipower::pnp(&adapter) {
            Some(current) => fixes::apply_sleep(&mut backup, &adapter, current),
            None => return failed(ERROR_NOT_FOUND, backup),
        },
        (Fix::ProfileAuto { name }, Some(auto)) => fixes::apply_profile(&mut backup, &adapter, name, auto),
        // Не буває: профіль перевірено вище.
        (Fix::ProfileAuto { .. }, None) => return failed(ERROR_INVALID_DATA, backup),
    };
    // Старі значення лишаються в копії й після збою: запис міг пройти частково.
    match write(&change) {
        Ok(()) => TaskResult { ok: true, code: 0, backup },
        Err(code) => failed(code, backup),
    }
}

/// Записати зміну в систему. Лише в процесі з правами.
fn write(change: &Change) -> Result<(), u32> {
    match change {
        Change::Power(values) => {
            let values: Vec<SchemeValue> = values
                .iter()
                .map(|(scheme, ac, dc)| SchemeValue { scheme: scheme.clone(), ac: *ac, dc: *dc })
                .collect();
            wifipower::set_power(&values)
        }
        Change::Pnp { adapter, value } => {
            wifipower::set_pnp(adapter, *value)?;
            wifipower::restart_adapter(adapter)
        }
        Change::ProfileAuto { adapter, name, auto } => wlan::set_profile_auto(adapter, name, *auto),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result_text(ok: bool, code: u32, backup: &Backup) -> String {
        serde_json::to_string(&TaskResult { ok, code, backup: backup.clone() }).expect("json")
    }

    #[test]
    fn only_a_declined_prompt_is_cancelled() {
        assert_eq!(outcome_of(Launch::Cancelled, None), (Outcome::Cancelled, None));
        assert_eq!(outcome_of(Launch::Failed(2), None), (Outcome::Failed(2), None));
    }

    #[test]
    fn missing_or_broken_result_is_a_failure_without_backup() {
        assert_eq!(outcome_of(Launch::Exited(0), None), (Outcome::Failed(ERROR_GEN_FAILURE), None));
        assert_eq!(outcome_of(Launch::Exited(0), Some("{")), (Outcome::Failed(ERROR_GEN_FAILURE), None));
        // Минув тайм-аут: процес ще живий (STILL_ACTIVE).
        assert_eq!(outcome_of(Launch::Exited(259), None), (Outcome::Failed(259), None));
    }

    #[test]
    fn result_brings_its_backup_even_on_failure() {
        let backup = Backup { pnp: vec![("{A}".into(), None)], ..Backup::default() };
        let text = result_text(true, 0, &backup);
        assert_eq!(outcome_of(Launch::Exited(0), Some(&text)), (Outcome::Done, Some(backup.clone())));
        let text = result_text(false, 5, &backup);
        assert_eq!(outcome_of(Launch::Exited(0), Some(&text)), (Outcome::Failed(5), Some(backup)));
    }
}
