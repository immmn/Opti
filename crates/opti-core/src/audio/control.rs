//! Перемикання звуку: на що діє дія, який пресет вмикається і що пишеться в конфіг.
//!
//! «Ціль» дії — пристрій, що зараз грає, якщо за ним закріплено власний пресет,
//! інакше загальний пресет. Перемикання цілі не зачіпає ні інших пристроїв, ні
//! загального пресета. Автоматика (сцени, ігровий режим, правила програм) міняє
//! лише загальний пресет: закріплений сильніший.

use super::apo::Layout;
use super::{switch, Engine, Library, Preset, FLAT};
use crate::settings::SoundSettings;
use std::io;

/// Що зробити.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Move {
    /// Увімкнути пресет на цілі (вибір у вікні, у треї, з командного рядка).
    Apply(String),
    /// Увімкнути загальний пресет, хоч би який пристрій грав (сцени, ігровий режим, правила).
    ApplyGeneral(String),
    /// Гортання обраних: +1 — наступний, −1 — попередній.
    Step(i32),
    /// Перемикання між пресетом і «без обробки».
    Bypass,
    /// A/B: повернутися до пресета, що грав перед останнім.
    Compare,
}

/// На що подіяла дія.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    General,
    /// Закріплений пристрій (його ідентифікатор).
    Device(String),
}

#[derive(Debug)]
pub enum Failure {
    /// Немає обраних пресетів — гортати нічого.
    NoFavorites,
    /// Порівнювати ні з чим.
    NoCompare,
    /// Такого пресета немає.
    Unknown,
    Io(io::Error),
}

/// Результат дії: де і який пресет тепер грає.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switched {
    pub target: Target,
    pub preset: String,
}

/// Що відомо про пристрої в момент дії.
#[derive(Debug, Clone, Copy, Default)]
pub struct Devices<'a> {
    /// Пристрій виводу, що зараз грає; `None` — невідомо.
    pub playing: Option<&'a str>,
    /// Усі пристрої виводу з Equalizer APO — щоб загальний пресет дістався незакріпленим.
    pub all: &'a [String],
}

/// Ціль дії: закріплений пристрій, що грає, інакше загальний пресет.
pub fn target(sound: &SoundSettings, playing: Option<&str>) -> Target {
    match playing.and_then(|id| sound.device(id)) {
        Some(device) => Target::Device(device.id.clone()),
        None => Target::General,
    }
}

/// Що зараз грає на цілі: ціль і її пресет. Для закріпленого пристрою — його пресет,
/// для загальної цілі — той, що записано в конфігу (`general`; `None` — Opti не керує конфігом).
pub fn active(sound: &SoundSettings, general: Option<String>, playing: Option<&str>) -> (Target, Option<String>) {
    match target(sound, playing) {
        Target::Device(id) => {
            let preset = sound.device(&id).map(|d| d.preset.clone());
            (Target::Device(id), preset)
        }
        Target::General => (Target::General, general),
    }
}

/// Вмикає чернетку (пресет, якого може ще не бути в бібліотеці) на цілі, щоб чути зміни
/// під час редагування. Налаштування й пам'ять перемикання не міняються.
pub fn preview(
    engine: &Engine,
    library: &Library,
    sound: &SoundSettings,
    draft: &Preset,
    devices: Devices,
) -> Result<(), Failure> {
    let target = target(sound, devices.playing);
    let flat = library.get(FLAT);
    let general_id = engine.current();
    let general = match target {
        Target::General => draft,
        Target::Device(_) => {
            general_id.as_deref().and_then(|id| library.get(id)).or(flat).ok_or(Failure::Unknown)?
        }
    };
    let pinned = sound
        .devices
        .iter()
        .filter_map(|d| {
            let heard = match &target {
                Target::Device(id) if d.id.eq_ignore_ascii_case(id) => draft,
                _ => library.get(&d.preset).or(flat)?,
            };
            Some((d.id.as_str(), heard))
        })
        .collect();
    engine.apply_layout(&Layout { general, pinned, rest: devices.all, mic: None }).map_err(Failure::Io)
}

