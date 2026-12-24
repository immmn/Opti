//! Перемикання звуку: на що діє дія, який пресет вмикається і що пишеться в конфіг.
//!
//! «Ціль» дії — пристрій, що зараз грає, якщо за ним закріплено власний пресет,
//! інакше загальний пресет. Перемикання цілі не зачіпає ні інших пристроїв, ні
//! загального пресета. Автоматика (сцени, ігровий режим, правила програм) міняє
//! лише загальний пресет: закріплений сильніший.

use super::apo::{Layout, Mic};
use super::denoise::Level;
use super::engine::Before;
use super::{switch, Engine, Library, Preset, FLAT};
use crate::settings::{DeviceSound, SoundSettings};
use std::io;

/// Що зробити.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Move {
    /// Увімкнути пресет на цілі (вибір у вікні, у треї, з командного рядка).
    Apply(String),
    /// Увімкнути загальний пресет, хоч би який пристрій грав (сцени, ігровий режим, правила).
    ApplyGeneral(String),
    /// Редактор зберігає ціль, навіть якщо під час прослуховування змінився вихід.
    ApplyTo(Target, String),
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
    /// Чи має хоч один пристрій вводу Equalizer APO: лише тоді в конфіг пишеться секція мікрофона.
    pub mic_apo: bool,
    /// Мікрофон сховано в застосунку: секція мікрофона пишеться рівною (`flat`) і без плагіна.
    /// Прибрати її не можна: без неї вивід утратив би `Stage: post-mix` і діяв би й на мікрофон.
    pub mic_flat: bool,
    /// Готовий рядок `VSTPlugin:` для поточного рівня шумоприглушення; `None` — без плагіна.
    /// Чи є DLL, вирішує застосунок, ядро лише вставляє рядок.
    pub plugin: Option<&'a str>,
}

/// Що зробити з мікрофоном.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicMove {
    /// Увімкнути пресет мікрофона.
    Apply(String),
    /// Перемикання між пресетом і «без обробки».
    Bypass,
    /// Змінити рівень шумоприглушення.
    Denoise(Level),
}

/// Складає розкладку конфігу: вивід разом із секцією мікрофона (коли `devices.mic_apo`).
/// Єдине місце, де вона збирається: запис виводу не губить мікрофон, а запис мікрофона — вивід.
/// `device_draft` — закріплений пристрій, що грає чернетку; `mic_draft` — чернетка мікрофона.
fn build_layout<'a>(
    library: &'a Library,
    sound: &'a SoundSettings,
    devices: Devices<'a>,
    general: &'a Preset,
    device_draft: Option<(&str, &'a Preset)>,
    mic_draft: Option<&'a Preset>,
) -> Result<Layout<'a>, Failure> {
    let flat = library.get(FLAT);
    let heard = |d: &'a DeviceSound| match device_draft {
        Some((id, draft)) if d.id.eq_ignore_ascii_case(id) => Some(draft),
        _ => library.get(&d.preset).or(flat),
    };
    let mic = if devices.mic_flat && devices.mic_apo {
        Some(Mic { preset: flat.ok_or(Failure::Unknown)?, plugin: None })
    } else if devices.mic_apo {
        let preset = mic_draft.or_else(|| library.get(&sound.mic.preset)).or(flat).ok_or(Failure::Unknown)?;
        Some(Mic { preset, plugin: devices.plugin })
    } else {
        None
    };
    Ok(Layout {
        general,
        pinned: sound.devices.iter().filter_map(|d| Some((d.id.as_str(), heard(d)?))).collect(),
        rest: devices.all,
        mic,
    })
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
            let preset = general.and_then(|_| sound.device(&id).map(|d| d.preset.clone()));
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
    target: &Target,
) -> Result<(), Failure> {
    let general_id = engine.current();
    let (general, device_draft) = match target {
        Target::General => (draft, None),
        Target::Device(id) => {
            sound.device(id).ok_or(Failure::Unknown)?;
            let general =
                general_id.as_deref().and_then(|id| library.get(id)).or(library.get(FLAT)).ok_or(Failure::Unknown)?;
            (general, Some((id.as_str(), draft)))
        }
    };
    let layout = build_layout(library, sound, devices, general, device_draft, None)?;
    engine.apply_draft(&layout).map_err(Failure::Io)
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
        Move::ApplyTo(target, _) => target.clone(),
        _ => target(sound, devices.playing),
    };
    let exists = |id: &str| library.get(id).is_some();
    let order: Vec<String> = sound.favorites.iter().filter(|id| exists(id)).cloned().collect();
    let general_now = engine.current();

    // Що грає на цілі та її пам'ять: у пристрою вони свої.
    let pinned = match &target {
        Target::Device(id) => Some(sound.device(id).ok_or(Failure::Unknown)?),
        Target::General => None,
    };
    let (current, last, previous) = match pinned {
        Some(device) => {
            (Some(device.preset.as_str()), device.last_preset.as_deref(), device.previous_preset.as_deref())
        }
        None => (general_now.as_deref(), sound.last_preset.as_deref(), sound.previous_preset.as_deref()),
    };
    let id = match action {
        Move::Apply(id) | Move::ApplyGeneral(id) | Move::ApplyTo(_, id) => id.as_str(),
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
            // Замість чернетки загального пресета — те, що було до неї. Opti ще не керувала
            // конфігом — решта пристроїв лишається без обробки.
            engine.settled().ok().flatten().unwrap_or_else(|| FLAT.to_string())
        }
    };
    let general = library.get(&general_id).or(library.get(FLAT)).ok_or(Failure::Unknown)?;
    let layout = build_layout(library, &next, devices, general, None, None)?;
    engine.apply_layout(&layout).map_err(Failure::Io)?;

    let switched = Switched { target, preset: preset.id.clone() };
    *sound = next;
    Ok(switched)
}

