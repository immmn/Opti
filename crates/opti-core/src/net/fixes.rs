//! Виправлення Wi-Fi з відкатом: енергозбереження бездротового адаптера в схемах живлення,
//! «Дозволити вимикати пристрій» (`PnPCapabilities`) і автопідключення профілю.
//!
//! Тут лише рішення — що зберегти для відкату й що записати. Читає й пише систему процес
//! `Opti.exe --net-elevated <файл>`: він отримує [`Task`] і повертає [`TaskResult`].

use crate::fsutil::Load;
use serde::{Deserialize, Serialize};
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;

/// Біти `PnPCapabilities`, що забороняють Windows вимикати пристрій для економії енергії.
const NO_SLEEP_BITS: u32 = 0x18;
/// Найбільший допустимий індекс енергозбереження бездротового адаптера (0 — «Максимальна
/// продуктивність», 3 — «Максимальна економія»; із запасом на нестандартні драйвери).
const MAX_POWER_INDEX: u32 = 5;

/// Яке виправлення.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fix {
    /// Енергозбереження бездротового адаптера — «Максимальна продуктивність» в усіх схемах.
    Power,
    /// Заборонити Windows вимикати адаптер (з перезапуском адаптера).
    DeviceSleep,
    /// Вимкнути автопідключення профілю Wi-Fi.
    ProfileAuto { name: String },
    /// Змінити DNS адаптера на провайдера з `dns::PROVIDERS` (при відкаті не читається).
    Dns { provider: String },
}

/// Що з виправлень уже діє (читається без прав).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FixState {
    pub power_ok: bool,
    pub sleep_ok: bool,
}

/// Енергозбереження вимкнене: у всіх схемах і від мережі (AC), і від батареї (DC) — 0.
/// Порожній список — невідомо, тож «не вимкнене».
pub fn power_ok(values: &[(u32, u32)]) -> bool {
    !values.is_empty() && values.iter().all(|&(ac, dc)| ac == 0 && dc == 0)
}

/// Windows не може вимикати адаптер: обидва біти `0x18` стоять.
pub fn sleep_ok(pnp: Option<u32>) -> bool {
    pnp.is_some_and(|v| v & NO_SLEEP_BITS == NO_SLEEP_BITS)
}

/// Нове `PnPCapabilities`: інші біти лишаються як були.
pub fn sleep_value(pnp: Option<u32>) -> u32 {
    pnp.unwrap_or(0) | NO_SLEEP_BITS
}

/// Значення до першого застосування — для відкату (`<тека даних>/net-backup.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Backup {
    /// (GUID схеми, AC, DC).
    pub power: Option<Vec<(String, u32, u32)>>,
    /// (GUID адаптера, `PnPCapabilities`; `None` — значення не було) — по запису на адаптер.
    pub pnp: Vec<(String, Option<u32>)>,
    /// (назва профілю, чи було автопідключення).
    pub profiles: Vec<(String, bool)>,
    /// Як був DNS адаптерів до першої зміни.
    pub dns: Vec<DnsSaved>,
}

/// Чому копію не прочитано.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupError {
    /// Файл зайнятий (антивірус, резервне копіювання): лежить на місці, спробуйте пізніше.
    Locked,
    /// Файл зіпсований: його відкладено поруч як `net-backup.json.broken-<секунди>`.
    Broken,
}

/// DNS адаптера до зміни: автоматично від DHCP чи вручну (зі списком).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsSaved {
    /// GUID адаптера.
    pub adapter: String,
    pub manual: bool,
    /// Адреси вручну; для автоматичного — порожньо.
    pub servers: Vec<String>,
}

impl Backup {
    /// Читає копію; відсутній чи зіпсований файл — порожня.
    pub fn load(path: &Path) -> Backup {
        crate::fsutil::read_json(path).unwrap_or_default()
    }

