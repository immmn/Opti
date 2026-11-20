//! Виправлення Wi-Fi з відкатом (ruling 2: усі три — лише через процес з правами).
//!
//! Opti пише [`Task`] у тимчасовий файл, запускає `Opti.exe --net-elevated <файл>` (з UAC або без
//! нього, якщо Opti вже з правами), читає з того самого файлу [`TaskResult`], зберігає копію для
//! відкату в `<тека даних>/net-backup.json` і прибирає файл. Сторожа тут не чіпаємо: про
//! перезапуск адаптера попереджає й повідомляє вкладка.

use crate::{helperfile, state, tweakstate};
use opti_core::fsutil;
use opti_core::net::dns;
use opti_core::net::fixes::{self, Backup, BackupError, Change, DnsSaved, Fix, FixState, Task, TaskResult};
use opti_win::dnsset;
use opti_win::netinfo;
use opti_win::power;
use opti_win::system::{self, Launch};
use opti_win::wifipower::{self, SchemeValue};
use opti_win::wlan;
use std::net::Ipv4Addr;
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
const ERROR_NOT_SUPPORTED: u32 = 50;

/// Підсумок виправлення.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Відмова в запиті UAC — не помилка.
    Cancelled,
    /// Код помилки Windows.
    Failed(u32),
    /// `net-backup.json` зіпсований (відкладено поруч): нічого не змінювали, щоб не стерти старі значення.
    BackupBroken,
    /// `net-backup.json` зайнятий іншою програмою: нічого не змінювали, файл на місці.
    BackupLocked,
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
    let backup = match Backup::load_checked(&backup_path) {
        Ok(backup) => backup,
        Err(why) => {
            state::log(&format!("net: net-backup.json unreadable ({why:?}), fix refused"));
            return match why {
                BackupError::Locked => Outcome::BackupLocked,
                BackupError::Broken => Outcome::BackupBroken,
            };
        }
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
    // DNS міняється на будь-якому адаптері, не лише на Wi-Fi.
    if matches!(fix, Fix::Dns { .. }) {
        return execute_dns(Task { fix, undo, adapter, backup });
    }
    if !fixes::adapter_ok(&adapter, &wlan::interfaces()) {
        return failed(ERROR_INVALID_DATA, backup);
    }
    // Профіль має бути на цьому інтерфейсі — і для застосування, і для відкату.
    let profile_auto = match &fix {
        Fix::ProfileAuto { name } => match wlan::profiles(&adapter).into_iter().find(|p| p.name == *name) {
            Some(profile) => Some(profile.auto),
            None => return failed(ERROR_INVALID_DATA, backup),
        },
        Fix::Power | Fix::DeviceSleep | Fix::Dns { .. } => None,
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
                // Порожній список схем — збій `PowerEnumerate`: копію не звільняємо.
                match fixes::restore_power(&values, &present) {
                    Some(values) => Change::Power(values),
                    None => return failed(ERROR_GEN_FAILURE, backup),
                }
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
        (Fix::ProfileAuto { .. }, None) | (Fix::Dns { .. }, _) => return failed(ERROR_INVALID_DATA, backup),
    };
    // Старі значення лишаються в копії й після збою: запис міг пройти частково.
    match write(&change) {
        Ok(()) => TaskResult { ok: true, code: 0, backup },
        Err(code) => failed(code, backup),
    }
}

/// Перевірка завдання DNS без запису (ruling 13). `Ok(Some(адреси))` — застосувати провайдера,
/// `Ok(None)` — відкотити збережене. Помилка — код Windows.
fn check_dns(task: &Task, adapters: &[String]) -> Result<Option<[Ipv4Addr; 2]>, u32> {
    if !fixes::adapter_ok(&task.adapter, adapters) {
        return Err(ERROR_INVALID_DATA);
    }
    if task.undo {
        let saved = task.backup.dns.iter().find(|s| s.adapter.eq_ignore_ascii_case(&task.adapter));
        let Some(DnsSaved { manual, servers, .. }) = saved else {
            return Err(ERROR_NOT_FOUND);
        };
        // Автоматичний DNS відновлюється порожнім списком: збережені адреси не використовуються.
        return if !*manual || dns::restore_ok(servers) { Ok(None) } else { Err(ERROR_INVALID_DATA) };
    }
    match &task.fix {
        Fix::Dns { provider } => dns::servers_of(provider).map(Some).ok_or(ERROR_INVALID_DATA),
        _ => Err(ERROR_INVALID_DATA),
    }
}