/// Виконує дію: вирішує, що ввімкнути, оновлює пам'ять перемикання в `sound`
/// і записує конфіг. Якщо дію виконати не можна, нічого не змінюється.
pub fn perform(
    engine: &Engine,
    library: &Library,
    sound: &mut SoundSettings,
    action: &Move,
    devices: Devices,
) -> Result<Switched, Failure> {
    let target = match action {
        Move::ApplyGeneral(_) => Target::General,
        _ => target(sound, devices.playing),
    };
    let exists = |id: &str| library.get(id).is_some();
    let order: Vec<String> = sound.favorites.iter().filter(|id| exists(id)).cloned().collect();
    let general_now = engine.current();

    // Що грає на цілі та її пам'ять: у пристрою вони свої.
    let pinned = match &target {
        Target::Device(id) => sound.device(id),
        Target::General => None,
    };
    let (current, last, previous) = match pinned {
        Some(device) => {
            (Some(device.preset.as_str()), device.last_preset.as_deref(), device.previous_preset.as_deref())
        }
        None => (general_now.as_deref(), sound.last_preset.as_deref(), sound.previous_preset.as_deref()),
    };
    let id = match action {
        Move::Apply(id) | Move::ApplyGeneral(id) => id.as_str(),
        Move::Step(delta) => switch::step_target(&order, current, last, *delta).ok_or(Failure::NoFavorites)?,
        Move::Bypass => switch::bypass_target(&order, current, last, exists).ok_or(Failure::NoFavorites)?,
        Move::Compare => switch::compare_target(last, previous, exists).ok_or(Failure::NoCompare)?,
    };
    let preset = library.get(id).ok_or(Failure::Unknown)?;

    // Новий стан збираємо на копії: якщо конфіг записати не вдасться, пам'ять не зміниться.
    let mut next = sound.clone();
    let general_id = match &target {
        Target::General => {
            next.remember(&preset.id);
            preset.id.clone()
        }
        Target::Device(device) => {
            if let Some(device) = next.device_mut(device) {
                device.play(&preset.id);
            }
            // Opti ще не керувала конфігом — решта пристроїв лишається без обробки.
            general_now.unwrap_or_else(|| FLAT.to_string())
        }
    };
    let flat = library.get(FLAT);
    let layout = Layout {
        general: library.get(&general_id).or(flat).ok_or(Failure::Unknown)?,
        pinned: next.devices.iter().filter_map(|d| Some((d.id.as_str(), library.get(&d.preset).or(flat)?))).collect(),
        rest: devices.all,
        mic: None,
    };
    engine.apply_layout(&layout).map_err(Failure::Io)?;

    let switched = Switched { target, preset: preset.id.clone() };
    *sound = next;
    Ok(switched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";
    const SPEAKERS: &str = "{0.0.0.00000000}.{3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}";
    const MONITOR: &str = "{0.0.0.00000000}.{49432f33-89ff-4d98-9469-519a79becc50}";

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Тимчасова тека «config» зі станом, який тести міняють діями, як це робить програма.
    struct Rig {
        dir: PathBuf,
        library: Library,
        sound: SoundSettings,
        all: Vec<String>,
    }

    impl Rig {
        /// Загальний пресет «warm» (перед ним грав «rock»); навушники — «voice», колонки — «bass».
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("opti-control-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("тимчасова тека");
            let mut rig = Rig {
                dir,
                library: Library::builtin(),
                sound: SoundSettings::default(),
                all: [HEADPHONES, SPEAKERS, MONITOR].iter().map(|s| s.to_string()).collect(),
            };
            rig.sound.favorites = ["balanced", "bass", "voice", "rock"].map(String::from).to_vec();
            rig.act(Move::Apply("rock".into()), None).expect("запис");
            rig.act(Move::Apply("warm".into()), None).expect("запис");
            rig.sound.pin(HEADPHONES, "Навушники", "voice");
            rig.sound.pin(SPEAKERS, "Колонки", "bass");
            rig.act(Move::ApplyGeneral("warm".into()), None).expect("запис");
            rig
        }

        fn engine(&self) -> Engine {
            Engine::new(&self.dir)
        }

        fn act(&mut self, action: Move, playing: Option<&str>) -> Result<Switched, Failure> {
            let devices = Devices { playing, all: &self.all };
            perform(&Engine::new(&self.dir), &self.library, &mut self.sound, &action, devices)
        }

        /// Пресет, записаний у конфіг для закріпленого пристрою.
        fn written(&self, device: &str) -> Option<String> {
            self.engine().device_presets().into_iter().find(|(id, _)| id == device).map(|(_, preset)| preset)
        }

        fn config(&self) -> String {
            fs::read_to_string(self.dir.join("config.txt")).expect("config.txt")
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn switching_the_playing_device_leaves_other_devices_and_the_general_preset_alone() {
        let mut rig = Rig::new();
        let speakers_before = rig.sound.device(SPEAKERS).cloned();
        let general_before = (rig.sound.last_preset.clone(), rig.sound.previous_preset.clone());

        let switched = rig.act(Move::Step(1), Some(HEADPHONES)).expect("перемикання");

        // Навушники перейшли на наступний обраний після «voice»...
        assert_eq!(switched, Switched { target: Target::Device(HEADPHONES.into()), preset: "rock".into() });
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("rock"));
        // ...колонки грають своє — і в налаштуваннях, і в конфігу...
        assert_eq!(rig.sound.device(SPEAKERS).cloned(), speakers_before);
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
        // ...а загальний пресет і його пам'ять ті самі.
        assert_eq!(rig.engine().current().as_deref(), Some("warm"));
        assert_eq!((rig.sound.last_preset.clone(), rig.sound.previous_preset.clone()), general_before);
    }

    #[test]
    fn bypass_on_the_playing_device_turns_processing_off_only_there() {
        let mut rig = Rig::new();
        rig.act(Move::Bypass, Some(HEADPHONES)).expect("обхід");
        assert_eq!(
            (rig.written(HEADPHONES).as_deref(), rig.written(SPEAKERS).as_deref(), rig.engine().current().as_deref()),
            (Some(FLAT), Some("bass"), Some("warm"))
        );
    }

    #[test]
    fn second_bypass_on_the_device_returns_its_own_preset() {
        let mut rig = Rig::new();
        rig.act(Move::Bypass, Some(HEADPHONES)).expect("обхід");
        let back = rig.act(Move::Bypass, Some(HEADPHONES)).expect("повернення");
        assert_eq!(back.preset, "voice");
    }

    #[test]
    fn compare_on_the_device_uses_the_pair_of_that_device() {
        let mut rig = Rig::new();
        rig.act(Move::Apply("bass".into()), Some(HEADPHONES)).expect("запис");
        // Загальна пара — «warm» і «rock», пара навушників — «bass» і «voice».
        let switched = rig.act(Move::Compare, Some(HEADPHONES)).expect("порівняння");
        assert_eq!(switched.preset, "voice");
    }

    #[test]
    fn device_without_a_second_preset_has_nothing_to_compare() {
        let mut rig = Rig::new();
        assert!(matches!(rig.act(Move::Compare, Some(HEADPHONES)), Err(Failure::NoCompare)));
    }

    #[test]
    fn choosing_a_preset_while_a_pinned_device_plays_changes_that_device() {
        let mut rig = Rig::new();
        rig.act(Move::Apply("rock".into()), Some(SPEAKERS)).expect("запис");
        assert_eq!((rig.written(SPEAKERS).as_deref(), rig.engine().current().as_deref()), (Some("rock"), Some("warm")));
    }

    #[test]
    fn unpinned_playing_device_switches_the_general_preset() {
        let mut rig = Rig::new();
        let switched = rig.act(Move::Apply("rock".into()), Some(MONITOR)).expect("запис");
        assert_eq!(switched.target, Target::General);
        assert_eq!(rig.engine().current().as_deref(), Some("rock"));
    }

    #[test]
    fn unknown_playing_device_switches_the_general_preset() {
        let mut rig = Rig::new();
        rig.act(Move::Step(1), None).expect("перемикання");
        assert_ne!(rig.engine().current().as_deref(), Some("warm"));
    }

    #[test]
    fn switching_the_general_preset_keeps_pinned_devices_as_they_were() {
        let mut rig = Rig::new();
        rig.act(Move::Apply("rock".into()), Some(MONITOR)).expect("запис");
        assert_eq!(
            (rig.written(HEADPHONES).as_deref(), rig.written(SPEAKERS).as_deref()),
            (Some("voice"), Some("bass"))
        );
    }

    #[test]
    fn automation_changes_the_general_preset_even_while_a_pinned_device_plays() {
        // Сцена чи ігровий режим: закріплений пресет сильніший, пристрій грає своє.
        let mut rig = Rig::new();
        let switched = rig.act(Move::ApplyGeneral("steps".into()), Some(HEADPHONES)).expect("запис");
        assert_eq!(switched.target, Target::General);
        assert_eq!(
            (rig.written(HEADPHONES).as_deref(), rig.engine().current().as_deref()),
            (Some("voice"), Some("steps"))
        );
    }

    #[test]
    fn general_preset_reaches_only_the_devices_without_their_own() {
        let rig = Rig::new();
        assert!(rig.config().contains("\nDevice: {49432f33-89ff-4d98-9469-519a79becc50}\n"), "{}", rig.config());
    }

    #[test]
    fn unknown_preset_is_refused_and_nothing_changes() {
        let mut rig = Rig::new();
        let (config, sound) = (rig.config(), rig.sound.clone());
        assert!(matches!(rig.act(Move::Apply("no-such-preset".into()), Some(HEADPHONES)), Err(Failure::Unknown)));
        assert_eq!((rig.config(), rig.sound.clone()), (config, sound));
    }

    #[test]
    fn stepping_without_favorites_is_refused() {
        let mut rig = Rig::new();
        rig.sound.favorites.clear();
        assert!(matches!(rig.act(Move::Step(1), Some(HEADPHONES)), Err(Failure::NoFavorites)));
    }

    #[test]
    fn deleted_favorites_are_skipped_when_stepping() {
        let mut rig = Rig::new();
        rig.sound.favorites = ["voice", "no-such-preset", "rock"].map(String::from).to_vec();
        let switched = rig.act(Move::Step(1), Some(HEADPHONES)).expect("перемикання");
        assert_eq!(switched.preset, "rock");
    }

    #[test]
    fn without_pinned_devices_the_config_is_the_plain_one() {
        let mut rig = Rig::new();
        rig.sound.unpin(HEADPHONES);
        rig.sound.unpin(SPEAKERS);
        rig.act(Move::Apply("bass".into()), Some(HEADPHONES)).expect("запис");
        assert!(rig.config().ends_with("Include: opti-preset.txt\n"), "{}", rig.config());
    }

    #[test]
    fn target_is_the_playing_device_only_when_it_is_pinned() {
        let rig = Rig::new();
        assert_eq!(target(&rig.sound, Some(HEADPHONES)), Target::Device(HEADPHONES.into()));
        assert_eq!(target(&rig.sound, Some(MONITOR)), Target::General);
        assert_eq!(target(&rig.sound, None), Target::General);
    }

    #[test]
    fn active_preset_of_a_pinned_playing_device_is_its_own() {
        let rig = Rig::new();
        let (target, preset) = active(&rig.sound, rig.engine().current(), Some(HEADPHONES));
        assert_eq!((target, preset.as_deref()), (Target::Device(HEADPHONES.into()), Some("voice")));
    }

    #[test]
    fn active_preset_of_an_unpinned_or_unknown_device_is_the_general_one() {
        let rig = Rig::new();
        for playing in [Some(MONITOR), None] {
            let (target, preset) = active(&rig.sound, rig.engine().current(), playing);
            assert_eq!((target, preset.as_deref()), (Target::General, Some("warm")));
        }
    }

    #[test]
    fn active_preset_follows_a_switch_on_the_device() {
        let mut rig = Rig::new();
        rig.act(Move::Bypass, Some(HEADPHONES)).expect("обхід");
        let (_, preset) = active(&rig.sound, rig.engine().current(), Some(HEADPHONES));
        assert_eq!(preset.as_deref(), Some(FLAT));
    }

    fn draft() -> Preset {
        let mut draft = Library::builtin().get("bass").expect("є").clone();
        draft.id = "custom_draft".into();
        draft
    }

    #[test]
    fn previewing_on_a_pinned_playing_device_changes_only_that_device() {
        let rig = Rig::new();
        let devices = Devices { playing: Some(HEADPHONES), all: &rig.all };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices).expect("запис");
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("custom_draft"));
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
        assert_eq!(rig.engine().current().as_deref(), Some("warm"));
    }

    #[test]
    fn previewing_on_an_unpinned_device_changes_the_general_preset() {
        let rig = Rig::new();
        let devices = Devices { playing: Some(MONITOR), all: &rig.all };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices).expect("запис");
        assert_eq!(rig.engine().current().as_deref(), Some("custom_draft"));
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
    }

    #[test]
    fn previewing_changes_no_settings() {
        let rig = Rig::new();
        let before = rig.sound.clone();
        let devices = Devices { playing: Some(HEADPHONES), all: &rig.all };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices).expect("запис");
        assert_eq!(rig.sound, before);
    }

    #[test]
    fn cancelling_a_preview_restores_the_device_preset() {
        let mut rig = Rig::new();
        let devices = Devices { playing: Some(HEADPHONES), all: &rig.all };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices).expect("запис");
        rig.act(Move::Apply("voice".into()), Some(HEADPHONES)).expect("повернення");
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
    }
}