/// Прибирає з конфігу чернетку редактора: повертає загальний пресет, що був до неї, і пресети
/// пристроїв та мікрофона з налаштувань, а якщо Opti тоді конфігом не керувала — конфіг користувача.
/// Без чернетки не чіпає нічого: звук уже перемкнули, а рядки в конфіг міг дописати користувач.
/// Пресет, якого вже немає, замінює останній увімкнений або «без обробки». Чужий конфіг і
/// налаштування не змінює. `true` — конфіг переписано.
pub fn restore(engine: &Engine, library: &Library, sound: &SoundSettings, devices: Devices) -> Result<bool, Failure> {
    let before = match engine.draft().map_err(Failure::Io)? {
        None => return Ok(false),
        Some(Before::UserConfig) => return engine.detach().map(|()| true).map_err(Failure::Io),
        Some(Before::Preset(id)) => id,
    };
    let general = library
        .get(&before)
        .or_else(|| library.get(sound.last_preset.as_deref()?))
        .or(library.get(FLAT))
        .ok_or(Failure::Unknown)?;
    let layout = build_layout(library, sound, devices, general, None, None)?;
    engine.apply_layout(&layout).map_err(Failure::Io)?;
    Ok(true)
}

/// Прибирає з конфігу пресет `id`, який зараз видалять, разом із чернеткою редактора: там, де він
/// грав, — «без обробки». `sound` — налаштування вже без нього. `false` — пресет не грає, конфіг
/// не змінено.
pub fn take_out(
    engine: &Engine,
    library: &Library,
    sound: &SoundSettings,
    id: &str,
    devices: Devices,
) -> Result<bool, Failure> {
    let draft = engine.draft().map_err(Failure::Io)?;
    if draft == Some(Before::UserConfig) {
        return engine.detach().map(|()| true).map_err(Failure::Io);
    }
    let general = match engine.settled() {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(Failure::Io(e)),
        general => general.ok().flatten(),
    };
    let plays = draft.is_some()
        || general.as_deref() == Some(id)
        || engine.device_presets().iter().any(|(_, preset)| preset == id)
        || engine.mic_current().as_deref() == Some(id);
    if !plays {
        return Ok(false);
    }
    let general = general.filter(|general| general != id).and_then(|general| library.get(&general));
    let general = general.or(library.get(FLAT)).ok_or(Failure::Unknown)?;
    let layout = build_layout(library, sound, devices, general, None, None)?;
    engine.apply_layout(&layout).map_err(Failure::Io)?;
    Ok(true)
}

