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
        for mine in &self.screen {
            let Some(theirs) = newer.screen.iter_mut().find(|t| t.monitor == mine.monitor) else { continue };
            if let (Some(a), Some(b)) = (&mine.hz, &mut theirs.hz) {
                a.hand_over(b);
            }
            if let (Some(a), Some(b)) = (&mine.hdr, &mut theirs.hdr) {
                a.hand_over(b);
            }
        }
    }
}

/// A monitor's refresh rate and HDR as changed by a scene. `monitor` — its device path, which
/// stays the same across restarts (unlike `\\.\DISPLAY1`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenChange {
    pub monitor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hz: Option<Change<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr: Option<Change<bool>>,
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
    /// Monitors whose refresh rate or HDR changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub screen: Vec<ScreenChange>,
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
    /// Порядковий номер початку (див. [`PlayState::next_seq`]); 0 — файл старої версії.
    #[serde(default)]
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneSession {
    pub id: String,
    /// Сцену ввімкнула програма (pid, час створення) — її закриття поверне все назад.
    #[serde(default)]
    pub by_app: Option<(u32, u64)>,
    #[serde(default)]
    pub undo: Undo,
    #[serde(default)]
    pub seq: u64,
}

/// Пресет, увімкнений правилом «звук за програмою».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoSession {
    /// Шлях програми, чиє правило діє.
    pub rule: String,
    /// `before` — звичайний пресет, до якого повертаємось; `after` — увімкнений правилом.
    pub change: Change<Option<String>>,
    #[serde(default)]
    pub seq: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayState {
    #[serde(default)]
    pub game: Option<GameSession>,
    #[serde(default)]
    pub scene: Option<SceneSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoSession>,
    /// Номер останньої розпочатої сесії: за ним видно, яка з сесій почалася пізніше.
    #[serde(default)]
    pub last_seq: u64,
}

impl PlayState {
    /// Номер для нової сесії — більший за номери всіх, що почалися раніше.
    pub fn next_seq(&mut self) -> u64 {
        self.last_seq += 1;
        self.last_seq
    }