    /// Копія для застосування й відкату. `Err` — файл є, але не прочитався: нічого не змінюємо,
    /// бо збереження нової копії стерло б старі значення назавжди.
    pub fn load_checked(path: &Path) -> Result<Backup, BackupError> {
        match crate::fsutil::load_json(path) {
            Load::Ok(backup) => Ok(backup),
            Load::Missing => Ok(Backup::default()),
            // Зіпсований файл відкладено поруч, і його на місці немає; зайнятий лежить, де лежав.
            Load::Broken if path.exists() => Err(BackupError::Locked),
            Load::Broken => Err(BackupError::Broken),
        }
    }

    /// Зберігає файл цілком або ніяк (тимчасовий файл + перейменування).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::fsutil::write_json(path, self)
    }
}

/// Завдання процесу з правами: JSON у тимчасовому файлі.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub fix: Fix,
    /// `true` — відкотити, `false` — застосувати.
    pub undo: bool,
    /// GUID адаптера `{XXXXXXXX-…}`.
    pub adapter: String,
    /// Поточний вміст `net-backup.json`.
    pub backup: Backup,
}

/// Відповідь процесу з правами — у той самий файл.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResult {
    pub ok: bool,
    /// Код помилки Windows; 0 — успіх.
    pub code: u32,
    /// Копія після виконання — Opti зберігає її в `net-backup.json`.
    pub backup: Backup,
}

/// Що процес з правами записує в систему.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// (GUID схеми, AC, DC) — у кожну схему.
    Power(Vec<(String, u32, u32)>),
    /// `PnPCapabilities` адаптера (`None` — видалити значення), далі — перезапуск адаптера.
    Pnp { adapter: String, value: Option<u32> },
    /// `connectionMode` профілю.
    ProfileAuto { adapter: String, name: String, auto: bool },
    /// DNS адаптера; порожній список — автоматично.
    Dns { adapter: String, servers: Vec<String> },
}

/// Застосувати енергозбереження: старі значення — в копію (якщо їх там ще немає),
/// у всі схеми — 0.
pub fn apply_power(backup: &mut Backup, current: &[(String, u32, u32)]) -> Change {
    if backup.power.is_none() {
        backup.power = Some(current.to_vec());
    }
    Change::Power(current.iter().map(|(scheme, _, _)| (scheme.clone(), 0, 0)).collect())
}

/// Заборонити вимикати адаптер: старе значення — в копію (якщо його там ще немає).
pub fn apply_sleep(backup: &mut Backup, adapter: &str, current: Option<u32>) -> Change {
    if !backup.pnp.iter().any(|(saved, _)| saved.eq_ignore_ascii_case(adapter)) {
        backup.pnp.push((adapter.to_string(), current));
    }
    Change::Pnp { adapter: adapter.to_string(), value: Some(sleep_value(current)) }
}

/// Вимкнути автопідключення профілю: старе значення — в копію (якщо його там ще немає).
pub fn apply_profile(backup: &mut Backup, adapter: &str, name: &str, current_auto: bool) -> Change {
    if !backup.profiles.iter().any(|(saved, _)| saved == name) {
        backup.profiles.push((name.to_string(), current_auto));
    }
    Change::ProfileAuto { adapter: adapter.to_string(), name: name.to_string(), auto: false }
}

/// Змінити DNS: як було — в копію (лише перший раз для адаптера); автоматичний DNS зберігається
/// порожнім списком.
pub fn apply_dns(backup: &mut Backup, adapter: &str, manual: bool, current: &[String], new: [Ipv4Addr; 2]) -> Change {
    if !backup.dns.iter().any(|saved| saved.adapter.eq_ignore_ascii_case(adapter)) {
        let servers = if manual { current.to_vec() } else { Vec::new() };
        backup.dns.push(DnsSaved { adapter: adapter.to_string(), manual, servers });
    }
    Change::Dns { adapter: adapter.to_string(), servers: new.iter().map(|a| a.to_string()).collect() }
}