/// Зміна DNS і відкат. Як було, процес читає сам, а не бере з файлу.
fn execute_dns(task: Task) -> TaskResult {
    let failed = |code, backup| TaskResult { ok: false, code, backup };
    let all = netinfo::adapters();
    let guids: Vec<String> = all.iter().map(|a| a.guid.clone()).collect();
    let target = match check_dns(&task, &guids) {
        Ok(target) => target,
        Err(code) => return failed(code, task.backup),
    };
    if !dnsset::supported() {
        return failed(ERROR_NOT_SUPPORTED, task.backup);
    }
    let Task { fix, adapter, mut backup, .. } = task;
    let Some(info) = all.iter().find(|a| a.guid.eq_ignore_ascii_case(&adapter)) else {
        return failed(ERROR_INVALID_DATA, backup);
    };
    let Some(new) = target else {
        let Some((change, rest)) = fixes::undo(&fix, &adapter, &backup) else {
            return failed(ERROR_NOT_FOUND, backup);
        };
        return match write(&change) {
            Ok(()) => TaskResult { ok: true, code: 0, backup: rest },
            Err(code) => failed(code, backup),
        };
    };
    let current: Vec<String> = info.dns.iter().map(|a| a.to_string()).collect();
    let change = fixes::apply_dns(&mut backup, &adapter, info.dns_manual, &current, new);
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
        Change::Dns { adapter, servers } => {
            let servers: Vec<Ipv4Addr> =
                servers.iter().map(|s| s.parse().map_err(|_| ERROR_INVALID_DATA)).collect::<Result<_, _>>()?;
            // Власні IPv6 не чіпаємо: виклик для IPv4 їх не зачіпає.
            dnsset::set(adapter, &servers, None)?;
            dnsset::flush_cache();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result_text(ok: bool, code: u32, backup: &Backup) -> String {
        serde_json::to_string(&TaskResult { ok, code, backup: backup.clone() }).expect("json")
    }

    const GUID: &str = "{FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A}";

    fn dns_task(provider: &str, undo: bool, adapter: &str, saved: &[&str]) -> Task {
        let dns = vec![DnsSaved {
            adapter: GUID.into(),
            manual: true,
            servers: saved.iter().map(|s| s.to_string()).collect(),
        }];
        Task {
            fix: Fix::Dns { provider: provider.into() },
            undo,
            adapter: adapter.into(),
            backup: Backup { dns, ..Backup::default() },
        }
    }

    #[test]
    fn dns_task_rejects_unknown_provider() {
        let adapters = vec![GUID.to_string()];
        assert_eq!(check_dns(&dns_task("Evil", false, GUID, &[]), &adapters), Err(13));
        let ok = check_dns(&dns_task("Cloudflare", false, &GUID.to_lowercase(), &[]), &adapters);
        assert_eq!(ok, Ok(Some([Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(1, 0, 0, 1)])));
    }

    #[test]
    fn dns_task_rejects_absent_adapter() {
        let adapters = vec!["{11111111-0000-0000-0000-000000000000}".to_string()];
        assert_eq!(check_dns(&dns_task("Google", false, GUID, &[]), &adapters), Err(13));
        assert_eq!(check_dns(&dns_task("Google", true, GUID, &["9.9.9.9"]), &adapters), Err(13));
        assert_eq!(check_dns(&dns_task("Google", false, "", &[]), &adapters), Err(13));
    }

    #[test]
    fn dns_restore_rejects_bad_addresses() {
        let adapters = vec![GUID.to_string()];
        assert_eq!(check_dns(&dns_task("", true, GUID, &["0.0.0.0"]), &adapters), Err(13));
        assert_eq!(check_dns(&dns_task("", true, GUID, &["x"]), &adapters), Err(13));
        assert_eq!(check_dns(&dns_task("", true, GUID, &["9.9.9.9"]), &adapters), Ok(None));
        // Нічого не збережено — відкочувати нічого.
        let mut task = dns_task("", true, GUID, &[]);
        task.backup.dns.clear();
        assert_eq!(check_dns(&task, &adapters), Err(1168));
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