    /// Сесія `seq` зі змінами `ending` закінчується (її вже прибрано зі стану): сесії, що
    /// почалися після неї, повертатимуть туди, куди повернула б вона. Ті, що почалися раніше,
    /// не чіпаємо: вони повертають до свого початку. Сесія без номера (`seq == 0`, файл старої
    /// версії) нічого не передає — порядок невідомий.
    pub fn hand_over(&mut self, seq: u64, ending: &Undo) {
        if seq == 0 {
            return;
        }
        if let Some(game) = self.game.as_mut().filter(|g| g.seq > seq) {
            ending.hand_over(&mut game.undo);
        }
        if let Some(scene) = self.scene.as_mut().filter(|s| s.seq > seq) {
            ending.hand_over(&mut scene.undo);
        }
        if let (Some(mine), Some(auto)) = (&ending.sound, self.auto.as_mut().filter(|a| a.seq > seq)) {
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
        Undo { power: Some(Change { before: before.into(), after: after.into() }), ..Undo::default() }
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
    fn screen_hands_over_per_monitor() {
        let screen = |monitor: &str, before: u32, after: u32| ScreenChange {
            monitor: monitor.into(),
            hz: Some(Change { before, after }),
            hdr: None,
        };
        // A scene: 144 -> 60 on both monitors; then a newer scene: 60 -> 144 on the first one only.
        let older = Undo { screen: vec![screen("A", 144, 60), screen("B", 75, 60)], ..Undo::default() };
        let mut newer = Undo { screen: vec![screen("A", 60, 144)], ..Undo::default() };
        older.hand_over(&mut newer);
        assert_eq!(newer.screen[0].hz.as_ref().map(|c| c.before), Some(144));
        assert_eq!(newer.screen.len(), 1, "the other monitor is not added");
        // The rate was changed by hand since: nothing to return.
        assert_eq!(newer.screen[0].hz.as_ref().and_then(|c| c.back(&120)), None);
        let old: Undo = serde_json::from_str(r#"{"power":{"before":"a","after":"b"}}"#).expect("old file");
        assert!(old.screen.is_empty());
        assert!(!serde_json::to_string(&old).expect("json").contains("screen"));
    }

    #[test]
    fn sound_hand_over_reaches_the_auto_rule() {
        let ending =
            Undo { sound: Some(Change { before: Some("flat".into()), after: Some("game".into()) }), power: None, screen: Vec::new() };
        let mut state = PlayState {
            auto: Some(AutoSession {
                rule: "x.exe".into(),
                change: Change { before: Some("game".into()), after: Some("voice".into()) },
                seq: 2,
            }),
            ..PlayState::default()
        };
        state.hand_over(1, &ending);
        assert_eq!(state.auto.expect("правило").change.before.as_deref(), Some("flat"));
    }

    fn game(seq: u64, undo: Undo) -> GameSession {
        GameSession {
            pid: 1,
            created: 1,
            path: "g.exe".into(),
            title: "G".into(),
            started: 0,
            undo,
            raised: None,
            lowered: Vec::new(),
            seq,
        }
    }

    fn scene(seq: u64, undo: Undo) -> SceneSession {
        SceneSession { id: "work".into(), by_app: None, undo, seq }
    }

    #[test]
    fn older_session_ending_first_hands_over_in_the_state() {
        // Сцена (1): Balanced → Saver; потім гра (2): Saver → High; сцену вимикають першою.
        let mut state = PlayState { game: Some(game(2, power("saver", "high"))), last_seq: 2, ..PlayState::default() };
        let ending = scene(1, power("balanced", "saver"));
        state.hand_over(ending.seq, &ending.undo);
        let back = state.game.expect("гра").undo.power.and_then(|c| c.back(&"high".to_string()));
        assert_eq!(back.as_deref(), Some("balanced"));
    }

    #[test]
    fn newer_session_ending_first_leaves_the_older_one_alone() {
        // Гра (1): Balanced → High; потім сцена «Робота» (2): High → Balanced.
        let mut state = PlayState {
            game: Some(game(1, power("balanced", "high"))),
            scene: Some(scene(2, power("high", "balanced"))),
            last_seq: 2,
            ..PlayState::default()
        };
        // Сцену вимикають: живлення повертається на High.
        let ending = state.scene.take().expect("сцена");
        state.hand_over(ending.seq, &ending.undo);
        let current = ending.undo.power.as_ref().and_then(|c| c.back(&"balanced".to_string())).expect("назад");
        assert_eq!(current, "high");
        // Гра закінчується: назад на Balanced, як було до гри.
        let back = state.game.expect("гра").undo.power.and_then(|c| c.back(&current));
        assert_eq!(back.as_deref(), Some("balanced"));
    }

    #[test]
    fn game_ending_does_not_rebase_the_auto_rule_started_before_it() {
        // Правило (1): «p0» → «a»; потім гра (2): «a» → «p0» (пресет гри той самий, що до правила).
        let mut state = PlayState {
            auto: Some(AutoSession {
                rule: "x.exe".into(),
                change: Change { before: Some("p0".into()), after: Some("a".into()) },
                seq: 1,
            }),
            game: Some(game(
                2,
                Undo { sound: Some(Change { before: Some("a".into()), after: Some("p0".into()) }), power: None, screen: Vec::new() },
            )),
            last_seq: 2,
            ..PlayState::default()
        };
        let ending = state.game.take().expect("гра");
        state.hand_over(ending.seq, &ending.undo);
        let current = ending.undo.sound.as_ref().and_then(|c| c.back(&Some("p0".to_string()))).expect("назад");
        assert_eq!(current.as_deref(), Some("a"));
        // Правило перестає діяти: назад до «p0».
        let back = state.auto.expect("правило").change.back(&current);
        assert_eq!(back, Some(Some("p0".to_string())));
    }

    #[test]
    fn sessions_from_an_old_file_get_no_hand_over() {
        // Файл попередньої версії: номерів немає (усі 0), тож порядок невідомий — нічого не передаємо.
        let mut state: PlayState = serde_json::from_str(
            r#"{"game":{"pid":1,"created":1,"path":"g.exe","title":"G","started":0,
                "undo":{"power":{"before":"saver","after":"high"}}},
               "scene":{"id":"work","undo":{"power":{"before":"balanced","after":"saver"}}}}"#,
        )
        .expect("старий файл");
        assert_eq!((state.last_seq, state.game.as_ref().expect("гра").seq), (0, 0));
        let ending = state.scene.take().expect("сцена");
        state.hand_over(ending.seq, &ending.undo);
        assert_eq!(state.game.expect("гра").undo, power("saver", "high"));
    }

    #[test]
    fn new_sessions_are_numbered_after_old_ones() {
        let mut state = PlayState::default();
        assert_eq!((state.next_seq(), state.next_seq()), (1, 2));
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
        let dir = crate::testutil::TempDir::new("opti-play-test");
        let path = dir.path().join("play.json");
        let state = PlayState {
            game: Some(GameSession {
                pid: 10,
                created: 99,
                path: r"D:\g\a.exe".into(),
                title: "A".into(),
                started: 5,
                undo: Undo {
                    sound: Some(Change { before: Some("balanced".into()), after: Some("steps".into()) }),
                    ..Undo::default()
                },
                raised: Some(Priority { pid: 10, created: 99, class: NORMAL }),
                lowered: vec![Priority { pid: 20, created: 7, class: NORMAL }],
                seq: 2,
            }),
            scene: None,
            auto: Some(AutoSession {
                rule: r"D:\x.exe".into(),
                change: Change { before: Some("balanced".into()), after: Some("bass".into()) },
                seq: 1,
            }),
            last_seq: 2,
        };
        state.save(&path).expect("запис");
        assert_eq!(PlayState::load(&path), state);
        PlayState::default().save(&path).expect("порожній");
        assert!(!path.exists());
        PlayState::default().save(&path).expect("повторно без файлу");
    }
}