/// Виконує дію над мікрофоном і записує конфіг разом із закріпленим виводом.
/// Повертає пресет, що тепер грає на мікрофоні. Без Equalizer APO на вводі або коли Opti
/// не керує конфігом — `Unknown`: чужий конфіг не перебираємо, інакше вивід став би «flat».
/// Якщо конфіг записати не вдалося, `sound` не змінюється.
pub fn perform_mic(
    engine: &Engine,
    library: &Library,
    sound: &mut SoundSettings,
    action: &MicMove,
    devices: Devices,
) -> Result<String, Failure> {
    // Загальний пресет виводу лишається як є.
    let general_id = engine.current().filter(|_| devices.mic_apo).ok_or(Failure::Unknown)?;
    let mut next = sound.clone();
    match action {
        MicMove::Apply(id) => {
            let preset = library.get(id).ok_or(Failure::Unknown)?;
            next.mic.preset = preset.id.clone();
        }
        MicMove::Bypass => {
            let current = sound.mic.preset.as_str();
            if current != FLAT {
                next.mic.last_preset = Some(current.to_string());
                next.mic.preset = FLAT.to_string();
            } else {
                let back = sound.mic.last_preset.as_deref().ok_or(Failure::NoFavorites)?;
                next.mic.preset = library.get(back).ok_or(Failure::NoFavorites)?.id.clone();
            }
        }
        MicMove::Denoise(level) => next.mic.denoise = *level,
    }
    if next.mic.preset != FLAT {
        next.mic.last_preset = Some(next.mic.preset.clone());
    }
    let general = library.get(&general_id).or(library.get(FLAT)).ok_or(Failure::Unknown)?;
    let layout = build_layout(library, &next, devices, general, None, None)?;
    engine.apply_layout(&layout).map_err(Failure::Io)?;
    let playing = next.mic.preset.clone();
    *sound = next;
    Ok(playing)
}

