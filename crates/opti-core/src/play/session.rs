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

    /// Ця зміна ще попереду, а зараз діє `current`. Якщо їй завадить збій, повертатись треба звідси
    /// туди ж; `None` — повертати було б нічого.
    pub fn if_not_made(&self, current: &T) -> Option<Change<T>> {
        (*current != self.before && *current != self.after)
            .then(|| Change { before: self.before.clone(), after: current.clone() })
    }
}

impl Undo {
    pub fn is_empty(&self) -> bool {
        self.sound.is_none() && self.power.is_none()
    }

    /// Нова сесія перебирає лише ті зміни, для яких має власний вибір.
    pub fn pass_to(&mut self, newer: &mut Undo) {
        self.hand_over(newer);
        if newer.sound.is_some() {
            self.sound = None;
        }
        if newer.power.is_some() {
            self.power = None;
        }
    }

    /// Як [`Self::pass_to`], але зміни `newer` ще попереду: див. [`Change::if_not_made`].
    pub fn pass_ahead(&mut self, newer: &mut Undo) {
        let planned = newer.clone();
        self.pass_to(newer);
        if let (Some(now), Some(change)) = (planned.sound, &newer.sound) {
            self.sound = change.if_not_made(&now.before);
        }
        if let (Some(now), Some(change)) = (planned.power, &newer.power) {
            self.power = change.if_not_made(&now.before);
        }
    }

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

/// Гра, що закінчилась: те, що піде в журнал (`GameLog::record`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Played {
    pub path: String,
    pub title: String,
    pub seconds: u64,
    /// Коли закінчилась (Unix, с).
    pub ended: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayState {
    #[serde(default)]
    pub game: Option<GameSession>,
    #[serde(default)]
    pub scene: Option<SceneSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoSession>,
    /// Сесія вже закінчилася, але ці зміни ще не вдалося повернути.
    #[serde(default, skip_serializing_if = "Undo::is_empty")]
    pub pending: Undo,
    /// Зіграні ігри, які не вдалося дописати в журнал (`games.json` був зайнятий).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub played: Vec<Played>,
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
    pub fn hand_over(&mut self, seq: u64, ending: &Undo) -> Undo {
        let mut now = ending.clone();
        if seq == 0 {
            return now;
        }
        // Вибір успадковує найближча наступна сесія, навіть якщо значення збігаються.
        let sound = [
            self.game.as_mut().and_then(|g| Some((g.seq, g.undo.sound.as_mut()?))),
            self.scene.as_mut().and_then(|s| Some((s.seq, s.undo.sound.as_mut()?))),
            self.auto.as_mut().map(|a| (a.seq, &mut a.change)),
        ];
        if let Some((_, next)) = sound.into_iter().flatten().filter(|(n, _)| *n > seq).min_by_key(|(n, _)| *n) {
            if let Some(change) = now.sound.take() {
                change.hand_over(next);
            }
        }
        if let Some(game) = self.game.as_mut().filter(|g| g.seq > seq) {
            now.pass_to(&mut game.undo);
        }
        if let Some(scene) = self.scene.as_mut().filter(|s| s.seq > seq) {
            now.pass_to(&mut scene.undo);
        }
        now.pass_to(&mut self.pending);
        now
    }

    /// The user chose the power plan themselves (the optimization on the «Оптимізація» page): nothing
    /// that ends later may take it back, even when it is the very plan a game or scene had set.
    pub fn forget_power(&mut self) {
        let sessions = [self.game.as_mut().map(|g| &mut g.undo), self.scene.as_mut().map(|s| &mut s.undo)];
        for undo in sessions.into_iter().flatten().chain([&mut self.pending]) {
            undo.power = None;
        }
    }

    /// Rules of «Звук за програмами» wait while a scene or game mode with its own sound is on,
    /// unless they outrank them (`over_scenes`). A scene or game without its own sound never
    /// stops them.
    pub fn rules_paused(&self, over_scenes: bool) -> bool {
        let own_sound = self.scene.as_ref().is_some_and(|s| s.undo.sound.is_some())
            || self.game.as_ref().is_some_and(|g| g.undo.sound.is_some());
        !over_scenes && own_sound
    }

    /// A rule holds the sound on top of a scene or game with its own sound (it outranked them
    /// when that session started).
    pub fn rule_over_session(&self) -> bool {
        let Some(auto) = &self.auto else { return false };
        let below = |seq: u64, own: bool| own && seq < auto.seq;
        self.scene.as_ref().is_some_and(|s| below(s.seq, s.undo.sound.is_some()))
            || self.game.as_ref().is_some_and(|g| below(g.seq, g.undo.sound.is_some()))
    }

    /// A scene or game with its own sound started after the rule: it holds the sound now.
    pub fn session_over_rule(&self) -> bool {
        let Some(auto) = &self.auto else { return false };
        let above = |seq: u64, own: bool| own && seq > auto.seq;
        self.scene.as_ref().is_some_and(|s| above(s.seq, s.undo.sound.is_some()))
            || self.game.as_ref().is_some_and(|g| above(g.seq, g.undo.sound.is_some()))
    }

    /// Preset `id` is deleted: whatever was to return to it returns to `instead`. A new preset may
    /// get the same id. `true` — something changed.
    pub fn forget_sound(&mut self, id: &str, instead: &str) -> bool {
        let sounds = [
            self.game.as_mut().and_then(|g| g.undo.sound.as_mut()),
            self.scene.as_mut().and_then(|s| s.undo.sound.as_mut()),
            self.auto.as_mut().map(|a| &mut a.change),
            self.pending.sound.as_mut(),
        ];
        let mut changed = false;
        for change in sounds.into_iter().flatten().filter(|c| c.before.as_deref() == Some(id)) {
            change.before = Some(instead.to_string());
            changed = true;
        }
        changed
    }

    /// A scene or game with sound `wanted` starts while a rule holds the sound and outranks it:
    /// the sound is not switched. The new session goes under the rule: its change starts where the
    /// rule would have returned, the rule now returns to `wanted`, and the rule is renumbered after
    /// the new session, so whichever of them ends first hands over correctly (see
    /// [`Self::hand_over`], [`Self::finish`]). Returns the new session's number and sound change;
    /// `None` — no rule holds the sound, switch as usual.
    pub fn under_rule(&mut self, wanted: &str) -> Option<(u64, Change<Option<String>>)> {
        self.auto.as_ref()?;
        let seq = self.next_seq();
        let rule_seq = self.next_seq();
        let auto = self.auto.as_mut()?;
        auto.seq = rule_seq;
        let wanted = Some(wanted.to_string());
        let before = std::mem::replace(&mut auto.change.before, wanted.clone());
        Some((seq, Change { before, after: wanted }))
    }

    /// Session `seq` with changes `ending` ends (it is already removed from the state): hands
    /// over (see [`Self::hand_over`]) and returns what to undo now. If a rule started after the
    /// session, the rule holds the sound and the session's sound is left alone: the rule plays on
    /// and will return where the session would have.
    pub fn finish(&mut self, seq: u64, ending: &Undo) -> Undo {
        self.hand_over(seq, ending)
    }

    /// Зіпсований файл відкладається поруч (`*.broken-*`), а не затирається.
    pub fn load(path: &Path) -> Self {
        match load_json(path) {
            Load::Ok(state) => state,
            Load::Missing | Load::Broken => Self::default(),
        }
    }

    /// Жодної сесії, нічого повертати й дописувати в журнал.
    pub fn is_empty(&self) -> bool {
        self.game.is_none()
            && self.scene.is_none()
            && self.auto.is_none()
            && self.pending.is_empty()
            && self.played.is_empty()
    }

    /// Порожній стан не тримаємо на диску.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if self.is_empty() {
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
    fn what_waits_stays_until_the_next_change_is_made() {
        // «Висока» після сцени не повернулася на «Збалансовану», а нова сцена вмикає «Економію».
        let mut pending = power("balanced", "high");
        let mut newer = power("high", "saver");
        pending.pass_ahead(&mut newer);
        assert_eq!((&newer, &pending), (&power("balanced", "saver"), &power("balanced", "high")));
        // Користувач уже змінив схему сам: старе більше не чекає.
        let mut newer = power("saver", "high");
        pending.pass_ahead(&mut newer);
        assert_eq!((newer, pending), (power("saver", "high"), Undo::default()));
        // Нова сцена живлення не змінює.
        let mut pending = power("balanced", "high");
        pending.pass_ahead(&mut Undo::default());
        assert_eq!(pending, power("balanced", "high"));
    }

    #[test]
    fn sound_hand_over_reaches_the_auto_rule() {
        let ending =
            Undo { sound: Some(Change { before: Some("flat".into()), after: Some("game".into()) }), power: None };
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
                Undo { sound: Some(Change { before: Some("a".into()), after: Some("p0".into()) }), power: None },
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

    /// The app's sound decisions (`opti-app/src/play.rs`: `activate_scene`, `start_game`,
    /// `deactivate_scene_quietly`, `finish_game`, `auto_decide`) over `PlayState`, with the
    /// current preset in a field instead of Equalizer APO.
    struct Sim {
        state: PlayState,
        sound: Option<String>,
        over_scenes: bool,
    }

    #[derive(Clone, Copy, Debug)]
    enum Kind {
        Scene,
        Game,
    }

    const KINDS: [Kind; 2] = [Kind::Scene, Kind::Game];

    impl Sim {
        fn new(over_scenes: bool) -> Self {
            Sim { state: PlayState::default(), sound: Some("p0".into()), over_scenes }
        }

        fn sound(&self) -> Option<&str> {
            self.sound.as_deref()
        }

        /// `set_sound`.
        fn set(&mut self, id: &str) -> Option<Change<Option<String>>> {
            let before = self.sound.clone();
            self.sound = Some(id.into());
            Some(Change { before, after: self.sound.clone() })
        }

        /// `undo_sound`.
        fn undo(&mut self, change: &Change<Option<String>>) {
            if let Some(back) = change.back(&self.sound) {
                self.sound = back;
            }
        }

        /// `activate_scene` / `start_game`.
        fn start(&mut self, kind: Kind, sound: Option<&str>) {
            let under = sound.filter(|_| self.over_scenes).and_then(|id| self.state.under_rule(id));
            let (seq, change) = match under {
                Some((seq, change)) => (seq, Some(change)),
                None => {
                    let change = sound.and_then(|id| self.set(id));
                    (self.state.next_seq(), change)
                }
            };
            let undo = Undo { sound: change, power: None };
            match kind {
                Kind::Scene => self.state.scene = Some(scene(seq, undo)),
                Kind::Game => self.state.game = Some(game(seq, undo)),
            }
        }

        /// `deactivate_scene_quietly` / `finish_game`.
        fn end(&mut self, kind: Kind) {
            let (seq, undo) = match kind {
                Kind::Scene => self.state.scene.take().map(|s| (s.seq, s.undo)),
                Kind::Game => self.state.game.take().map(|g| (g.seq, g.undo)),
            }
            .expect("session");
            if let Some(change) = self.state.finish(seq, &undo).sound {
                self.undo(&change);
            }
        }

        /// `auto_decide`: `preset` — the rule that applies now, `None` — none.
        fn rule(&mut self, preset: Option<&str>) {
            if self.state.rules_paused(self.over_scenes) {
                return;
            }
            match (self.state.auto.clone(), preset) {
                (None, None) => {}
                (Some(s), None) => {
                    self.state.hand_over(s.seq, &Undo { sound: Some(s.change.clone()), power: None });
                    self.undo(&s.change);
                    self.state.auto = None;
                }
                (session, Some(preset)) => {
                    let wanted = Some(preset.to_string());
                    let base = match &session {
                        Some(s) if self.sound == s.change.after => s.change.before.clone(),
                        _ => self.sound.clone(),
                    };
                    self.sound = wanted.clone();
                    let seq = self.state.next_seq();
                    self.state.auto =
                        Some(AutoSession { rule: "r.exe".into(), change: Change { before: base, after: wanted }, seq });
                }
            }
        }
    }

    #[test]
    fn over_scenes_rule_opened_during_a_session_wins_and_hands_back_to_it() {
        for kind in KINDS {
            let mut sim = Sim::new(true);
            sim.start(kind, Some("s"));
            assert_eq!(sim.sound(), Some("s"), "{kind:?}");
            // Row 1: a program with rule R opens → R.
            sim.rule(Some("r"));
            assert_eq!(sim.sound(), Some("r"), "{kind:?}: row 1");
            // Row 2: the program closes while the session still runs → S.
            sim.rule(None);
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: row 2");
            sim.end(kind);
            assert_eq!(sim.sound(), Some("p0"), "{kind:?}");
        }
    }

    #[test]
    fn over_scenes_session_starting_during_a_rule_waits_under_it() {
        for kind in KINDS {
            let mut sim = Sim::new(true);
            sim.rule(Some("r"));
            // Row 3: a session with S starts → stays R; after the program closes → S.
            sim.start(kind, Some("s"));
            assert_eq!(sim.sound(), Some("r"), "{kind:?}: row 3, the rule holds");
            sim.rule(None);
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: row 3, after the program");
            sim.end(kind);
            assert_eq!(sim.sound(), Some("p0"), "{kind:?}: back to the start");
        }
    }

    #[test]
    fn over_scenes_session_ending_during_a_rule_leaves_it_and_returns_to_the_start() {
        for kind in KINDS {
            for session_first in [true, false] {
                let mut sim = Sim::new(true);
                if session_first {
                    sim.start(kind, Some("s"));
                    sim.rule(Some("r"));
                } else {
                    sim.rule(Some("r"));
                    sim.start(kind, Some("s"));
                }
                // Row 4: the session ends → stays R; after the program closes → the sound from before.
                sim.end(kind);
                assert_eq!(sim.sound(), Some("r"), "{kind:?}, session first {session_first}: row 4, the rule holds");
                sim.rule(None);
                assert_eq!(sim.sound(), Some("p0"), "{kind:?}, session first {session_first}: row 4, after");
            }
        }
    }

    #[test]
    fn over_scenes_session_ending_keeps_a_rule_with_the_same_preset() {
        // The rule's preset is the session's own: the session ending must not switch it off.
        for kind in KINDS {
            let mut sim = Sim::new(true);
            sim.start(kind, Some("s"));
            sim.rule(Some("s"));
            sim.end(kind);
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: the rule holds");
            sim.rule(None);
            assert_eq!(sim.sound(), Some("p0"), "{kind:?}");
        }
    }

    #[test]
    fn over_scenes_two_sessions_under_a_rule_end_in_any_order() {
        // Game G, then rule R, then scene S under it: G → S → R stacked; either session ends first.
        for game_first in [true, false] {
            let mut sim = Sim::new(true);
            sim.start(Kind::Game, Some("g"));
            sim.rule(Some("r"));
            sim.start(Kind::Scene, Some("s"));
            assert_eq!(sim.sound(), Some("r"));
            let (first, second) = if game_first { (Kind::Game, Kind::Scene) } else { (Kind::Scene, Kind::Game) };
            sim.end(first);
            assert_eq!(sim.sound(), Some("r"), "game first {game_first}");
            sim.rule(None);
            let left = if game_first { "s" } else { "g" };
            assert_eq!(sim.sound(), Some(left), "game first {game_first}");
            sim.end(second);
            assert_eq!(sim.sound(), Some("p0"), "game first {game_first}");
        }
    }

    #[test]
    fn rule_over_session_only_when_the_rule_sits_above_a_session_with_sound() {
        let sound = Undo { sound: Some(Change { before: None, after: Some("s".into()) }), power: None };
        let auto = |seq| AutoSession { rule: "x.exe".into(), change: Change { before: None, after: None }, seq };
        let scene = |seq, undo: &Undo| SceneSession { id: "work".into(), by_app: None, undo: undo.clone(), seq };
        let mut state = PlayState { auto: Some(auto(3)), scene: Some(scene(2, &sound)), ..PlayState::default() };
        assert!(state.rule_over_session());
        state.scene = Some(scene(4, &sound));
        assert!(!state.rule_over_session(), "the scene is on top");
        state.scene = Some(scene(2, &Undo::default()));
        assert!(!state.rule_over_session(), "a scene without its own sound");
        state.auto = None;
        assert!(!state.rule_over_session());
    }

    #[test]
    fn session_without_its_own_sound_never_pauses_rules() {
        for kind in KINDS {
            for over_scenes in [false, true] {
                let mut sim = Sim::new(over_scenes);
                sim.start(kind, None);
                assert!(!sim.state.rules_paused(over_scenes));
                sim.rule(Some("r"));
                assert_eq!(sim.sound(), Some("r"), "{kind:?}, over {over_scenes}");
                sim.end(kind);
                assert_eq!(sim.sound(), Some("r"), "{kind:?}, over {over_scenes}: the rule still runs");
                sim.rule(None);
                assert_eq!(sim.sound(), Some("p0"), "{kind:?}, over {over_scenes}");
            }
        }
    }

    #[test]
    fn without_over_scenes_a_session_with_sound_pauses_rules() {
        for kind in KINDS {
            // The session first: the rule's program opens and closes, nothing changes.
            let mut sim = Sim::new(false);
            sim.start(kind, Some("s"));
            assert!(sim.state.rules_paused(false));
            sim.rule(Some("r"));
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: paused");
            sim.end(kind);
            assert_eq!(sim.sound(), Some("p0"), "{kind:?}");
            // The rule first: the session takes the sound and gives it back to the rule when it ends.
            let mut sim = Sim::new(false);
            sim.rule(Some("r"));
            sim.start(kind, Some("s"));
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: the session wins");
            sim.rule(None);
            assert_eq!(sim.sound(), Some("s"), "{kind:?}: paused, the rule stays");
            sim.end(kind);
            assert_eq!(sim.sound(), Some("r"), "{kind:?}: back to the rule");
            sim.rule(None);
            assert_eq!(sim.sound(), Some("p0"), "{kind:?}");
        }
    }

    #[test]
    fn a_plan_chosen_by_the_user_is_not_taken_back() {
        let sound = Some(Change { before: Some("flat".into()), after: Some("steps".into()) });
        let mut state = PlayState {
            game: Some(game(1, Undo { sound: sound.clone(), ..power("balanced", "high") })),
            scene: Some(scene(2, power("high", "high"))),
            pending: power("saver", "balanced"),
            ..PlayState::default()
        };
        state.forget_power();
        assert_eq!(state.game.expect("гра").undo, Undo { sound, power: None }, "the sound still returns");
        assert!(state.scene.expect("сцена").undo.is_empty() && state.pending.is_empty());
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
            pending: Undo::default(),
            auto: Some(AutoSession {
                rule: r"D:\x.exe".into(),
                change: Change { before: Some("balanced".into()), after: Some("bass".into()) },
                seq: 1,
            }),
            played: Vec::new(),
            last_seq: 2,
        };
        state.save(&path).expect("запис");
        assert_eq!(PlayState::load(&path), state);
        PlayState::default().save(&path).expect("порожній");
        assert!(!path.exists());
        PlayState::default().save(&path).expect("повторно без файлу");
    }
}
