//! Що змінено під час гри чи сцени й як це повернути.
//!
//! Стан пишеться на диск (`play.json`) щоразу, як змінюється: якщо Opti закриють або
//! вона впаде посеред гри, наступний запуск поверне пріоритети й схему живлення.
//! Повертаємо лише те, що користувач не встиг змінити сам.

use crate::fsutil::{read_json, write_json};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// Класи пріоритету процесів Windows.
pub const NORMAL: u32 = 0x20;
pub const ABOVE_NORMAL: u32 = 0x8000;
pub const BELOW_NORMAL: u32 = 0x4000;

/// Пара «було → стало».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change<T> {
    pub before: T,
    pub after: T,
}

impl<T: PartialEq + Clone> Change<T> {
    /// Куди повертати: `Some(before)`, лише якщо зараз досі те, що поставили ми.
    pub fn back(&self, current: &T) -> Option<T> {
        (*current == self.after && self.before != self.after).then(|| self.before.clone())
    }
}

/// Змінені звук і живлення.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Undo {
    /// Активний пресет (`None` — Opti від'єднано від Equalizer APO).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<Change<Option<String>>>,
    /// GUID схеми живлення.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Change<String>>,
}

/// Процес, якому змінили пріоритет. `created` відрізняє його від нового процесу,
/// що міг отримати той самий номер після завершення старого.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Priority {
    pub pid: u32,
    pub created: u64,
    /// Початковий клас пріоритету.
    pub class: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameSession {
    pub pid: u32,
    pub created: u64,
    pub path: String,
    pub title: String,
    /// Початок гри (Unix, с).
    pub started: u64,
    #[serde(default)]
    pub undo: Undo,
    #[serde(default)]
    pub raised: Option<Priority>,
    #[serde(default)]
    pub lowered: Vec<Priority>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneSession {
    pub id: String,
    /// Сцену ввімкнула програма (pid, час створення) — її закриття поверне все назад.
    #[serde(default)]
    pub by_app: Option<(u32, u64)>,
    #[serde(default)]
    pub undo: Undo,
}

/// Пресет, увімкнений правилом «звук за програмою».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoSession {
    /// Шлях програми, чиє правило діє.
    pub rule: String,
    /// `before` — звичайний пресет, до якого повертаємось; `after` — увімкнений правилом.
    pub change: Change<Option<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayState {
    #[serde(default)]
    pub game: Option<GameSession>,
    #[serde(default)]
    pub scene: Option<SceneSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoSession>,
}

impl PlayState {
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    /// Порожній стан не тримаємо на диску.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if self.game.is_none() && self.scene.is_none() && self.auto.is_none() {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        write_json(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_goes_back_only_if_untouched() {
        let c = Change { before: "a".to_string(), after: "b".to_string() };
        assert_eq!(c.back(&"b".to_string()).as_deref(), Some("a"));
        // користувач уже сам перемкнув на «c» — не чіпаємо
        assert_eq!(c.back(&"c".to_string()), None);
        let same = Change { before: 1, after: 1 };
        assert_eq!(same.back(&1), None);
    }

    #[test]
    fn sound_change_can_return_to_detached() {
        let c: Change<Option<String>> = Change { before: None, after: Some("steps".into()) };
        assert_eq!(c.back(&Some("steps".into())), Some(None));
    }

    #[test]
    fn state_roundtrip_and_empty_state_removes_the_file() {
        let path = std::env::temp_dir().join(format!("opti-play-{}", std::process::id())).join("play.json");
        let state = PlayState {
            game: Some(GameSession {
                pid: 10,
                created: 99,
                path: r"D:\g\a.exe".into(),
                title: "A".into(),
                started: 5,
                undo: Undo {
                    sound: Some(Change { before: Some("balanced".into()), after: Some("steps".into()) }),
                    power: None,
                },
                raised: Some(Priority { pid: 10, created: 99, class: NORMAL }),
                lowered: vec![Priority { pid: 20, created: 7, class: NORMAL }],
            }),
            scene: None,
            auto: Some(AutoSession {
                rule: r"D:\x.exe".into(),
                change: Change { before: Some("balanced".into()), after: Some("bass".into()) },
            }),
        };
        state.save(&path).expect("запис");
        assert_eq!(PlayState::load(&path), state);
        PlayState::default().save(&path).expect("порожній");
        assert!(!path.exists());
        PlayState::default().save(&path).expect("повторно без файлу");
        let _ = std::fs::remove_dir_all(path.parent().expect("тека"));
    }
}