/// Вмикає чернетку на мікрофоні, щоб чути зміни під час редагування. Налаштування не міняються.
/// Як і [`perform_mic`], лише коли Opti керує конфігом.
pub fn preview_mic(
    engine: &Engine,
    library: &Library,
    sound: &SoundSettings,
    draft: &Preset,
    devices: Devices,
) -> Result<(), Failure> {
    let general_id = engine.current().filter(|_| devices.mic_apo).ok_or(Failure::Unknown)?;
    let general = library.get(&general_id).or(library.get(FLAT)).ok_or(Failure::Unknown)?;
    let layout = build_layout(library, sound, devices, general, None, Some(draft))?;
    engine.apply_draft(&layout).map_err(Failure::Io)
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
            let devices = Devices { playing, all: &self.all, ..Default::default() };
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
    fn detached_device_keeps_its_target_without_an_active_preset() {
        let rig = Rig::new();
        rig.engine().detach().expect("від'єднання");
        assert_eq!(
            active(&rig.sound, rig.engine().current(), Some(HEADPHONES)),
            (Target::Device(HEADPHONES.into()), None)
        );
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
        let devices = Devices { playing: Some(HEADPHONES), all: &rig.all, ..Default::default() };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices, &Target::Device(HEADPHONES.into()))
            .expect("запис");
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("custom_draft"));
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
        assert_eq!(rig.engine().current().as_deref(), Some("warm"));
    }

    impl Rig {
        fn restore(&self) -> bool {
            let devices = Devices { all: &self.all, ..Default::default() };
            restore(&self.engine(), &self.library, &self.sound, devices).expect("відновлення")
        }

        fn preview(&self, draft: &Preset, target: Target) {
            let devices = Devices { all: &self.all, ..Default::default() };
            preview(&self.engine(), &self.library, &self.sound, draft, devices, &target).expect("запис");
        }
    }

    #[test]
    fn a_draft_left_in_the_config_is_replaced_by_the_library() {
        let mut rig = Rig::new();
        let clean = rig.config();
        assert!(!rig.restore(), "усе на місці — конфіг не чіпаємо");
        // Нового пресета в бібліотеці немає — грає останній увімкнений.
        rig.preview(&draft(), Target::General);
        assert!(rig.restore());
        assert_eq!((rig.engine().current().as_deref(), rig.config()), (Some("warm"), clean.clone()));
        // Чернетка наявного пресета має той самий ідентифікатор, але інші фільтри.
        let mut warm = rig.library.get("warm").expect("є").clone();
        warm.filters[0].gain -= 3.0;
        rig.preview(&warm, Target::General);
        assert!(rig.restore());
        // Чернетка на закріпленому пристрої.
        rig.preview(&draft(), Target::Device(SPEAKERS.into()));
        assert!(rig.restore());
        assert_eq!(rig.config(), clean);
        // Те саме без закріплень: фільтри лежать лише у файлі пресета.
        rig.sound.devices.clear();
        rig.act(Move::Apply("warm".into()), None).expect("запис");
        rig.preview(&warm, Target::General);
        assert!(rig.restore());
        assert!(!rig.restore());
    }

    #[test]
    fn a_draft_over_the_bypass_goes_back_to_the_bypass() {
        let mut rig = Rig::new();
        rig.sound.devices.clear();
        rig.act(Move::Bypass, None).expect("обхід");
        let clean = rig.config();
        // Кожна наступна проба лежить уже поверх чернетки, а повертати треба те, що було до першої.
        for _ in 0..2 {
            rig.preview(&draft(), Target::General);
        }
        // Файл пресета й далі називає в першому рядку те, що грає; `settled` — те, що було.
        let preset = fs::read_to_string(rig.dir.join("opti-preset.txt")).expect("пресет");
        assert_eq!(preset.lines().next(), Some("# Opti: custom_draft"));
        assert_eq!(rig.engine().settled().expect("читання").as_deref(), Some(FLAT));
        assert!(rig.restore());
        assert_eq!((rig.engine().current().as_deref(), rig.config()), (Some(FLAT), clean));
    }

    #[test]
    fn a_draft_over_the_users_config_goes_back_to_that_config() {
        let rig = Rig::new();
        let mine = "Include: peace.txt\r\n";
        for target in [Target::General, Target::Device(HEADPHONES.into())] {
            fs::write(rig.dir.join("config.txt"), mine).expect("запис");
            for _ in 0..2 {
                rig.preview(&draft(), target.clone());
            }
            assert_eq!(rig.engine().settled().expect("читання"), None);
            assert!(rig.restore());
            assert_eq!(rig.config(), mine, "{target:?}");
            assert!(!rig.restore());
        }
    }

    #[test]
    fn a_draft_is_noticed_when_only_the_preset_file_was_written() {
        let mut rig = Rig::new();
        rig.sound.devices.clear();
        rig.act(Move::Apply("warm".into()), None).expect("запис");
        let preset = rig.dir.join("opti-preset.txt");
        let (config, clean) = (rig.config(), fs::read_to_string(&preset).expect("пресет"));
        let mut warm = rig.library.get("warm").expect("є").clone();
        warm.filters[0].gain -= 3.0;
        rig.preview(&warm, Target::General);
        // Живлення зникло між двома записами: config.txt ще старий, без позначки.
        fs::write(rig.dir.join("config.txt"), &config).expect("запис");
        assert!(rig.restore());
        assert_eq!((rig.config(), fs::read_to_string(&preset).expect("пресет")), (config, clean));
    }

    #[test]
    fn a_choice_whose_config_was_not_written_yet_wins_over_the_draft() {
        let mut rig = Rig::new();
        rig.preview(&draft(), Target::General);
        let marked = rig.config();
        rig.act(Move::ApplyGeneral("rock".into()), None).expect("запис");
        fs::write(rig.dir.join("config.txt"), marked).expect("запис");
        assert!(rig.restore());
        assert_eq!(rig.engine().current().as_deref(), Some("rock"));
    }

    #[test]
    fn a_draft_marked_by_an_older_opti_is_still_replaced() {
        let mut rig = Rig::new();
        rig.sound.devices.clear();
        rig.act(Move::Apply("bass".into()), None).expect("запис");
        let clean = rig.config();
        // Позначка лише в config.txt, без згадки про те, що було до чернетки.
        fs::write(rig.dir.join("config.txt"), clean.replacen("Include: ", "# Opti draft\nInclude: ", 1))
            .expect("запис");
        assert!(rig.restore());
        assert_eq!((rig.engine().current().as_deref(), rig.config()), (Some("bass"), clean));
    }

    #[test]
    fn switching_a_pinned_device_puts_the_general_preset_back_instead_of_the_draft() {
        let mut rig = Rig::new();
        rig.preview(&draft(), Target::General);
        rig.act(Move::Apply("rock".into()), Some(HEADPHONES)).expect("запис");
        assert_eq!(rig.engine().current().as_deref(), Some("warm"));
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("rock"));
        assert!(!rig.restore());
    }

    #[test]
    fn restoring_leaves_foreign_configs_and_added_lines_alone() {
        let rig = Rig::new();
        let path = rig.dir.join("config.txt");
        let added = rig.config().replace('\n', "\r\n") + "# mine\r\nInclude: mine.txt\r\n";
        fs::write(&path, &added).expect("запис");
        assert!(!rig.restore());
        assert_eq!(rig.config(), added);
        fs::write(&path, "Include: peace.txt\n").expect("запис");
        assert!(!rig.restore());
        assert_eq!(rig.config(), "Include: peace.txt\n");
    }

    #[test]
    fn a_line_inserted_inside_the_opti_block_survives_a_restore() {
        let mut rig = Rig::new();
        for pinned in [true, false] {
            if !pinned {
                rig.sound.devices.clear();
                rig.act(Move::Apply("warm".into()), None).expect("запис");
            }
            // Після проби й звичайного ввімкнення чернетки в конфігу вже немає.
            rig.preview(&draft(), Target::General);
            rig.act(Move::ApplyGeneral("warm".into()), None).expect("запис");
            let place = if pinned { "Device: " } else { "Include: " };
            let edited = rig.config().replacen(place, &format!("Copy: L=R\n{place}"), 1);
            assert_ne!(edited, rig.config());
            fs::write(rig.dir.join("config.txt"), &edited).expect("запис");
            assert!(!rig.restore(), "{edited}");
            assert_eq!(rig.config(), edited);
        }
    }

    #[test]
    fn previewing_on_an_unpinned_device_changes_the_general_preset() {
        let rig = Rig::new();
        let devices = Devices { playing: Some(MONITOR), all: &rig.all, ..Default::default() };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices, &Target::General).expect("запис");
        assert_eq!(rig.engine().current().as_deref(), Some("custom_draft"));
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
    }

    #[test]
    fn previewing_changes_no_settings() {
        let rig = Rig::new();
        let before = rig.sound.clone();
        let devices = Devices { playing: Some(HEADPHONES), all: &rig.all, ..Default::default() };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices, &Target::Device(HEADPHONES.into()))
            .expect("запис");
        assert_eq!(rig.sound, before);
    }

    #[test]
    fn cancelling_a_preview_restores_the_device_preset() {
        let mut rig = Rig::new();
        let (target, restore) = active(&rig.sound, rig.engine().current(), Some(HEADPHONES));
        let devices = Devices { playing: Some(SPEAKERS), all: &rig.all, ..Default::default() };
        preview(&rig.engine(), &rig.library, &rig.sound, &draft(), devices, &target).expect("запис");
        assert_eq!(rig.written(HEADPHONES), Some(draft().id));
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
        rig.act(Move::ApplyTo(target, restore.expect("пресет")), Some(SPEAKERS)).expect("повернення");
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
    }

    // --- мікрофон ---

    const PLUGIN: &str = "VSTPlugin: Library \"Opti/rnnoise_stereo.dll\"";

    impl Rig {
        fn mic_devices<'a>(&'a self, plugin: Option<&'a str>) -> Devices<'a> {
            Devices { playing: None, all: &self.all, mic_apo: true, mic_flat: false, plugin }
        }

        fn mic_act(&mut self, action: MicMove) -> Result<String, Failure> {
            let all = self.all.clone();
            let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin: None };
            perform_mic(&Engine::new(&self.dir), &self.library, &mut self.sound, &action, devices)
        }
    }

    #[test]
    fn output_switch_writes_flat_mic_section_when_mic_has_apo() {
        let mut rig = Rig::new();
        rig.sound.unpin(HEADPHONES);
        rig.sound.unpin(SPEAKERS);
        let all = rig.all.clone();
        let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin: None };
        perform(&rig.engine(), &rig.library, &mut rig.sound, &Move::Apply("bass".into()), devices).expect("запис");
        assert_eq!(rig.engine().mic_current().as_deref(), Some(FLAT));
        let config = rig.config();
        let (bass, capture) = (config.find("# Opti general: bass"), config.find("Stage: capture"));
        assert!(bass.is_some() && capture.is_some() && bass < capture, "{config}");
    }

    #[test]
    fn output_switch_keeps_mic_preset_and_plugin() {
        let mut rig = Rig::new();
        rig.sound.mic.preset = "mic_clean".into();
        let all = rig.all.clone();
        let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin: Some(PLUGIN) };
        perform(&rig.engine(), &rig.library, &mut rig.sound, &Move::Step(1), devices).expect("запис");
        assert_eq!(rig.engine().mic_current().as_deref(), Some("mic_clean"));
        assert!(rig.config().contains(PLUGIN), "{}", rig.config());
    }

    #[test]
    fn flat_mic_section_ignores_the_mic_preset_and_plugin() {
        // Мікрофон сховано: секція лишається, щоб вивід стояв на post-mix і не діяв на мікрофон,
        // але сама вона рівна й без плагіна.
        let mut rig = Rig::new();
        rig.sound.unpin(HEADPHONES);
        rig.sound.unpin(SPEAKERS);
        rig.sound.mic.preset = "mic_clean".into();
        let all = rig.all.clone();
        let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: true, plugin: Some(PLUGIN) };
        perform(&rig.engine(), &rig.library, &mut rig.sound, &Move::Apply("bass".into()), devices).expect("запис");
        assert_eq!(rig.engine().mic_current().as_deref(), Some(FLAT));
        let config = rig.config();
        assert!(config.contains("Stage: post-mix\n") && !config.contains(PLUGIN), "{config}");
        assert_eq!(rig.sound.mic.preset, "mic_clean");
    }

    #[test]
    fn mic_switch_keeps_pinned_outputs() {
        let mut rig = Rig::new();
        let id = rig.mic_act(MicMove::Apply("mic_radio".into())).expect("запис");
        assert_eq!(id, "mic_radio");
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
        assert_eq!(rig.written(SPEAKERS).as_deref(), Some("bass"));
        assert_eq!(rig.engine().current().as_deref(), Some("warm"));
        assert_eq!(rig.engine().mic_current().as_deref(), Some("mic_radio"));
        assert_eq!(rig.sound.mic.last_preset.as_deref(), Some("mic_radio"));
    }

    #[test]
    fn mic_bypass_toggles_flat_and_back() {
        let mut rig = Rig::new();
        assert!(matches!(rig.mic_act(MicMove::Bypass), Err(Failure::NoFavorites)));
        rig.mic_act(MicMove::Apply("mic_radio".into())).expect("запис");
        assert_eq!(rig.mic_act(MicMove::Bypass).expect("обхід"), FLAT);
        assert_eq!(rig.engine().mic_current().as_deref(), Some(FLAT));
        assert_eq!(rig.mic_act(MicMove::Bypass).expect("повернення"), "mic_radio");
        assert_eq!(rig.engine().mic_current().as_deref(), Some("mic_radio"));
    }

    #[test]
    fn mic_denoise_changes_only_the_level_and_rewrites_the_plugin() {
        let mut rig = Rig::new();
        rig.mic_act(MicMove::Apply("mic_clean".into())).expect("запис");
        let all = rig.all.clone();
        let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin: Some(PLUGIN) };
        let id = perform_mic(&rig.engine(), &rig.library, &mut rig.sound, &MicMove::Denoise(Level::Medium), devices)
            .expect("запис");
        assert_eq!((id.as_str(), rig.sound.mic.denoise), ("mic_clean", Level::Medium));
        assert!(rig.config().contains(PLUGIN));
    }

    #[test]
    fn mic_switch_without_mic_apo_fails_cleanly() {
        let mut rig = Rig::new();
        let (config, sound) = (rig.config(), rig.sound.clone());
        let all = rig.all.clone();
        let devices = Devices { playing: None, all: &all, mic_apo: false, mic_flat: false, plugin: None };
        let action = MicMove::Apply("mic_radio".into());
        let result = perform_mic(&rig.engine(), &rig.library, &mut rig.sound, &action, devices);
        assert!(matches!(result, Err(Failure::Unknown)));
        assert_eq!((rig.config(), rig.sound.clone()), (config, sound));
    }

    #[test]
    fn mic_actions_leave_a_config_opti_does_not_manage_alone() {
        // Конфіг користувача (наприклад, Peace): дія мікрофона переписала б і вивід — на «flat».
        let dir = std::env::temp_dir().join(format!("opti-control-unmanaged-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тимчасова тека");
        let mine = "Include: peace.txt\r\n";
        fs::write(dir.join("config.txt"), mine).expect("config.txt");
        let (engine, library, all) = (Engine::new(&dir), Library::builtin(), Vec::new());
        assert_eq!(engine.current(), None);
        let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin: None };
        let mut sound = SoundSettings::default();
        sound.mic.last_preset = Some("mic_clean".into());
        let before = sound.clone();
        for action in [MicMove::Apply("mic_radio".into()), MicMove::Bypass, MicMove::Denoise(Level::Medium)] {
            let result = perform_mic(&engine, &library, &mut sound, &action, devices);
            assert!(matches!(result, Err(Failure::Unknown)), "{action:?}: {result:?}");
        }
        assert!(preview_mic(&engine, &library, &sound, &draft(), devices).is_err());
        let after = fs::read_to_string(dir.join("config.txt")).expect("config.txt");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!((after.as_str(), &sound), (mine, &before), "нічого не змінено");
    }

    #[test]
    fn unknown_mic_preset_changes_nothing() {
        let mut rig = Rig::new();
        let (config, sound) = (rig.config(), rig.sound.clone());
        assert!(matches!(rig.mic_act(MicMove::Apply("nope".into())), Err(Failure::Unknown)));
        assert_eq!((rig.config(), rig.sound.clone()), (config, sound));
    }

    #[test]
    fn mic_preview_does_not_touch_memory() {
        let rig = Rig::new();
        let before = rig.sound.clone();
        let mut draft = draft();
        draft.id = "custom_mic".into();
        preview_mic(&rig.engine(), &rig.library, &rig.sound, &draft, rig.mic_devices(None)).expect("запис");
        assert_eq!(rig.engine().mic_current().as_deref(), Some("custom_mic"));
        assert_eq!(rig.sound, before);
        assert_eq!(rig.written(HEADPHONES).as_deref(), Some("voice"));
    }

    #[test]
    fn a_mic_draft_left_in_the_config_is_replaced_by_the_library() {
        let mut rig = Rig::new();
        rig.mic_act(MicMove::Apply("mic_clean".into())).expect("запис");
        let clean = rig.config();
        preview_mic(&rig.engine(), &rig.library, &rig.sound, &draft(), rig.mic_devices(None)).expect("запис");
        let run = || restore(&rig.engine(), &rig.library, &rig.sound, rig.mic_devices(None)).expect("відновлення");
        assert!(run());
        assert_eq!(rig.config(), clean);
        assert!(!run());
    }

    #[test]
    fn no_mic_apo_keeps_config_byte_identical() {
        let mut rig = Rig::new();
        rig.sound.unpin(HEADPHONES);
        rig.sound.unpin(SPEAKERS);
        rig.act(Move::Apply("bass".into()), None).expect("запис");
        assert_eq!(rig.config(), super::super::engine::CONFIG_TEXT);
        assert_eq!(rig.engine().mic_current(), None);
    }

    #[test]
    fn mic_plugin_line_is_absent_without_plugin_and_follows_the_capture_stage() {
        let mut rig = Rig::new();
        rig.sound.mic.preset = "mic_clean".into();
        let all = rig.all.clone();
        let apply = |plugin| {
            let devices = Devices { playing: None, all: &all, mic_apo: true, mic_flat: false, plugin };
            let mut sound = rig.sound.clone();
            perform(&Engine::new(&rig.dir), &rig.library, &mut sound, &Move::Step(1), devices).expect("запис");
            fs::read_to_string(rig.dir.join("config.txt")).expect("config")
        };
        assert!(!apply(None).contains("VSTPlugin:"));
        let config = apply(Some(PLUGIN));
        let (capture, plugin) = (config.find("Stage: capture"), config.find("VSTPlugin:"));
        assert!(capture.is_some() && plugin.is_some() && capture < plugin, "{config}");
    }
}
