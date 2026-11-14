//! Що змінено під час гри чи сцени й як це повернути.
//!
//! Стан пишеться на диск (`play.json`) щоразу, як змінюється: якщо Opti закриють або
//! вона впаде посеред гри, наступний запуск поверне пріоритети й схему живлення.
//! Повертаємо лише те, що користувач не встиг змінити сам.

use crate::fsutil::{load_json, write_json, Load};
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

    /// Ця зміна закінчується, а `newer` уже поставила своє поверх неї: тепер `newer` має
    /// повертати туди, куди повернула б ця, — інакше система лишилася б на проміжному значенні.
    pub fn hand_over(&self, newer: &mut Change<T>) {
        if newer.before == self.after {
            newer.before = self.before.clone();
        }
    }
}

impl Undo {
    /// Див. [`Change::hand_over`] — для звуку й живлення.
    pub fn hand_over(&self, newer: &mut Undo) {
        if let (Some(mine), Some(theirs)) = (&self.sound, &mut newer.sound) {
            mine.hand_over(theirs);
        }
        if let (Some(mine), Some(theirs)) = (&self.power, &mut newer.power) {
            mine.hand_over(theirs);
        }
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
    /// Сесія зі змінами `ending` закінчується (її вже прибрано зі стану): решта сесій
    /// повертатимуть туди, куди повернула б вона.
    pub fn hand_over(&mut self, ending: &Undo) {
        if let Some(game) = &mut self.game {
            ending.hand_over(&mut game.undo);
        }
        if let Some(scene) = &mut self.scene {
            ending.hand_over(&mut scene.undo);
        }
        if let (Some(mine), Some(auto)) = (&ending.sound, &mut self.auto) {
            mine.hand_over(&mut auto.change);
        }
    }

    /// Зіпсований файл відкладається поруч (`*.broken-*`), а не затирається.
    pub fn load(path: &Path) -> Self {
        match load_json(path) {
            Load::Ok(state) => state,
            Load::Missing | Load::Broken => Self::default(),
        }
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

    fn power(before: &str, after: &str) -> Undo {
        Undo { sound: None, power: Some(Change { before: before.into(), after: after.into() }) }
    }

    #[test]
    fn power_returns_to_the_start_when_the_older_session_ends_first() {
        // Сцена: Balanced → Saver; потім гра: Saver → High.
        let scene = power("balanced", "saver");
        let mut game = power("saver", "high");
        // Сцену вимикають під час гри: самій їй повертати нічого (зараз High), а гра має
        // тепер повернути на Balanced, не на Saver.
        assert_eq!(scene.power.as_ref().and_then(|c| c.back(&"high".to_string())), None);
        scene.hand_over(&mut game);
        let back = game.power.as_ref().and_then(|c| c.back(&"high".to_string()));
        assert_eq!(back.as_deref(), Some("balanced"));
    }

    #[test]
    fn sound_hand_over_reaches_the_auto_rule() {
        let ending =
            Undo { sound: Some(Change { before: Some("flat".into()), after: Some("game".into()) }), power: None };
        let mut state = PlayState {
            auto: Some(AutoSession {
                rule: "x.exe".into(),
                change: Change { before: Some("game".into()), after: Some("voice".into()) },
            }),
            ..PlayState::default()
        };
        state.hand_over(&ending);
        assert_eq!(state.auto.expect("правило").change.before.as_deref(), Some("flat"));
    }

    #[test]
    fn hand_over_leaves_unrelated_values_alone() {
        let ending = power("balanced", "saver");
        let mut other = power("high", "ultimate");
        ending.hand_over(&mut other);
        assert_eq!(other, power("high", "ultimate"));
    }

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
