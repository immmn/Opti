//! Налаштування Opti 3 (`%LOCALAPPDATA%\Opti\v3\settings.json`).
//!
//! Файл окремий від `settings.json` Python-версії: та під час збереження викидає
//! невідомі їй ключі, тож спільний файл втрачав би нові налаштування.

use crate::audio::FLAT;
use crate::play::{scenes, AppRule, Scene};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    /// `dark` або `light`.
    pub theme: String,
    pub sound: SoundSettings,
    /// Позначені категорії очищення; `None` — типовий вибір.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clean_selected: Option<Vec<String>>,
    pub game: GameSettings,
    pub scenes: Vec<Scene>,
    /// Звук за програмами.
    pub auto: AutoSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSettings {
    pub enabled: bool,
    pub rules: Vec<AppRule>,
}

impl Default for AutoSettings {
    fn default() -> Self {
        AutoSettings { enabled: true, rules: Vec::new() }
    }
}

/// Ігровий режим: що робити, коли запускається гра.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub enabled: bool,
    /// Вищий пріоритет грі.
    pub priority: bool,
    /// Нижчий пріоритет фоновим програмам (браузери, хмарні диски, лаунчери).
    pub background: bool,
    /// Схема «Висока продуктивність» на час гри.
    pub power: bool,
    /// Звуковий пресет на час гри; `None` — не змінювати.
    pub sound: Option<String>,
    /// Підказка на екрані, коли режим вмикається й вимикається.
    pub osd: bool,
    /// Програми, додані як ігри вручну (повні шляхи).
    pub extra: Vec<String>,
    /// Програми, позначені «не гра».
    pub excluded: Vec<String>,
}

impl Default for GameSettings {
    fn default() -> Self {
        GameSettings {
            enabled: false,
            priority: true,
            background: true,
            power: true,
            sound: None,
            osd: true,
            extra: Vec::new(),
            excluded: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    /// Обрані пресети в порядку гортання гарячими клавішами.
    pub favorites: Vec<String>,
    /// Останній увімкнений пресет — до нього повертає вимкнення обходу.
    pub last_preset: Option<String>,
    /// Пресет, що грав перед останнім, — друга половина A/B-порівняння.
    pub previous_preset: Option<String>,
    pub hotkeys_enabled: bool,
    pub hotkey_next: String,
    pub hotkey_prev: String,
    pub hotkey_bypass: String,
    pub hotkey_compare: String,
    /// Підказка на екрані під час перемикання клавішами.
    pub osd: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "uk".into(),
            theme: "dark".into(),
            sound: SoundSettings::default(),
            clean_selected: None,
            game: GameSettings::default(),
            scenes: scenes::defaults(),
            auto: AutoSettings::default(),
        }
    }
}

impl Default for SoundSettings {
    fn default() -> Self {
        SoundSettings {
            favorites: ["balanced", "bass", "steps", "voice", "movie"].map(String::from).to_vec(),
            last_preset: None,
            previous_preset: None,
            hotkeys_enabled: true,
            // Кома й крапка — це «<» і «>»: назад і вперед. Стрілки не беремо:
            // Ctrl+Alt+стрілки на старих драйверах Intel повертають екран.
            hotkey_next: "ctrl+alt+.".into(),
            hotkey_prev: "ctrl+alt+,".into(),
            hotkey_bypass: "ctrl+alt+/".into(),
            // Сусідня клавіша над крапкою: усі чотири дії під однією рукою.
            hotkey_compare: "ctrl+alt+;".into(),
            osd: true,
        }
    }
}

impl Settings {
    /// Читає налаштування; відсутній або зіпсований файл дає типові значення.
    pub fn load(path: &Path) -> Self {
        crate::fsutil::read_json(path).unwrap_or_default()
    }

    /// Зберігає файл цілком або ніяк (тимчасовий файл + перейменування).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::fsutil::write_json(path, self)
    }
}