/// Відкат: що записати з копії й копія без цього пункту (її зберігають лише після вдалого запису).
/// `None` — у копії нічого для цього виправлення.
pub fn undo(fix: &Fix, adapter: &str, backup: &Backup) -> Option<(Change, Backup)> {
    let mut rest = backup.clone();
    let change = match fix {
        Fix::Power => Change::Power(rest.power.take()?),
        Fix::DeviceSleep => {
            let at = rest.pnp.iter().position(|(saved, _)| saved.eq_ignore_ascii_case(adapter))?;
            let (adapter, value) = rest.pnp.remove(at);
            Change::Pnp { adapter, value }
        }
        Fix::ProfileAuto { name } => {
            let at = rest.profiles.iter().position(|(saved, _)| saved == name)?;
            let (name, auto) = rest.profiles.remove(at);
            Change::ProfileAuto { adapter: adapter.to_string(), name, auto }
        }
        Fix::Dns { .. } => {
            let at = rest.dns.iter().position(|saved| saved.adapter.eq_ignore_ascii_case(adapter))?;
            let saved = rest.dns.remove(at);
            let servers = if saved.manual { saved.servers } else { Vec::new() };
            Change::Dns { adapter: saved.adapter, servers }
        }
    };
    Some((change, rest))
}

// ---- Перевірка завдання ----
//
// Файл завдання лежить у %TEMP% користувача, і його міг підмінити будь-який процес цього
// користувача. Процес з правами пише лише те, що пройшло ці перевірки.

/// Що відновлювати з копії енергозбереження: лише схеми, що ще є в системі (`present` — їхні
/// GUID-и). Видалену схему повертати нікуди — вона зараховується як відновлена, інакше відкат
/// падав би на ній щоразу й копія не звільнялася б ніколи. `None` — список схем порожній: у Windows
/// є завжди хоч одна, тож це збій `PowerEnumerate`; копію тоді лишаємо, а не «відновлюємо» нічого.
pub fn restore_power(saved: &[(String, u32, u32)], present: &[String]) -> Option<Vec<(String, u32, u32)>> {
    if present.is_empty() {
        return None;
    }
    Some(saved.iter().filter(|(scheme, _, _)| present.iter().any(|p| p.eq_ignore_ascii_case(scheme))).cloned().collect())
}

/// Значення енергозбереження для відкату — лише допустимі індекси.
pub fn power_restore_ok(values: &[(String, u32, u32)]) -> bool {
    values.iter().all(|&(_, ac, dc)| ac <= MAX_POWER_INDEX && dc <= MAX_POWER_INDEX)
}

/// Що записати в `PnPCapabilities` при відкаті: від поточного значення змінюються лише біти
/// `0x18`. Видалити значення (`None`) можна, лише коли інших бітів у ньому немає.
pub fn pnp_restore(current: Option<u32>, saved: Option<u32>) -> Option<u32> {
    let foreign = current.unwrap_or(0) & !NO_SLEEP_BITS;
    match saved {
        Some(saved) => Some(foreign | (saved & NO_SLEEP_BITS)),
        None if foreign == 0 => None,
        None => Some(foreign),
    }
}

