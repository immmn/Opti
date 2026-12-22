//! Сцени: один клік перемикає звуковий пресет і схему живлення разом, а наступний —
//! повертає як було. Сцена може вмикатися сама, коли запускається її програма.

use super::games::normalize;
use crate::tweaks::engine::{BALANCED, HIGH, ULTIMATE};
use serde::{Deserialize, Serialize};

/// Схема «Економія енергії».
pub const SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    /// Не змінювати.
    #[default]
    Keep,
    Saver,
    Balanced,
    High,
}

impl Power {
    pub const ALL: [Power; 4] = [Power::Keep, Power::Saver, Power::Balanced, Power::High];

    pub fn key(self) -> &'static str {
        match self {
            Power::Keep => "keep",
            Power::Saver => "saver",
            Power::Balanced => "balanced",
            Power::High => "high",
        }
    }

    pub fn from_key(key: &str) -> Power {
        Power::ALL.into_iter().find(|p| p.key() == key).unwrap_or_default()
    }

    /// GUID схеми з тих, що є в системі (`available` — у нижньому регістрі). «Висока»
    /// без стандартної схеми (на ноутбуках її часто ховають) — «Максимальна», а без неї —
    /// копія «Високої», яку створила оптимізація Opti (`copies`).
    pub fn scheme(self, available: &[String], copies: &[String]) -> Option<String> {
        let has = |guid: &str| available.iter().any(|g| g == guid);
        let wanted: &[&str] = match self {
            Power::Keep => &[],
            Power::Saver => &[SAVER],
            Power::Balanced => &[BALANCED],
            Power::High => &[HIGH, ULTIMATE],
        };
        let copies = if self == Power::High { copies } else { &[] };
        wanted.iter().copied().chain(copies.iter().map(String::as_str)).find(|g| has(g)).map(String::from)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: String,
    /// Своя назва; `None` — перекладена назва вбудованої сцени.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Звуковий пресет; `None` — звук не змінювати.
    #[serde(default)]
    pub sound: Option<String>,
    #[serde(default)]
    pub power: Power,
    /// Програми (повні шляхи), запуск яких вмикає сцену, а закриття — повертає назад.
    #[serde(default)]
    pub apps: Vec<String>,
    /// Глобальна комбінація, яка вмикає сцену (текст для `hotkey::parse`); `None` — немає.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
}

impl Scene {
    pub fn name_key(&self) -> String {
        format!("scene.{}.name", self.id)
    }

    /// Чи змінює сцена хоч щось.
    pub fn is_empty(&self) -> bool {
        self.sound.is_none() && self.power == Power::Keep
    }
}

/// Вбудовані сцени: «Гра», «Робота», «Фільм», «Ніч».
pub fn defaults() -> Vec<Scene> {
    let scene = |id: &str, sound: &str, power| Scene {
        id: id.into(),
        name: None,
        sound: Some(sound.into()),
        power,
        apps: Vec::new(),
        hotkey: None,
    };
    vec![
        scene("game", "steps", Power::High),
        scene("work", "balanced", Power::Balanced),
        scene("movie", "movie", Power::Balanced),
        scene("night", "night", Power::Saver),
    ]
}

/// Сцена, яку вмикає запуск програми `path`.
pub fn for_app<'a>(scenes: &'a [Scene], path: &str) -> Option<&'a Scene> {
    let low = normalize(path);
    scenes.iter().find(|s| s.apps.iter().any(|a| normalize(a) == low))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scenes_use_existing_presets() {
        let lib = crate::audio::Library::builtin();
        for scene in defaults() {
            let id = scene.sound.expect("вбудована сцена міняє звук");
            assert!(lib.get(&id).is_some(), "{id}");
        }
    }

    #[test]
    fn high_power_falls_back_to_ultimate() {
        let both = vec![HIGH.to_string(), ULTIMATE.to_string(), BALANCED.to_string()];
        let ultimate_only = vec![ULTIMATE.to_string(), BALANCED.to_string()];
        let balanced_only = vec![BALANCED.to_string()];
        assert_eq!(Power::High.scheme(&both, &[]).as_deref(), Some(HIGH));
        assert_eq!(Power::High.scheme(&ultimate_only, &[]).as_deref(), Some(ULTIMATE));
        assert_eq!(Power::High.scheme(&balanced_only, &[]), None);
        assert_eq!(Power::Keep.scheme(&both, &[]), None);
        assert_eq!(Power::from_key("saver"), Power::Saver);
        assert_eq!(Power::from_key("??"), Power::Keep);
    }

    #[test]
    fn high_power_takes_the_copy_opti_made_when_windows_hides_the_plan() {
        let copy = vec!["11111111-2222-3333-4444-555555555555".to_string()];
        let mut plans = vec![BALANCED.to_string(), copy[0].clone()];
        assert_eq!(Power::High.scheme(&plans, &copy).as_ref(), Some(&copy[0]));
        assert_eq!(Power::Saver.scheme(&plans, &copy), None, "the copy is a high performance plan only");
        plans.push(HIGH.to_string());
        assert_eq!(Power::High.scheme(&plans, &copy).as_deref(), Some(HIGH), "the standard plan comes first");
        assert_eq!(Power::High.scheme(&[BALANCED.to_string()], &copy), None, "the copy was deleted");
    }

    #[test]
    fn scene_without_hotkey_reads_as_none_and_is_not_written() {
        let s: Scene = serde_json::from_str(r#"{"id":"game"}"#).expect("старий запис сцени");
        assert_eq!(s.hotkey, None);
        assert!(!serde_json::to_string(&s).expect("серіалізація").contains("hotkey"));
    }

    #[test]
    fn old_scenes_with_screen_choices_still_read() {
        // Scenes used to set the refresh rate and HDR; Opti no longer changes the screen.
        let s: Scene =
            serde_json::from_str(r#"{"id":"movie","sound":null,"refresh":"max","hdr":"on"}"#).expect("old scene");
        assert!(s.is_empty());
        let text = serde_json::to_string(&s).expect("json");
        assert!(!text.contains("refresh") && !text.contains("hdr"), "{text}");
    }

    #[test]
    fn scene_is_found_by_its_program() {
        let mut scenes = defaults();
        scenes[2].apps.push(r"C:\Program Files\VideoLAN\VLC\vlc.exe".into());
        assert_eq!(for_app(&scenes, r"c:\program files\videolan\vlc\VLC.EXE").map(|s| s.id.as_str()), Some("movie"));
        assert!(for_app(&scenes, r"C:\x.exe").is_none());
    }
}
