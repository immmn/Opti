//! Налаштування Discord, через яке пресети мікрофона там не чути.
//!
//! «Bypass System Audio Input Processing» («Голос і відео», розширені налаштування) — Discord відкриває мікрофон «сирим» потоком,
//! у якому Windows не запускає APO, тож і Equalizer APO (див. `docs/sound-per-device-plan.md`, 10.4).
//! Значення лежить у сховищі Discord (`Local Storage\leveldb`, запис `MediaEngineStore`). Нові
//! записи leveldb дописує в кінець файлів, тож діє останнє входження в найновішому файлі.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const KEY: &[u8] = b"\"bypassSystemInputProcessing\":";
/// Теки встановлень Discord у `%APPDATA%`.
const INSTALLS: [&str; 3] = ["discord", "discordptb", "discordcanary"];
/// Не частіше: сторінка оновлюється часто, а файли сховища — до кількох мегабайтів.
const RECHECK: Duration = Duration::from_secs(15);

thread_local! {
    static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

/// Чи Discord зараз обходить обробку Windows (хоч в одному встановленні). Немає Discord чи
/// значення не знайдено — `false`: даремно не лякаємо.
pub fn bypasses() -> bool {
    if let Some((at, value)) = CACHE.with(Cell::get) {
        if at.elapsed() < RECHECK {
            return value;
        }
    }
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let value = appdata.is_some_and(|dir| {
        INSTALLS.iter().any(|name| setting_in(&dir.join(name).join("Local Storage").join("leveldb")) == Some(true))
    });
    CACHE.with(|c| c.set(Some((Instant::now(), value))));
    value
}

/// Значення в теці leveldb: з найновішого файлу (`.log`, `.ldb`), де воно є.
fn setting_in(dir: &Path) -> Option<bool> {
    let mut files: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "log" || ext == "ldb"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .collect();
    files.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    // Discord тримає файли відкритими на запис; std відкриває їх зі спільним доступом.
    files.iter().find_map(|(_, path)| std::fs::read(path).ok().and_then(|data| last_value(&data)))
}

/// Останнє значення `"bypassSystemInputProcessing": true|false` у байтах файлу.
fn last_value(data: &[u8]) -> Option<bool> {
    let mut end = data.len();
    while let Some(start) = data[..end].windows(KEY.len()).rposition(|w| w == KEY) {
        let rest = data[start + KEY.len()..].trim_ascii_start();
        if rest.starts_with(b"true") {
            return Some(true);
        }
        if rest.starts_with(b"false") {
            return Some(false);
        }
        // Обірване значення (файл стиснуто чи запис посередині) — дивимося попереднє.
        end = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_value_in_the_file_wins() {
        let data = br#"x{"inputDeviceId":"default","bypassSystemInputProcessing":false,"y":1}..{"bypassSystemInputProcessing":true,"z":2}"#;
        assert_eq!(last_value(data), Some(true));
        assert_eq!(last_value(br#"{"bypassSystemInputProcessing": false}"#), Some(false));
        // Обірване останнє входження — береться попереднє.
        assert_eq!(last_value(br#"{"bypassSystemInputProcessing":true}..."bypassSystemInputProcessing":"#), Some(true));
        assert_eq!(last_value(b"no such key"), None);
        assert_eq!(last_value(b""), None);
    }

    #[test]
    fn the_newest_file_with_the_value_wins() {
        let dir = std::env::temp_dir().join(format!("opti-discord-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("тека");
        let write = |name: &str, text: &str, age: u64| {
            let path = dir.join(name);
            std::fs::write(&path, text).expect("файл");
            let time = SystemTime::now() - Duration::from_secs(age);
            std::fs::File::options().write(true).open(&path).expect("файл").set_modified(time).expect("час");
        };
        write("000001.ldb", r#"{"bypassSystemInputProcessing":false}"#, 300);
        write("000002.log", r#"{"bypassSystemInputProcessing":true}"#, 100);
        // Найновіший файл значення не має — береться з попереднього.
        write("000003.log", r#"{"other":1}"#, 10);
        write("LOCK", r#"{"bypassSystemInputProcessing":false}"#, 0);
        assert_eq!(setting_in(&dir), Some(true));
        write("000004.log", r#"{"bypassSystemInputProcessing":false}"#, 1);
        assert_eq!(setting_in(&dir), Some(false));
        assert_eq!(setting_in(&dir.join("missing")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
