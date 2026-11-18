//! Виправлення Wi-Fi з відкатом: енергозбереження бездротового адаптера в схемах живлення,
//! «Дозволити вимикати пристрій» (`PnPCapabilities`) і автопідключення профілю.
//!
//! Тут лише рішення — що зберегти для відкату й що записати. Читає й пише систему процес
//! `Opti.exe --net-elevated <файл>`: він отримує [`Task`] і повертає [`TaskResult`].

use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// Біти `PnPCapabilities`, що забороняють Windows вимикати пристрій для економії енергії.
const NO_SLEEP_BITS: u32 = 0x18;

/// Яке виправлення.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fix {
    /// Енергозбереження бездротового адаптера — «Максимальна продуктивність» в усіх схемах.
    Power,
    /// Заборонити Windows вимикати адаптер (з перезапуском адаптера).
    DeviceSleep,
    /// Вимкнути автопідключення профілю Wi-Fi.
    ProfileAuto { name: String },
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
    /// (GUID адаптера, `PnPCapabilities`; `None` — значення не було).
    pub pnp: Option<(String, Option<u32>)>,
    /// (назва профілю, чи було автопідключення).
    pub profiles: Vec<(String, bool)>,
}

impl Backup {
    /// Читає копію; відсутній чи зіпсований файл — порожня.
    pub fn load(path: &Path) -> Backup {
        crate::fsutil::read_json(path).unwrap_or_default()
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
    if backup.pnp.is_none() {
        backup.pnp = Some((adapter.to_string(), current));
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

/// Відкат: що записати з копії й копія без цього пункту (її зберігають лише після вдалого запису).
/// `None` — у копії нічого для цього виправлення.
pub fn undo(fix: &Fix, adapter: &str, backup: &Backup) -> Option<(Change, Backup)> {
    let mut rest = backup.clone();
    let change = match fix {
        Fix::Power => Change::Power(rest.power.take()?),
        // Відкочується адаптер, чиє значення збережене.
        Fix::DeviceSleep => {
            let (adapter, value) = rest.pnp.take()?;
            Change::Pnp { adapter, value }
        }
        Fix::ProfileAuto { name } => {
            let at = rest.profiles.iter().position(|(saved, _)| saved == name)?;
            let (name, auto) = rest.profiles.remove(at);
            Change::ProfileAuto { adapter: adapter.to_string(), name, auto }
        }
    };
    Some((change, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const WIFI: &str = "{FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A}";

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
    fn backup_round_trips_absent_pnp() {
        let file = temp_file("round");
        let backup = Backup {
            power: Some(schemes(&[("a", 1, 3)])),
            pnp: Some((WIFI.into(), None)),
            profiles: vec![("Дім".into(), true)],
        };
        backup.save(&file).expect("збереження");
        let loaded = Backup::load(&file);
        assert_eq!(loaded, backup);
        // Відсутнє значення — саме «не було», а не 0.
        assert_eq!(loaded.pnp, Some((WIFI.to_string(), None)));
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

        let mut backup = Backup { pnp: Some((WIFI.into(), None)), ..Backup::default() };
        apply_sleep(&mut backup, WIFI, Some(0x18));
        assert_eq!(backup.pnp, Some((WIFI.to_string(), None)));

        let mut backup = Backup { profiles: vec![("Дім".into(), true)], ..Backup::default() };
        apply_profile(&mut backup, WIFI, "Дім", false);
        assert_eq!(backup.profiles, vec![("Дім".to_string(), true)]);
    }

    #[test]
    fn apply_sleep_sets_both_bits_and_remembers_absence() {
        let mut backup = Backup::default();
        let change = apply_sleep(&mut backup, WIFI, None);
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: Some(0x18) });
        assert_eq!(backup.pnp, Some((WIFI.to_string(), None)));

        let mut backup = Backup::default();
        let change = apply_sleep(&mut backup, WIFI, Some(0x100));
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: Some(0x118) });
        assert_eq!(backup.pnp, Some((WIFI.to_string(), Some(0x100))));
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
            pnp: Some((WIFI.into(), Some(0x100))),
            profiles: vec![("Дім".into(), true), ("Робота".into(), false)],
        };

        let (change, rest) = undo(&Fix::Power, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Power(schemes(&[("a", 1, 3)])));
        assert_eq!(rest, Backup { power: None, ..backup.clone() });

        let (change, rest) = undo(&Fix::DeviceSleep, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: Some(0x100) });
        assert_eq!(rest, Backup { pnp: None, ..backup.clone() });

        let fix = Fix::ProfileAuto { name: "Дім".into() };
        let (change, rest) = undo(&fix, WIFI, &backup).expect("є що відкотити");
        assert_eq!(change, Change::ProfileAuto { adapter: WIFI.into(), name: "Дім".into(), auto: true });
        assert_eq!(rest.profiles, vec![("Робота".to_string(), false)]);
        assert_eq!((rest.power, rest.pnp), (backup.power.clone(), backup.pnp.clone()));
    }

    #[test]
    fn undo_of_absent_pnp_deletes_the_value_on_the_saved_adapter() {
        let other = "{9D6D7B67-3F8C-44ED-810D-421955BB388B}";
        let backup = Backup { pnp: Some((WIFI.into(), None)), ..Backup::default() };
        // Відкочується той адаптер, чиє значення збережене.
        let (change, rest) = undo(&Fix::DeviceSleep, other, &backup).expect("є що відкотити");
        assert_eq!(change, Change::Pnp { adapter: WIFI.into(), value: None });
        assert_eq!(rest, Backup::default());
    }

    #[test]
    fn nothing_saved_means_nothing_to_undo() {
        let empty = Backup::default();
        assert_eq!(undo(&Fix::Power, WIFI, &empty), None);
        assert_eq!(undo(&Fix::DeviceSleep, WIFI, &empty), None);
        assert_eq!(undo(&Fix::ProfileAuto { name: "Дім".into() }, WIFI, &empty), None);
    }

    #[test]
    fn task_survives_json() {
        let task = Task {
            fix: Fix::ProfileAuto { name: "Дім \"5G\"".into() },
            undo: true,
            adapter: WIFI.into(),
            backup: Backup { pnp: Some((WIFI.into(), None)), ..Backup::default() },
        };
        let text = serde_json::to_string(&task).expect("json");
        assert_eq!(serde_json::from_str::<Task>(&text).expect("розбір"), task);
        let result = TaskResult { ok: false, code: 5, backup: task.backup.clone() };
        let text = serde_json::to_string(&result).expect("json");
        assert_eq!(serde_json::from_str::<TaskResult>(&text).expect("розбір"), result);
    }
}