impl SoundSettings {
    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|f| f == id)
    }

    /// Запам'ятовує щойно ввімкнений пресет; той, що грав перед ним, лишається
    /// для A/B-порівняння. «Без обробки» не запам'ятовується: з нього повертає обхід.
    pub fn remember(&mut self, id: &str) {
        if id == FLAT || self.last_preset.as_deref() == Some(id) {
            return;
        }
        self.previous_preset = self.last_preset.replace(id.to_string());
    }

    /// Прибирає видалений пресет з обраних і з пам'яті перемикання.
    pub fn forget(&mut self, id: &str) {
        self.favorites.retain(|f| f != id);
        if self.previous_preset.as_deref() == Some(id) {
            self.previous_preset = None;
        }
        if self.last_preset.as_deref() == Some(id) {
            self.last_preset = self.previous_preset.take();
        }
    }

    /// Додає пресет до обраних або прибирає його. Повертає новий стан.
    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f == id) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(id.to_string());
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("opti-settings-{}-{name}", std::process::id())).join("settings.json")
    }

    #[test]
    fn missing_file_gives_defaults() {
        let settings = Settings::load(Path::new("Z:/no/such/settings.json"));
        assert_eq!(settings, Settings::default());
        assert!(settings.sound.hotkeys_enabled);
    }

    #[test]
    fn default_hotkeys_are_valid_and_distinct() {
        let s = SoundSettings::default();
        let combos: Vec<_> = [&s.hotkey_next, &s.hotkey_prev, &s.hotkey_bypass, &s.hotkey_compare]
            .iter()
            .map(|c| crate::hotkey::parse(c).expect("типова комбінація коректна"))
            .collect();
        for (i, a) in combos.iter().enumerate() {
            for b in &combos[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn default_favorites_exist_in_the_library() {
        let lib = crate::audio::Library::builtin();
        for id in SoundSettings::default().favorites {
            assert!(lib.get(&id).is_some(), "{id}");
        }
    }

    #[test]
    fn settings_survive_a_save_and_load() {
        let path = temp_file("roundtrip");
        let mut settings = Settings { language: "en".into(), ..Default::default() };
        settings.sound.last_preset = Some("rock".into());
        settings.sound.toggle_favorite("rock");
        settings.save(&path).expect("запис");
        assert_eq!(Settings::load(&path), settings);
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn partial_file_keeps_defaults_for_missing_fields() {
        let path = temp_file("partial");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, r#"{"theme":"light","sound":{"osd":false}}"#).expect("запис");
        let settings = Settings::load(&path);
        assert_eq!(settings.theme, "light");
        assert!(!settings.sound.osd);
        assert_eq!(settings.sound.hotkey_next, "ctrl+alt+.");
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn broken_file_gives_defaults() {
        let path = temp_file("broken");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, "{ not json").expect("запис");
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    fn heard(ids: &[&str]) -> SoundSettings {
        let mut s = SoundSettings::default();
        for id in ids {
            s.remember(id);
        }
        s
    }

    #[test]
    fn remembering_a_new_preset_keeps_the_one_before_it_for_comparison() {
        let s = heard(&["rock", "jazz"]);
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("jazz"), Some("rock")));
    }

    #[test]
    fn remembering_the_same_preset_twice_does_not_lose_the_other_one() {
        let s = heard(&["rock", "jazz", "jazz"]);
        assert_eq!(s.previous_preset.as_deref(), Some("rock"));
    }

    #[test]
    fn bypass_does_not_take_a_place_in_the_compared_pair() {
        let s = heard(&["rock", "jazz", FLAT]);
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("jazz"), Some("rock")));
    }

    #[test]
    fn going_back_and_forth_swaps_the_pair() {
        let s = heard(&["rock", "jazz", "rock"]);
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("rock"), Some("jazz")));
    }

    #[test]
    fn forgetting_the_previous_preset_leaves_nothing_to_compare_with() {
        let mut s = heard(&["rock", "jazz"]);
        s.forget("rock");
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("jazz"), None));
    }

    #[test]
    fn forgetting_the_last_preset_promotes_the_previous_one() {
        let mut s = heard(&["rock", "jazz"]);
        s.forget("jazz");
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("rock"), None));
    }

    #[test]
    fn forgetting_a_preset_removes_it_from_favorites() {
        let mut s = SoundSettings::default();
        s.forget("bass");
        assert!(!s.is_favorite("bass"));
    }

    #[test]
    fn toggling_a_favorite_adds_then_removes_it() {
        let mut s = SoundSettings::default();
        assert!(s.toggle_favorite("rock"));
        assert!(s.is_favorite("rock"));
        assert!(!s.toggle_favorite("rock"));
        assert!(!s.is_favorite("rock"));
    }
}
