//! Журнал змін: початковий стан кожної застосованої оптимізації (`v3/backup.json`).
//!
//! Запис з'являється лише після успішного застосування й зникає після відкату: якщо
//! оптимізація не застосувалась, осиротілий запис змусив би «відкат» відновлювати те,
//! що ніколи не змінювалось.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::io;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Journal {
    entries: BTreeMap<String, Value>,
}

impl Journal {
    /// Читає журнал; відсутній або зіпсований файл — порожній журнал.
    pub fn load(path: &Path) -> Journal {
        let entries = crate::fsutil::read_json::<BTreeMap<String, Value>>(path).unwrap_or_default();
        Journal { entries }
    }

    /// Пише цілком або ніяк.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::fsutil::write_json(path, &self.entries)
    }

    pub fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.get(key)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.entries.insert(key.to_string(), value);
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn journal_survives_a_save_and_load() {
        let path = std::env::temp_dir().join(format!("opti-journal-{}", std::process::id())).join("backup.json");
        let mut j = Journal::default();
        j.set("menu_delay", json!([{"name": "MenuShowDelay"}]));
        j.save(&path).expect("запис");
        assert_eq!(Journal::load(&path), j);
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn broken_file_is_an_empty_journal() {
        let path = std::env::temp_dir().join(format!("opti-journal-broken-{}.json", std::process::id()));
        fs::write(&path, "{ nope").expect("запис");
        assert_eq!(Journal::load(&path), Journal::default());
        let _ = fs::remove_file(path);
    }
}
