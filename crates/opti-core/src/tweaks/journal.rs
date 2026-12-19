//! Журнал змін: початковий стан кожної застосованої оптимізації (`v3/backup.json`).
//!
//! До першої зміни зберігаємо стан на диску, щоб пережити збій процесу.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Journal {
    entries: BTreeMap<String, Value>,
    path: Option<std::path::PathBuf>,
    dirty: bool,
    pub save_failed: bool,
}

impl Journal {
    /// Читає журнал; відсутній або зіпсований файл — порожній журнал.
    pub fn load(path: &Path) -> Journal {
        Journal { entries: crate::fsutil::read_journal(path).unwrap_or_default(), ..Default::default() }
    }

    /// `Err` — журнал є, але не прочитався: застосовувати зміни тоді не можна, бо збереження
    /// порожнього журналу стерло б дані для відкату.
    pub fn load_checked(path: &Path) -> Result<Journal, String> {
        use crate::fsutil::{load_json, Load};
        let entries = match load_json(path) {
            Load::Ok(entries) => entries,
            Load::Missing => BTreeMap::new(),
            Load::Broken => return Err(format!("journal unreadable: {}", path.display())),
        };
        Ok(Journal { entries, path: Some(path.into()), ..Default::default() })
    }

    pub(super) fn backup(&mut self, key: &str, value: Value) -> Result<(), String> {
        let previous = self.entries.insert(key.to_string(), value);
        self.dirty = true;
        if let Err(e) = self.flush() {
            match previous {
                Some(old) => self.set(key, old),
                None => self.remove(key),
            }
            self.dirty = false;
            return Err(e);
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(path) = &self.path {
            if let Err(e) = crate::fsutil::write_json(path, &self.entries) {
                self.save_failed = true;
                return Err(format!("journal save: {e}"));
            }
            self.dirty = false;
        }
        Ok(())
    }

    pub fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.dirty = true;
        self.entries.insert(key.to_string(), value);
    }

    pub fn remove(&mut self, key: &str) {
        self.dirty |= self.entries.remove(key).is_some();
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serde_json::json;
    use std::fs;

    #[test]
    fn broken_journal_blocks_only_the_first_apply_after_a_scan() {
        let dir = TempDir::new("opti-journal-broken");
        let path = dir.path().join("backup.json");
        fs::write(&path, "{ not json").expect("запис");
        assert_eq!(Journal::load(&path), Journal::default());
        assert_eq!(fs::read_to_string(&path).expect("журнал"), "{ not json");
        assert!(Journal::load_checked(&path).is_err());
        let aside = fs::read_dir(dir.path()).expect("тека").next().expect("копія").expect("файл");
        assert!(aside.file_name().to_string_lossy().starts_with("backup.json.broken-"));
        assert_eq!(fs::read_to_string(aside.path()).expect("копія"), "{ not json");
        assert!(Journal::load_checked(&path).expect("новий журнал").keys().next().is_none());
    }

    #[test]
    fn unreadable_journal_stays_in_place() {
        let dir = TempDir::new("opti-journal-unreadable");
        let path = dir.path().join("backup.json");
        fs::create_dir(&path).expect("тека");
        assert!(Journal::load_checked(&path).is_err());
        assert!(Journal::load_checked(&path).is_err());
        assert!(path.is_dir());
    }

    #[test]
    fn journal_survives_a_save_and_load() {
        let dir = TempDir::new("opti-journal");
        let path = dir.path().join("backup.json");
        let mut j = Journal::load_checked(&path).expect("новий журнал");
        j.set("menu_delay", json!([{"name": "MenuShowDelay"}]));
        j.flush().expect("запис");
        assert_eq!(Journal::load(&path).entries, j.entries);
    }

    #[test]
    fn broken_file_is_an_empty_journal() {
        let dir = TempDir::new("opti-journal-broken-file");
        let path = dir.path().join("backup.json");
        fs::write(&path, "{ nope").expect("запис");
        assert_eq!(Journal::load(&path), Journal::default());
    }
}