/// Адаптер завдання — присутній Wi-Fi-інтерфейс.
pub fn adapter_ok(adapter: &str, interfaces: &[String]) -> bool {
    !adapter.is_empty() && interfaces.iter().any(|guid| guid.eq_ignore_ascii_case(adapter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const WIFI: &str = "{FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A}";
    const OTHER: &str = "{9D6D7B67-3F8C-44ED-810D-421955BB388B}";

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("opti-fixes-{}-{name}", std::process::id())).join("net-backup.json")
    }

    fn schemes(values: &[(&str, u32, u32)]) -> Vec<(String, u32, u32)> {
        values.iter().map(|(g, ac, dc)| (g.to_string(), *ac, *dc)).collect()
    }

    #[test]
    fn power_ok_only_when_all_zero() {
        assert!(power_ok(&[(0, 0), (0, 0)]));
        assert!(!power_ok(&[(0, 3)]));
        assert!(!power_ok(&[(0, 0), (2, 0)]));
        assert!(!power_ok(&[]));
    }

    #[test]
    fn sleep_ok_needs_both_bits() {
        assert!(sleep_ok(Some(0x18)));
        assert!(sleep_ok(Some(0x118)));
        assert!(!sleep_ok(Some(0x10)));
        assert!(!sleep_ok(Some(0x08)));
        assert!(!sleep_ok(None));
    }

    #[test]
    fn sleep_value_keeps_other_bits() {
        assert_eq!(sleep_value(Some(0x100)), 0x118);
        assert_eq!(sleep_value(Some(0x10)), 0x18);
        assert_eq!(sleep_value(None), 0x18);
    }

    #[test]
    fn broken_backup_loads_empty() {
        let file = temp_file("broken");
        fs::create_dir_all(file.parent().expect("тека")).expect("тека");
        fs::write(&file, "{ зіпсовано").expect("запис");
        assert_eq!(Backup::load(&file), Backup::default());
        assert_eq!(Backup::load(&temp_file("missing")), Backup::default());
        let _ = fs::remove_dir_all(file.parent().expect("тека"));
    }

    #[test]
    fn broken_backup_is_refused_and_set_aside() {
        let file = temp_file("checked");
        let dir = file.parent().expect("тека").to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        fs::write(&file, "{ зіпсовано").expect("запис");
        // Зіпсовану копію не можна підмінити порожньою: застосування й відкат відмовляють.
        assert_eq!(Backup::load_checked(&file), Err(BackupError::Broken));
        assert!(!file.exists());
        let aside: Vec<_> = fs::read_dir(&dir).expect("тека").flatten().map(|e| e.path()).collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert!(aside[0].to_string_lossy().contains("net-backup.json.broken-"));
        assert_eq!(fs::read_to_string(&aside[0]).expect("копія"), "{ зіпсовано");
        // Файла немає — звичайна порожня копія; цілий — як є.
        assert_eq!(Backup::load_checked(&file), Ok(Backup::default()));
        let backup = Backup { profiles: vec![("Дім".into(), true)], ..Backup::default() };
        backup.save(&file).expect("збереження");
        assert_eq!(Backup::load_checked(&file), Ok(backup));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn locked_backup_is_refused_as_locked_and_stays_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let file = temp_file("locked");
        let dir = file.parent().expect("тека").to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        Backup::default().save(&file).expect("збереження");
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&file).expect("замок");
        // Файл лише зайнятий: його ніхто не відкладав, і казати «відкладено» не можна.
        assert_eq!(Backup::load_checked(&file), Err(BackupError::Locked));
        assert!(file.exists());
        drop(lock);
        assert_eq!(Backup::load_checked(&file), Ok(Backup::default()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_round_trips_absent_pnp() {
        let file = temp_file("round");
        let backup = Backup {
            power: Some(schemes(&[("a", 1, 3)])),
            pnp: vec![(WIFI.into(), None), (OTHER.into(), Some(0x100))],
            profiles: vec![("Дім".into(), true)],
            ..Backup::default()
        };
        backup.save(&file).expect("збереження");
        let loaded = Backup::load(&file);
        assert_eq!(loaded, backup);
        // Відсутнє значення — саме «не було», а не 0.
        assert_eq!(loaded.pnp[0], (WIFI.to_string(), None));
        let _ = fs::remove_dir_all(file.parent().expect("тека"));
    }

    #[test]
    fn first_apply_saves_old_values_and_zeroes_every_scheme() {
        let mut backup = Backup::default();
        let current = schemes(&[("a", 1, 3), ("b", 0, 2)]);
        let change = apply_power(&mut backup, &current);
        assert_eq!(change, Change::Power(schemes(&[("a", 0, 0), ("b", 0, 0)])));
        assert_eq!(backup.power, Some(current));
    }

    #[test]
    fn second_apply_keeps_the_first_saved_values() {
        let first = schemes(&[("a", 1, 3)]);
        let mut backup = Backup { power: Some(first.clone()), ..Backup::default() };
        // Між застосуваннями хтось змінив значення — у копії лишаються найперші.
        let change = apply_power(&mut backup, &schemes(&[("a", 0, 0), ("c", 2, 2)]));
        assert_eq!(change, Change::Power(schemes(&[("a", 0, 0), ("c", 0, 0)])));
        assert_eq!(backup.power, Some(first));

        let mut backup = Backup { pnp: vec![(WIFI.into(), None)], ..Backup::default() };
        apply_sleep(&mut backup, &WIFI.to_lowercase(), Some(0x18));
        assert_eq!(backup.pnp, vec![(WIFI.to_string(), None)]);

        let mut backup = Backup { profiles: vec![("Дім".into(), true)], ..Backup::default() };
        apply_profile(&mut backup, WIFI, "Дім", false);
        assert_eq!(backup.profiles, vec![("Дім".to_string(), true)]);
    }

    #[test]
    fn apply_sleep_sets_both_bits_and_remembers_absence() {
        let mut backup = Backup::default();
        let change = apply_sleep(&mut backup, WIFI, None);
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: Some(0x18) });
        assert_eq!(backup.pnp, vec![(WIFI.to_string(), None)]);

        // Другий адаптер зберігає своє значення поруч.
        let change = apply_sleep(&mut backup, OTHER, Some(0x100));
        assert_eq!(change, Change::Pnp { adapter: OTHER.into(), value: Some(0x118) });
        assert_eq!(backup.pnp, vec![(WIFI.to_string(), None), (OTHER.to_string(), Some(0x100))]);
    }

    #[test]
    fn apply_profile_turns_auto_off_and_saves_per_profile() {
        let mut backup = Backup { profiles: vec![("Робота".into(), false)], ..Backup::default() };
        let change = apply_profile(&mut backup, WIFI, "Дім", true);
        assert_eq!(change, Change::ProfileAuto { adapter: WIFI.into(), name: "Дім".into(), auto: false });
        assert_eq!(backup.profiles, vec![("Робота".to_string(), false), ("Дім".to_string(), true)]);
    }

    #[test]
    fn undo_restores_exactly_and_drops_the_entry() {
        let backup = Backup {
            power: Some(schemes(&[("a", 1, 3)])),
            pnp: vec![(WIFI.into(), Some(0x100))],
            profiles: vec![("Дім".into(), true), ("Робота".into(), false)],
            ..Backup::default()
        };

        let (change, rest) = undo(&Fix::Power, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Power(schemes(&[("a", 1, 3)])));
        assert_eq!(rest, Backup { power: None, ..backup.clone() });

        let (change, rest) = undo(&Fix::DeviceSleep, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: Some(0x100) });
        assert_eq!(rest, Backup { pnp: vec![], ..backup.clone() });

        let fix = Fix::ProfileAuto { name: "Дім".into() };
        let (change, rest) = undo(&fix, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::ProfileAuto { adapter: WIFI.into(), name: "Дім".into(), auto: true });
        assert_eq!(rest.profiles, vec![("Робота".to_string(), false)]);
        assert_eq!((rest.power, rest.pnp), (backup.power.clone(), backup.pnp.clone()));
    }

    #[test]
    fn undo_touches_only_that_adapters_entry() {
        let backup = Backup { pnp: vec![(WIFI.into(), None), (OTHER.into(), Some(0x100))], ..Backup::default() };
        let (change, rest) = undo(&Fix::DeviceSleep, &OTHER.to_lowercase(), &backup).expect("є що відкотити");
        assert_eq!(change, Change::Pnp { adapter: OTHER.into(), value: Some(0x100) });
        assert_eq!(rest.pnp, vec![(WIFI.to_string(), None)]);
        let (change, rest) = undo(&Fix::DeviceSleep, WIFI, &rest).expect("є що відкотити");
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: None });
        assert_eq!(rest, Backup::default());
        // Адаптера без запису відкочувати нічим.
        assert_eq!(undo(&Fix::DeviceSleep, "{11111111-0000-0000-0000-000000000000}", &backup), None);
    }

    #[test]
    fn old_single_slot_file_loads_empty() {
        let file = temp_file("old");
        fs::create_dir_all(file.parent().expect("тека")).expect("тека");
        fs::write(&file, r#"{"power":null,"pnp":["{FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A}",null],"profiles":[]}"#)
            .expect("запис");
        assert_eq!(Backup::load(&file), Backup::default());
        let _ = fs::remove_dir_all(file.parent().expect("тека"));
    }

    #[test]
    fn undo_skips_deleted_schemes() {
        let saved = schemes(&[("a", 1, 3), ("b", 2, 2), ("c", 0, 1)]);
        // Схему «b» видалили (наприклад, відкат оптимізації «Висока продуктивність»).
        let present = vec!["A".to_string(), "c".to_string(), "d".to_string()];
        assert_eq!(restore_power(&saved, &present), Some(schemes(&[("a", 1, 3), ("c", 0, 1)])));
        // Жодна зі збережених схем не збереглася, але інші є: відновлювати нічого, копія звільняється.
        assert_eq!(restore_power(&saved, &["x".to_string()]), Some(Vec::new()));
    }

    #[test]
    fn failed_scheme_listing_keeps_the_copy() {
        let saved = schemes(&[("a", 1, 3)]);
        // Схем немає взагалі — у Windows так не буває, це збій `PowerEnumerate`: нічого не відновлено,
        // а копію звільняти не можна.
        assert_eq!(restore_power(&saved, &[]), None);
    }

    #[test]
    fn restore_power_rejects_out_of_range() {
        assert!(power_restore_ok(&schemes(&[("a", 0, 0), ("b", 3, 5)])));
        assert!(!power_restore_ok(&schemes(&[("a", 0, 6)])));
        assert!(!power_restore_ok(&schemes(&[("a", 0, 0), ("b", u32::MAX, 0)])));
    }

    #[test]
    fn pnp_restore_touches_only_sleep_bits() {
        // Збережене підмінене: чужі біти з копії не потрапляють у реєстр.
        assert_eq!(pnp_restore(Some(0x118), Some(0xFFFF_FF00)), Some(0x100));
        assert_eq!(pnp_restore(Some(0x118), Some(0x100)), Some(0x100));
        assert_eq!(pnp_restore(Some(0x018), Some(0x008)), Some(0x008));
        assert_eq!(pnp_restore(Some(0x200), Some(0x018)), Some(0x218));
        assert_eq!(pnp_restore(None, Some(0x118)), Some(0x018));
    }

    #[test]
    fn pnp_absent_restore_keeps_foreign_bits() {
        // Значення не було: видаляємо, лише якщо в ньому тільки наші біти.
        assert_eq!(pnp_restore(Some(0x18), None), None);
        assert_eq!(pnp_restore(Some(0x08), None), None);
        assert_eq!(pnp_restore(None, None), None);
        // Інакше лишаються чужі біти без 0x18.
        assert_eq!(pnp_restore(Some(0x118), None), Some(0x100));
        assert_eq!(pnp_restore(Some(0x100), None), Some(0x100));
    }

    #[test]
    fn task_adapter_must_be_a_present_wifi_interface() {
        let interfaces = vec![WIFI.to_string()];
        assert!(adapter_ok(WIFI, &interfaces));
        assert!(adapter_ok(&WIFI.to_lowercase(), &interfaces));
        assert!(!adapter_ok(OTHER, &interfaces));
        assert!(!adapter_ok("", &interfaces));
        assert!(!adapter_ok(WIFI, &[]));
    }

    #[test]
    fn nothing_saved_means_nothing_to_undo() {
        let empty = Backup::default();
        assert_eq!(undo(&Fix::Power, WIFI, &empty), None);
        assert_eq!(undo(&Fix::DeviceSleep, WIFI, &empty), None);
        assert_eq!(undo(&Fix::ProfileAuto { name: "Дім".into() }, WIFI, &empty), None);
    }

    fn ips(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const CLOUDFLARE: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(1, 0, 0, 1)];

    #[test]
    fn dns_first_apply_saves_auto_as_empty() {
        let mut backup = Backup::default();
        let change = apply_dns(&mut backup, WIFI, false, &ips(&["192.168.1.1"]), CLOUDFLARE);
        assert_eq!(change, Change::Dns { adapter: WIFI.into(), servers: ips(&["1.1.1.1", "1.0.0.1"]) });
        assert_eq!(backup.dns, vec![DnsSaved { adapter: WIFI.into(), manual: false, servers: vec![] }]);
    }

    #[test]
    fn dns_auto_v4_with_manual_v6_returns_to_auto_and_never_writes_v6() {
        // Власні IPv6 (2620:fe::fe) не входять у `current`: його дає лише IPv4-читання.
        let mut backup = Backup::default();
        let applied = apply_dns(&mut backup, WIFI, false, &ips(&["192.168.1.1"]), CLOUDFLARE);
        assert_eq!(applied, Change::Dns { adapter: WIFI.into(), servers: ips(&["1.1.1.1", "1.0.0.1"]) });
        let (back, rest) = undo(&Fix::Dns { provider: String::new() }, WIFI, &backup).expect("є що відкотити");
        assert_eq!(back, Change::Dns { adapter: WIFI.into(), servers: vec![] });
        assert!(rest.dns.is_empty());
        for change in [applied, back] {
            let Change::Dns { servers, .. } = change else { panic!() };
            assert!(servers.iter().all(|s| s.parse::<Ipv4Addr>().is_ok()), "{servers:?}");
        }
    }

    #[test]
    fn dns_second_apply_keeps_first_saved() {
        let mut backup = Backup::default();
        apply_dns(&mut backup, WIFI, true, &ips(&["9.9.9.9"]), CLOUDFLARE);
        apply_dns(&mut backup, &WIFI.to_lowercase(), true, &ips(&["1.1.1.1", "1.0.0.1"]), CLOUDFLARE);
        assert_eq!(backup.dns, vec![DnsSaved { adapter: WIFI.into(), manual: true, servers: ips(&["9.9.9.9"]) }]);
    }

    #[test]
    fn dns_undo_restores_manual_list() {
        let saved = DnsSaved { adapter: WIFI.into(), manual: true, servers: ips(&["9.9.9.9"]) };
        let other = DnsSaved { adapter: OTHER.into(), manual: false, servers: vec![] };
        let backup = Backup { dns: vec![saved, other.clone()], ..Backup::default() };
        let fix = Fix::Dns { provider: String::new() };
        let (change, rest) = undo(&fix, &WIFI.to_lowercase(), &backup).expect("є що відкотити");
        assert_eq!(change, Change::Dns { adapter: WIFI.into(), servers: ips(&["9.9.9.9"]) });
        assert_eq!(rest.dns, vec![other]);
        assert_eq!(undo(&fix, "{11111111-0000-0000-0000-000000000000}", &backup), None);
    }

    #[test]
    fn dns_undo_auto_is_empty_list() {
        let saved = DnsSaved { adapter: WIFI.into(), manual: false, servers: ips(&["192.168.1.1"]) };
        let backup = Backup { dns: vec![saved], ..Backup::default() };
        let (change, rest) = undo(&Fix::Dns { provider: "x".into() }, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Dns { adapter: WIFI.into(), servers: vec![] });
        assert_eq!(rest, Backup::default());
    }

    #[test]
    fn old_backup_without_dns_loads() {
        let file = temp_file("nodns");
        fs::create_dir_all(file.parent().expect("тека")).expect("тека");
        fs::write(&file, r#"{"power":null,"pnp":[["{A}",24]],"profiles":[["Дім",true]]}"#).expect("запис");
        let backup = Backup::load(&file);
        assert!(backup.dns.is_empty());
        assert_eq!(backup.pnp, vec![("{A}".to_string(), Some(24))]);
        assert_eq!(backup.profiles, vec![("Дім".to_string(), true)]);
        let _ = fs::remove_dir_all(file.parent().expect("тека"));
    }

    #[test]
    fn task_survives_json() {
        let task = Task {
            fix: Fix::ProfileAuto { name: "Дім \"5G\"".into() },
            undo: true,
            adapter: WIFI.into(),
            backup: Backup { pnp: vec![(WIFI.into(), None)], ..Backup::default() },
        };
        let text = serde_json::to_string(&task).expect("json");
        assert_eq!(serde_json::from_str::<Task>(&text).expect("розбір"), task);
        let result = TaskResult { ok: false, code: 5, backup: task.backup.clone() };
        let text = serde_json::to_string(&result).expect("json");
        assert_eq!(serde_json::from_str::<TaskResult>(&text).expect("розбір"), result);
    }
}
