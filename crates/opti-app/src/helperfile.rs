//! Тимчасові файли процесів з правами (`--health-elevated`, `--net-elevated`) у %TEMP%:
//! назва `<префікс><pid>-<n>.json`, свій файл для кожного запуску й кожної копії Opti (ruling 10
//! «Стану ПК»). Префікс розділяє процеси: файл одного ніколи не приймає й не прибирає інший.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Чужий файл процесу з правами, старший за це, — залишок Opti, що закрилась посеред UAC.
const STALE_AFTER: Duration = Duration::from_secs(10 * 60);

/// Тимчасовий файл для процесу з правами: свій для кожного запуску й кожної копії Opti.
pub fn temp_file(dir: &Path, prefix: &str, pid: u32, n: u32) -> PathBuf {
    dir.join(format!("{prefix}{pid}-{n}.json"))
}

/// Номер процесу з назви, схожої на [`temp_file`] з цим префіксом; `None` — назва інша.
fn temp_pid<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let numbers = name.strip_prefix(prefix)?.strip_suffix(".json")?;
    let (pid, n) = numbers.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(pid) && digits(n)).then_some(pid)
}

/// Процес з правами пише лише у файл, схожий на [`temp_file`], з повним шляхом: підставлений
/// у командний рядок чужий шлях він не чіпає.
pub fn helper_file_ok(path: &Path, prefix: &str) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    path.is_absolute() && name.and_then(|n| temp_pid(n, prefix)).is_some()
}

/// Залишок процесу з правами: файл цієї копії Opti (процес пережив тайм-аут) або будь-якої,
/// старший за `STALE_AFTER` (`age` — скільки файлу; `None` — невідомо).
fn is_stale_file(name: &str, prefix: &str, pid: u32, age: Option<Duration>) -> bool {
    temp_pid(name, prefix).is_some_and(|owner| owner == pid.to_string() || age.is_some_and(|age| age >= STALE_AFTER))
}

/// Прибрати з %TEMP% залишки процесів з правами з цим префіксом: процес, що пережив тайм-аут,
/// пише свій файл уже після того, як вікно своє прибрало, а Opti, закрита посеред UAC, лишає свій.
pub fn remove_stale(prefix: &str) {
    let pid = std::process::id();
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if temp_pid(&name, prefix).is_none() {
            continue;
        }
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if is_stale_file(&name, prefix, pid, age) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALTH: &str = "opti-health-";
    const NET: &str = "opti-net-";

    #[test]
    fn temp_file_is_per_process() {
        let dir = Path::new(r"C:\Temp");
        assert_eq!(temp_file(dir, HEALTH, 42, 3), dir.join("opti-health-42-3.json"));
        assert_ne!(temp_file(dir, HEALTH, 42, 3), temp_file(dir, HEALTH, 43, 3));
        assert_ne!(temp_file(dir, HEALTH, 42, 3), temp_file(dir, HEALTH, 42, 4));
    }

    #[test]
    fn helper_writes_only_its_own_temp_files() {
        assert!(helper_file_ok(Path::new(r"C:\Users\u\AppData\Local\Temp\opti-health-42-3.json"), HEALTH));
        assert!(!helper_file_ok(Path::new(r"C:\Windows\System32\drivers\etc\hosts"), HEALTH));
        assert!(!helper_file_ok(Path::new(r"C:\Temp\opti-health-42-3.json.exe"), HEALTH));
        assert!(!helper_file_ok(Path::new(r"C:\Temp\opti-health-x-3.json"), HEALTH));
        assert!(!helper_file_ok(Path::new(r"C:\Temp\opti-health--3.json"), HEALTH));
        assert!(!helper_file_ok(Path::new("opti-health-42-3.json"), HEALTH));
    }

    #[test]
    fn stale_files_are_own_or_old() {
        let (fresh, old) = (Some(Duration::from_secs(5 * 60)), Some(Duration::from_secs(11 * 60)));
        // Свої — за будь-якого віку.
        assert!(is_stale_file("opti-health-42-0.json", HEALTH, 42, fresh));
        assert!(is_stale_file("opti-health-42-17.json", HEALTH, 42, None));
        // Чужі — лише старші за 10 хв (Opti, що закрилась посеред UAC).
        assert!(!is_stale_file("opti-health-420-1.json", HEALTH, 42, fresh));
        assert!(!is_stale_file("opti-health-4-1.json", HEALTH, 42, None));
        assert!(is_stale_file("opti-health-420-1.json", HEALTH, 42, old));
        // Не наші назви — ніколи.
        for name in ["opti-health-42-1.json.tmp", "opti-health-42-.json", "other-42-1.json", "opti-health-x-1.json"] {
            assert!(!is_stale_file(name, HEALTH, 42, old), "{name}");
        }
    }

    #[test]
    fn net_prefix_files_are_separate_from_health() {
        let dir = Path::new(r"C:\Temp");
        assert_eq!(temp_file(dir, NET, 42, 3), dir.join("opti-net-42-3.json"));
        // Процес мережі не пише у файл «Стану ПК», і навпаки.
        assert!(!helper_file_ok(Path::new(r"C:\Temp\opti-health-42-3.json"), NET));
        assert!(!helper_file_ok(Path::new(r"C:\Temp\opti-net-42-3.json"), HEALTH));
        assert!(helper_file_ok(Path::new(r"C:\Temp\opti-net-42-3.json"), NET));
        // Прибирання одного не чіпає файлів іншого.
        let old = Some(Duration::from_secs(11 * 60));
        assert!(!is_stale_file("opti-health-42-0.json", NET, 42, old));
        assert!(!is_stale_file("opti-net-42-0.json", HEALTH, 42, old));
        assert!(is_stale_file("opti-net-42-0.json", NET, 42, None));
    }
}
