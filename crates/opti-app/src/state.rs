//! Стан програми та дії над звуком. Усе тут можна викликати з будь-якого потоку:
//! з вікна, з потоку трея й гарячих клавіш, з командного рядка.

use crate::previews::{Previews, Turn};
use opti_core::audio::control::{self, Devices, MicMove, Move};
use opti_core::audio::denoise::{self, Level};
use opti_core::audio::engine::{self, Before, Snapshot};
use opti_core::audio::fx::Flow;
use opti_core::audio::library::{delete_custom, own_file, save_custom, Category};
use opti_core::audio::{switch, Engine, Library, Preset, FLAT};
use opti_core::fsutil::{load_json_patiently, Load};
use opti_core::settings::{Settings, SoundSettings};
use opti_core::tray::{self, Command};
use opti_core::{hotkey, i18n};
use opti_win::apo;
use opti_win::bg::{self, MenuItem};
use opti_win::devices::{self, FlowDevice};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard};

pub const HOTKEY_NEXT: i32 = 1;
pub const HOTKEY_PREV: i32 = 2;
pub const HOTKEY_BYPASS: i32 = 3;
pub const HOTKEY_COMPARE: i32 = 4;
/// Скільки дій мають гарячу клавішу: наступний, попередній, обхід, порівняння.
pub const HOTKEYS: usize = 4;
/// Комбінації сцен: ідентифікатор = `HOTKEY_SCENE_BASE` + номер сцени в налаштуваннях.
pub const HOTKEY_SCENE_BASE: i32 = 100;
/// Скільки сцен можуть мати комбінацію.
pub const MAX_SCENE_HOTKEYS: usize = 16;
/// "Always on top".
pub const HOTKEY_PIN: i32 = 5;

/// Номер сцени, якій належить комбінація `id`; `None` — це не комбінація сцени.
pub fn scene_of_hotkey(id: i32) -> Option<usize> {
    let index = usize::try_from(id.checked_sub(HOTKEY_SCENE_BASE)?).ok()?;
    (index < MAX_SCENE_HOTKEYS).then_some(index)
}

/// What a combination is being entered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner<'a> {
    /// Sound action: 0 next, 1 previous, 2 bypass, 3 compare.
    Sound(usize),
    Scene(&'a str),
    Pin,
}

/// Whether `combo` is taken for `owner`: another sound action, another scene or "always on top"
/// already has it. Each is registered on its own, so one of two equal combinations would never fire.
fn combo_taken(settings: &Settings, owner: Owner, combo: &str) -> bool {
    let sound = &settings.sound;
    let sound_combos = [&sound.hotkey_next, &sound.hotkey_prev, &sound.hotkey_bypass, &sound.hotkey_compare];
    sound_combos.iter().enumerate().any(|(slot, other)| owner != Owner::Sound(slot) && hotkey::same(other, combo))
        || settings
            .scenes
            .iter()
            .any(|s| owner != Owner::Scene(&s.id) && s.hotkey.as_deref().is_some_and(|h| hotkey::same(h, combo)))
        || (owner != Owner::Pin && hotkey::same(&settings.pin.hotkey, combo))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Увімкнути пресет там, де зараз грає звук: на закріпленому пристрої або загальний.
    Apply(String),
    ApplyTo(control::Target, String),
    /// Увімкнути загальний пресет (сцени, ігровий режим, правила програм): закріплені
    /// пристрої й далі грають своє.
    ApplyGeneral(String),
    /// Гортання обраних: +1 — наступний, −1 — попередній.
    Step(i32),
    /// Перемикання між пресетом і «без обробки».
    Bypass,
    /// A/B: повернутися до пресета, що грав перед останнім.
    Compare,
    /// Повернути конфіг, який був до Opti.
    Detach,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NoEngine,
    Denied,
    NoFavorites,
    /// Порівнювати ні з чим: ще не грали два різні пресети.
    NoCompare,
    Unknown,
    Io(String),
    /// Не вдалося записати settings.json; звук лишився, як був.
    Settings,
}

impl Failure {
    fn from_control(failure: control::Failure) -> Self {
        match failure {
            control::Failure::NoFavorites => Failure::NoFavorites,
            control::Failure::NoCompare => Failure::NoCompare,
            control::Failure::Unknown => Failure::Unknown,
            control::Failure::Io(error) => Failure::from_io(error),
        }
    }

    fn from_io(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::PermissionDenied {
            Failure::Denied
        } else {
            Failure::Io(error.to_string())
        }
    }

    /// Ключ повного пояснення для вікна.
    pub fn message_key(&self) -> &'static str {
        match self {
            Failure::NoEngine => "sound.err.missing",
            Failure::Denied => "sound.err.denied",
            Failure::NoFavorites => "sound.err.nofav",
            Failure::NoCompare => "sound.err.nocompare",
            Failure::Unknown => "sound.err.unknown",
            Failure::Io(_) => "sound.err.io",
            Failure::Settings => "settings.unsaved",
        }
    }

    /// Ключ короткого тексту для підказки на екрані.
    fn osd_key(&self) -> &'static str {
        match self {
            Failure::NoEngine => "osd.missing",
            Failure::Denied => "osd.denied",
            Failure::NoFavorites => "osd.nofav",
            Failure::NoCompare => "osd.nocompare",
            Failure::Unknown | Failure::Io(_) | Failure::Settings => "osd.error",
        }
    }
}

/// Результат дії: ідентифікатор активного пресета (`None` — Opti від'єднано).
pub type Outcome = Result<Option<String>, Failure>;

/// Куди діє перемикання зараз і що там грає.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundView {
    pub target: control::Target,
    /// Назва закріпленого пристрою, що грає; `None` — діє загальний пресет.
    pub device: Option<String>,
    /// Пресет на цілі; `None` — Opti не керує конфігом.
    pub preset: Option<String>,
}

/// Рядок «на який пристрій діє перемикання» для сторінки «Звук».
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceRow {
    /// Пристрій, про який рядок: «Зняти» діє саме на нього, навіть якщо грає вже інший.
    pub id: String,
    pub text: String,
    /// Пристрій, що грає, закріплений: кнопка знімає закріплення.
    pub pinned: bool,
    /// Пристрій, що грає, можна закріпити: на ньому є Equalizer APO.
    pub can_pin: bool,
    /// Є хоч одне закріплення: сторінка показує нотатку про нові пристрої.
    pub any_pinned: bool,
}

fn with_name(key: &str, name: &str) -> String {
    i18n::t(key).replace("{name}", name)
}

/// Складає рядок пристрою з того, що грає (`None` — невідомо), і закріплень.
pub fn device_row(playing: Option<&devices::Device>, sound: &SoundSettings) -> DeviceRow {
    let any_pinned = !sound.devices.is_empty();
    let id = playing.map(|d| d.id.clone()).unwrap_or_default();
    let row = |text: String, pinned, can_pin| DeviceRow { id, text, pinned, can_pin, any_pinned };
    match playing {
        None => row(i18n::t(if any_pinned { "dev.unknown" } else { "dev.all" }), false, false),
        Some(device) => {
            let pinned = sound.device(&device.id).is_some();
            // Windows обходить Equalizer APO на цьому пристрої — це важливіше за те, що закріплено.
            let key = if device.apo && device.effects_off {
                "dev.effects_off"
            } else if pinned {
                "dev.pinned"
            } else if !device.apo {
                "dev.noapo"
            } else {
                "dev.all_playing"
            };
            row(with_name(key, &device.name), pinned, !pinned && device.apo)
        }
    }
}

/// Перемикач усієї функції мікрофона. Вимкнено: Opti не показує мікрофон, а секцію мікрофона
/// в `config.txt` пише лише рівною й без плагіна (див. `Devices::mic_flat`); код лишається, щоб
/// функцію можна було повернути.
pub const MIC: bool = false;

/// Мікрофон сховано, а в конфігу Opti секція мікрофона не рівна: її треба переписати.
fn hidden_mic_not_flat(managed: bool, section: Option<&str>) -> bool {
    managed && !MIC && section.is_some_and(|id| id != FLAT)
}

/// Вкладки сторінки «Звук» (`Sound.tab`).
pub const TAB_OUTPUT: &str = "output";
pub const TAB_INPUT: &str = "input";

/// Чи показувати пресет на вкладці: на «Ввід» — `flat`, мікрофонні й свої (свій можна ввімкнути
/// де завгодно), на «Вивід» — усе, крім мікрофонних.
pub fn listed(tab: &str, preset: &Preset) -> bool {
    if tab == TAB_INPUT {
        preset.id == FLAT || matches!(preset.category, Category::Mic | Category::Custom)
    } else {
        preset.category != Category::Mic
    }
}

/// Що грає на мікрофоні.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MicView {
    /// Хоч один підключений мікрофон має Equalizer APO.
    pub apo: bool,
    /// Пресет секції мікрофона в конфігу; `None` — секції немає (Opti не керує конфігом
    /// або ще не писала його відтоді, як на мікрофоні з'явився Equalizer APO).
    pub preset: Option<String>,
    /// Підключені мікрофони з Equalizer APO.
    pub devices: Vec<FlowDevice>,
}

/// Рядок плагіна шумоприглушення для конфігу — лише коли DLL на місці.
pub fn plugin_for(level: Level, installed: bool) -> Option<String> {
    installed.then(|| denoise::config_line(level)).flatten()
}

/// Назви мікрофонів з Equalizer APO для картки «Мікрофон».
pub fn mic_names(mics: &[FlowDevice]) -> String {
    mics.iter().filter(|d| d.apo).map(|d| d.name.as_str()).collect::<Vec<_>>().join(" · ")
}

/// Хоч на одному мікрофоні з Equalizer APO в Windows вимкнули ефекти: пресет там не діє.
pub fn effects_warning(mics: &[FlowDevice]) -> bool {
    mics.iter().any(|d| d.apo && d.effects_off)
}

/// Частота, на якій працює RNNoise.
const DENOISE_RATE: u32 = 48_000;

/// Хоч один мікрофон з Equalizer APO працює не на 48 кГц: шумоприглушення там не діє.
pub fn rate_warning(mics: &[FlowDevice]) -> bool {
    mics.iter().any(|d| d.apo && d.sample_rate.is_some_and(|rate| rate != DENOISE_RATE))
}

/// Чи розходиться конфіг із пристроями: секція мікрофона є, а мікрофона з Equalizer APO немає
/// (чи навпаки). Чужий конфіг (`managed = false`) не чіпаємо.
fn mic_out_of_sync(managed: bool, mic_apo: bool, mic_section: bool) -> bool {
    managed && mic_apo != mic_section
}

/// Вмикає чернетку там, де її редагують: `Flow::Capture` — на мікрофоні, `Flow::Render` — на
/// виводі (на цілі перемикання). Налаштування не міняються.
pub(crate) fn audition(
    engine: &Engine,
    library: &Library,
    sound: &SoundSettings,
    draft: &Preset,
    devices: Devices,
    flow: Flow,
    target: &control::Target,
) -> Result<(), control::Failure> {
    match flow {
        Flow::Capture => control::preview_mic(engine, library, sound, draft, devices),
        Flow::Render => control::preview(engine, library, sound, draft, devices, target),
    }
}

/// Чернетка, яку треба ввімкнути, щоб її було чути (див. [`App::preview`]).
pub struct Preview {
    pub preset: Preset,
    pub flow: Flow,
    pub target: control::Target,
    /// Стає `true`, коли чернетка потрапила чи могла потрапити в конфіг.
    pub heard: Arc<AtomicBool>,
}

/// Чи міг конфіг змінитися після проби з таким підсумком. «Немає доступу» нічого не змінює,
/// а після іншої помилки запису міг не вдатися й відкат файла пресета.
fn may_be_heard(result: &Result<(), control::Failure>) -> bool {
    match result {
        Ok(()) => true,
        Err(control::Failure::Io(error)) => error.kind() != io::ErrorKind::PermissionDenied,
        Err(_) => false,
    }
}

/// Що відомо про пристрої в момент дії (див. [`App::device_snapshot`]).
struct Known {
    playing: Option<String>,
    all: Vec<String>,
    mic_apo: bool,
    /// Рядок плагіна шумоприглушення (див. [`plugin_for`]).
    plugin: Option<String>,
}

impl Known {
    fn devices(&self) -> Devices<'_> {
        Devices {
            playing: self.playing.as_deref(),
            all: &self.all,
            mic_apo: self.mic_apo,
            mic_flat: !MIC,
            plugin: self.plugin.as_deref(),
        }
    }
}

/// Повертає файли Equalizer APO після дії, яку не вдалося довести до кінця.
fn put_back(engine: &Engine, before: &Snapshot) {
    if let Err(error) = engine.put_back(before) {
        log(&format!("sound: the config could not be put back: {error}"));
    }
}

/// Номер пункту-заголовка в меню трею: не команда, тому `Command::from_id` його не знає.
const TRAY_DEVICE_HEADER: u32 = 7;

pub struct App {
    library: RwLock<Library>,
    presets_dir: PathBuf,
    settings: Mutex<Settings>,
    /// Хто змінює налаштування: зміни йдуть по одній і в тому ж порядку лягають на диск.
    changing: Mutex<()>,
    settings_path: PathBuf,
    settings_writable: AtomicBool,
    settings_unsaved: AtomicBool,
    bg: OnceLock<bg::Handle>,
    /// `None` — реєстрацію ще не пробували (фонову службу не запущено).
    hotkeys_ok: Mutex<Option<[bool; HOTKEYS]>>,
    /// Сцени з комбінацією й чи вдалося її зареєструвати: (ідентифікатор сцени, успіх).
    scene_hotkeys_ok: Mutex<Vec<(String, bool)>>,
    /// Whether "always on top" got registered; `None` — not tried yet or turned off.
    pin_hotkey_ok: Mutex<Option<bool>>,
    /// Чи був рушій (Equalizer APO) при останній перевірці: щоб помітити, що він з'явився чи зник.
    engine_seen: AtomicBool,
    /// Проби редактора; кожна інша зміна конфігу спершу бере в них чергу.
    previews: Previews<Preview>,
    /// Скільки власних пресетів не завантажено через забагато фільтрів, доки про це не сказано.
    oversized_presets: AtomicUsize,
}

static APP: OnceLock<App> = OnceLock::new();

/// Тека даних Opti 3. `OPTI_DATA_DIR` підміняє її в тестах і для знімків екрана.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OPTI_DATA_DIR") {
        return PathBuf::from(dir);
    }
    // Tests never touch the user's real data folder (log lines, backups, settings).
    #[cfg(test)]
    {
        use_test_data_dir()
    }
    #[cfg(not(test))]
    {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        base.join("Opti").join("v3")
    }
}

/// Тимчасова тека даних для тестів (`OPTI_DATA_DIR`), одна на процес: тести йдуть паралельно,
/// і різні теки перемикали б її одне одному посеред тесту.
#[cfg(test)]
pub fn use_test_data_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    // A static is never dropped, so the C runtime removes the folder when the test run ends,
    // passed or failed.
    extern "C" fn remove() {
        if let Some(dir) = DIR.get() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    extern "C" {
        fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
    }
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("opti-app-test-{}", std::process::id()));
        std::env::set_var("OPTI_DATA_DIR", &dir);
        // Без цього тест знайшов би справжній Equalizer APO й писав би в конфіг користувача.
        let apo = dir.join("apo").join("config");
        std::fs::create_dir_all(&apo).expect("підставна тека Equalizer APO");
        std::env::set_var(apo::OVERRIDE_ENV, apo);
        // SAFETY: `remove` is a plain function with the C calling convention that never unwinds.
        unsafe { atexit(remove) };
        dir
    })
    .clone()
}

/// Підставний Equalizer APO без конфігу. Він один на процес, тож тести, що пишуть у нього, ідуть по
/// одному — доки живе перше значення.
#[cfg(test)]
pub fn test_apo() -> (MutexGuard<'static, ()>, Engine) {
    static SERIAL: Mutex<()> = Mutex::new(());
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let engine = app().engine().expect("підставна тека");
    for file in std::fs::read_dir(engine.dir()).expect("тека").flatten() {
        std::fs::remove_file(file.path()).expect("прибирання");
    }
    (guard, engine)
}

/// Дописує рядок у журнал `opti.log` у теці даних. Журнал не має ламати програму,
/// тому помилки запису мовчки пропускаються.
pub fn log(message: &str) {
    use std::io::Write;
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("opti.log")) {
        let seconds =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
        let _ = writeln!(file, "{seconds}  {message}");
    }
}

pub fn init() -> &'static App {
    APP.get_or_init(|| {
        let app = App::load(data_dir());
        i18n::set_language(&app.settings().language);
        app
    })
}

pub fn app() -> &'static App {
    init()
}

impl App {
    fn load(dir: PathBuf) -> Self {
        let settings_path = dir.join("settings.json");
        let (settings, writable) = match load_json_patiently(&settings_path) {
            Load::Ok(settings) => (settings, true),
            Load::Missing => (Settings::default(), true),
            Load::Broken => {
                log("settings: settings.json could not be read at startup, defaults are used");
                // Типові значення можна записати, лише якщо зіпсований файл відкладено поруч.
                (Settings::default(), matches!(settings_path.try_exists(), Ok(false)))
            }
        };
        let mut oversized = 0;
        let library = Library::with_custom_report(&dir.join("presets"), |path| {
            oversized += 1;
            log(&format!("preset skipped: too many filters: {}", path.display()));
        });
        App {
            library: RwLock::new(library),
            oversized_presets: AtomicUsize::new(oversized),
            presets_dir: dir.join("presets"),
            settings: Mutex::new(settings),
            changing: Mutex::new(()),
            settings_path,
            settings_writable: AtomicBool::new(writable),
            settings_unsaved: AtomicBool::new(false),
            bg: OnceLock::new(),
            hotkeys_ok: Mutex::new(None),
            scene_hotkeys_ok: Mutex::new(Vec::new()),
            pin_hotkey_ok: Mutex::new(None),
            engine_seen: AtomicBool::new(apo::locate().is_some()),
            previews: Previews::new(),
        }
    }

    /// Замок береться лише на мить: вікно читає налаштування щокроку, тож під ним не можна ні
    /// працювати з диском, ні питати Windows про пристрої. Змінюють налаштування через [`App::edit`].
    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Змінює налаштування й одразу зберігає їх на диск.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) {
        let (_one, mut settings) = self.edit_fresh();
        change(&mut settings);
        self.save_settings(settings);
    }

    /// Копія налаштувань, яку можна змінювати: доки живе замок, інших змін немає. Готову копію
    /// записує `save_settings` чи `save_pins`. Порядок замків: `changing`, потім `settings`.
    fn edit(&self) -> (MutexGuard<'_, ()>, Settings) {
        let one = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        let copy = self.settings().clone();
        (one, copy)
    }

    /// Те саме. Якщо на старті файл не прочитався, спершу пробує ще раз.
    fn edit_fresh(&self) -> (MutexGuard<'_, ()>, Settings) {
        let (one, mut settings) = self.edit();
        if !self.settings_writable.load(Ordering::SeqCst) {
            if let Some(saved) = Settings::load_checked(&self.settings_path) {
                settings = saved;
                *self.settings() = settings.clone();
                self.settings_writable.store(true, Ordering::SeqCst);
            }
        }
        (one, settings)
    }

    pub fn settings_unsaved(&self) -> bool {
        self.settings_unsaved.load(Ordering::SeqCst)
    }

    fn save_settings(&self, settings: Settings) {
        *self.settings() = settings.clone();
        let saved = self.write_settings(&settings);
        self.note_unsaved(!saved);
    }

    fn write_settings(&self, settings: &Settings) -> bool {
        let result = if self.settings_writable.load(Ordering::SeqCst) {
            settings.save(&self.settings_path)
        } else {
            Err(io::Error::other("settings.json could not be read"))
        };
        if let Err(error) = &result {
            log(&format!("settings: save failed: {error}"));
        }
        result.is_ok()
    }

    /// Чи є в пам'яті зміни, яких немає на диску: про це каже вікно.
    fn note_unsaved(&self, unsaved: bool) {
        if self.settings_unsaved.swap(unsaved, Ordering::SeqCst) != unsaved {
            crate::ui::request_fill();
        }
    }

    /// Закріплення на диску мусить збігатися з конфігом: зберігає `next`, а як не вдалося — повертає
    /// файли Equalizer APO (`undo`) й лишає налаштування, як були.
    fn save_pins(&self, next: Settings, undo: Option<(&Engine, Snapshot)>) -> Result<(), Failure> {
        if self.write_settings(&next) {
            *self.settings() = next;
            self.note_unsaved(false);
            return Ok(());
        }
        if let Some((engine, before)) = undo {
            put_back(engine, &before);
        }
        Err(Failure::Settings)
    }

    /// Перечитує налаштування з диска (їх могла змінити інша копія програми).
    /// Не прочитався (зайнятий чи зіпсований) — лишаємо те, що в пам'яті, а не типові.
    pub fn reload_settings(&self) {
        let _one = self.edit();
        match Settings::load_checked(&self.settings_path) {
            Some(settings) => {
                *self.settings() = settings;
                self.settings_writable.store(true, Ordering::SeqCst);
            }
            None => log("settings: reload skipped, the file could not be read"),
        }
    }

    pub fn library(&self) -> RwLockReadGuard<'_, Library> {
        self.library.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Копія пресета: щоб не тримати бібліотеку заблокованою, поки з ним працюють.
    pub fn preset(&self, id: &str) -> Option<Preset> {
        self.library().get(id).cloned()
    }

    /// Чи є такий пресет. Немає в бібліотеці — ще не видалений: його файл міг бути зайнятий, коли
    /// бібліотеку читали на старті. Тоді читаємо його тепер; `Err` — він зайнятий і досі.
    pub fn preset_exists(&self, id: &str) -> io::Result<bool> {
        if self.library().get(id).is_some() {
            return Ok(true);
        }
        // Поки файл відкрито тут, ніхто не забере його лише собі, і бібліотека його прочитає.
        let _open = match std::fs::File::open(self.presets_dir.join(format!("{id}.json"))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            file => file?,
        };
        let Some(preset) = Library::with_custom(&self.presets_dir).get(id).cloned() else { return Ok(false) };
        log(&format!("preset loaded late: {id}"));
        Ok(self.library.write().unwrap_or_else(|e| e.into_inner()).upsert(preset))
    }

    /// Останній відомий стан рушія без перевірки на диску: для частих оновлень (головна щосекунди).
    /// Справжню перевірку робить `sound_available`.
    pub fn engine_seen(&self) -> bool {
        self.engine_seen.load(Ordering::SeqCst)
    }

    pub fn engine(&self) -> Option<Engine> {
        #[cfg(test)]
        use_test_data_dir();
        apo::locate().map(Engine::new)
    }

    /// Чи є рушій, а отже й розділ «Звук», пункти трею та клавіші. Перевірка дешева й без таймера:
    /// її роблять при показі вікна, оновленні та відкритті меню трею. Якщо стан змінився з минулого
    /// разу, звукові клавіші реєструються чи знімаються, а стеження за іграми й програмами оновлюється.
    /// Викликається з потоку інтерфейсу й з потоку служби; жодних замків `App` тут не тримаємо.
    pub fn sound_available(&self) -> bool {
        let now = self.engine().is_some();
        if self.engine_seen.swap(now, Ordering::SeqCst) != now {
            self.register_hotkeys();
            if now {
                // Рушій з'явився: стеження вмикається, а правило поточного вікна діє одразу,
                // не чекаючи наступного перемикання вікон.
                crate::play::auto_changed();
            } else {
                crate::play::sync_watcher();
            }
        }
        now
    }

    pub fn preset_name(&self, preset: &Preset) -> String {
        preset.name.clone().unwrap_or_else(|| i18n::t(&preset.name_key()))
    }

    pub fn preset_desc(&self, preset: &Preset) -> String {
        match (&preset.desc, preset.builtin) {
            (Some(desc), _) => desc.clone(),
            (None, true) => i18n::t(&preset.desc_key()),
            (None, false) => String::new(),
        }
    }

    pub fn name_of(&self, id: &str) -> String {
        // Видалений пресет ще може згадуватися в сесії, що триває, — показуємо словами, а не `custom_N`.
        self.preset(id).map(|p| self.preset_name(&p)).unwrap_or_else(|| i18n::t("sound.deleted"))
    }

    /// Обрані пресети, які справді є в бібліотеці, у порядку гортання.
    pub fn favorites(&self) -> Vec<String> {
        let favorites = self.settings().sound.favorites.clone();
        let library = self.library();
        favorites.into_iter().filter(|id| library.get(id).is_some()).collect()
    }

    /// Від якого пресета рахувати «наступний»: в обході — від того, що грав перед ним.
    pub fn cycle_base(&self, current: Option<&str>, order: &[String]) -> Option<String> {
        let (last, _) = self.target_memory();
        switch::cycle_base(order, current, last.as_deref()).map(String::from)
    }

    /// З яким пресетом зараз можна порівняти; `None` — ні з яким.
    pub fn compare_with(&self) -> Option<String> {
        let (last, previous) = self.target_memory();
        switch::compare_target(last.as_deref(), previous.as_deref(), |id| self.preset(id).is_some()).map(String::from)
    }

    /// Скільки власних пресетів не завантажено; наступний виклик дасть 0 — кажемо про це раз.
    pub fn take_oversized_presets(&self) -> usize {
        self.oversized_presets.swap(0, Ordering::SeqCst)
    }

    pub fn perform(&self, action: Action) -> Outcome {
        let _turn = self.stop_previews();
        engine::take_retries(); // лишки від записів поза цим перемиканням
        let outcome = self.run(action.clone());
        let retried = match engine::take_retries() {
            0 => String::new(),
            n => format!(" (file busy, retried {n} times)"),
        };
        log(&format!("{action:?} -> {outcome:?}{retried}"));
        outcome
    }

    fn run(&self, action: Action) -> Outcome {
        self.run_on(&self.engine().ok_or(Failure::NoEngine)?, action)
    }

    fn run_on(&self, engine: &Engine, action: Action) -> Outcome {
        let step = match action {
            Action::Detach => {
                engine.detach().map_err(Failure::from_io)?;
                return Ok(None);
            }
            Action::Apply(id) => Move::Apply(id),
            Action::ApplyTo(target, id) => Move::ApplyTo(target, id),
            Action::ApplyGeneral(id) => Move::ApplyGeneral(id),
            Action::Step(delta) => Move::Step(delta),
            Action::Bypass => Move::Bypass,
            Action::Compare => Move::Compare,
        };
        // Що саме ввімкнути й на якому пристрої, вирішує `control` у ядрі — там це покрито тестами.
        let library = self.library();
        let (_one, mut next) = self.edit();
        let known = Self::device_snapshot(&next, next.sound.mic.denoise);
        // Пресети закріплених пристроїв є лише в налаштуваннях: не збереглися — конфіг теж вертаємо.
        let pins = !next.sound.devices.is_empty();
        let before = pins.then(|| engine.snapshot()).transpose().map_err(Failure::from_io)?;
        let switched = control::perform(engine, &library, &mut next.sound, &step, known.devices())
            .map_err(Failure::from_control)?;
        match before {
            Some(before) if matches!(switched.target, control::Target::Device(_)) => {
                self.save_pins(next, Some((engine, before)))?;
            }
            _ => self.save_settings(next),
        }
        Ok(Some(switched.preset))
    }

    /// Який пристрій грає, які пристрої виводу мають Equalizer APO і чи має його хоч один
    /// мікрофон. Мікрофони перевіряються завжди (від цього залежить, чи є в конфігу секція
    /// мікрофона), а вивід — лише коли щось закріплено: інакше все як раніше, діє загальний пресет.
    /// `denoise` — рівень шумоприглушення, з яким писати секцію мікрофона.
    fn device_snapshot(settings: &Settings, denoise: Level) -> Known {
        let mic_apo = devices::capture_apo_any();
        let plugin = if mic_apo && MIC { plugin_for(denoise, crate::denoiseplugin::installed()) } else { None };
        if settings.sound.devices.is_empty() {
            return Known { playing: None, all: Vec::new(), mic_apo, plugin };
        }
        Known { playing: devices::playing(), all: devices::apo_ids_all(), mic_apo, plugin }
    }

    /// Підключені мікрофони з Equalizer APO. Опитує систему — викликати лише там, де їх показують.
    pub fn mic_devices(&self) -> Vec<FlowDevice> {
        devices::list_flow(Flow::Capture).into_iter().filter(|d| d.apo).collect()
    }

    /// Що грає на мікрофоні. Опитує систему — викликати лише там, де це показують.
    pub fn mic_view(&self) -> MicView {
        let devices = self.mic_devices();
        let apo = !devices.is_empty();
        let preset = if apo { self.engine().and_then(|e| e.mic_current()) } else { None };
        MicView { apo, preset, devices }
    }

    /// Узгоджує секцію мікрофона в конфігу з пристроями: Equalizer APO на мікрофоні могли
    /// ввімкнути чи вимкнути поза Opti (DeviceSelector). Пише конфіг, лише коли він розходиться.
    pub fn sync_mic_section(&self) {
        let Some(engine) = self.engine() else { return };
        let managed = engine.current().is_some();
        let section = engine.mic_current();
        if mic_out_of_sync(managed, devices::capture_apo_any(), section.is_some())
            || hidden_mic_not_flat(managed, section.as_deref())
        {
            log("mic: the config section does not match the devices, rewriting");
            self.rewrite_config();
        }
    }

    /// Дія над мікрофоном. Вивід лишається як є.
    pub fn perform_mic(&self, action: MicMove) -> Outcome {
        let _turn = self.stop_previews();
        let outcome = self.run_mic(&action);
        log(&format!("mic {action:?} -> {outcome:?}"));
        outcome
    }

    fn run_mic(&self, action: &MicMove) -> Outcome {
        let engine = self.engine().ok_or(Failure::NoEngine)?;
        let library = self.library();
        let (_one, mut settings) = self.edit();
        // Новий рівень шумоприглушення пишеться в конфіг тією ж дією.
        let denoise = match action {
            MicMove::Denoise(level) => *level,
            _ => settings.sound.mic.denoise,
        };
        let known = Self::device_snapshot(&settings, denoise);
        let playing = control::perform_mic(&engine, &library, &mut settings.sound, action, known.devices()).map_err(
            |failure| match failure {
                // Обхід без пресета, до якого повертатися.
                control::Failure::NoFavorites => Failure::NoFavorites,
                control::Failure::Io(error) => Failure::from_io(error),
                _ => Failure::Unknown,
            },
        )?;
        self.save_settings(settings);
        Ok(Some(playing))
    }

    /// Переписує конфіг тими самими пресетами — після зміни пристроїв: з'явився чи зник
    /// мікрофон з Equalizer APO (секція мікрофона), новий вивід має отримати загальний пресет.
    /// Поки Opti не керує конфігом, нічого не робить. Чернетка редактора — не вибір: замість неї
    /// повертається те, що було до неї, а наступна проба звучить уже поверх.
    pub fn rewrite_config(&self) {
        if let Some(general) = self.engine().and_then(|e| e.settled().ok().flatten()) {
            let _ = self.perform(Action::ApplyGeneral(general));
        }
    }

    /// На старті програми: якщо в конфігу Opti лишилася чернетка редактора (ПК вимкнули посеред
    /// редагування), вмикає замість неї пресет із бібліотеки. Чужий конфіг не чіпає.
    pub fn restore_library_sound(&self) {
        let Some(engine) = self.engine() else { return };
        let _turn = self.stop_previews();
        let library = self.library();
        let settings = self.settings().clone();
        // Налаштування чи файл пресета не прочиталися — у конфігу правильніше, ніж у пам'яті.
        let unread = |id: &str| library.get(id).is_none() && self.presets_dir.join(format!("{id}.json")).exists();
        let pinned = settings.sound.devices.iter().map(|d| d.preset.clone());
        let before = match engine.draft() {
            Ok(Some(Before::Preset(id))) => Some(id),
            _ => None,
        };
        if !self.settings_writable.load(Ordering::SeqCst) || before.into_iter().chain(pinned).any(|id| unread(&id)) {
            return;
        }
        let known = Self::device_snapshot(&settings, settings.sound.mic.denoise);
        match control::restore(&engine, &library, &settings.sound, known.devices()) {
            Ok(false) => {}
            result => log(&format!("start: the config differed from the library, restored: {result:?}")),
        }
    }

    /// Закриття редактора: повертає звук, який грав до чернетки. `false` — чернетка вже не грає
    /// (звук перемкнули клавішею, сценою чи правилом), і новіший вибір лишається.
    pub fn undo_draft(&self) -> Result<bool, Failure> {
        let _turn = self.stop_previews();
        let engine = self.engine().ok_or(Failure::NoEngine)?;
        let library = self.library();
        let settings = self.settings().clone();
        let known = Self::device_snapshot(&settings, settings.sound.mic.denoise);
        let result =
            control::restore(&engine, &library, &settings.sound, known.devices()).map_err(Failure::from_control);
        log(&format!("draft undone -> {result:?}"));
        result
    }

    /// Пристрій, що грає, — лише коли є що закріплювати.
    fn playing_device(settings: &Settings) -> Option<String> {
        if settings.sound.devices.is_empty() {
            None
        } else {
            devices::playing()
        }
    }

    /// Пам'ять перемикання цілі: (що грало, що грало перед ним) — у пристрою своя, у загального своя.
    fn target_memory(&self) -> (Option<String>, Option<String>) {
        let settings = self.settings().clone();
        let playing = Self::playing_device(&settings);
        match control::target(&settings.sound, playing.as_deref()) {
            control::Target::Device(id) => settings
                .sound
                .device(&id)
                .map(|d| (d.last_preset.clone(), d.previous_preset.clone()))
                .unwrap_or_default(),
            control::Target::General => (settings.sound.last_preset.clone(), settings.sound.previous_preset.clone()),
        }
    }

    /// Рядок пристрою для сторінки «Звук». Опитує систему — викликати лише там, де його показують.
    pub fn device_row(&self) -> DeviceRow {
        let sound = self.settings().sound.clone();
        let list = devices::list();
        let playing = devices::playing().and_then(|id| list.into_iter().find(|d| d.id.eq_ignore_ascii_case(&id)));
        device_row(playing.as_ref(), &sound)
    }

    /// Закріплює за пристроєм `id` загальний пресет. Саме за тим, для якого показано кнопку: поки
    /// вікно її показувало, звук міг перейти на інший.
    pub fn pin_device(&self, id: &str) -> Outcome {
        let outcome = match self.engine() {
            Some(engine) => self.pin_listed(id, &devices::list(), &engine),
            None => Err(Failure::NoEngine),
        };
        log(&format!("pin {id} -> {outcome:?}"));
        outcome
    }

    fn pin_listed(&self, id: &str, list: &[devices::Device], engine: &Engine) -> Outcome {
        let _turn = self.stop_previews();
        let device = list.iter().find(|d| d.apo && d.id.eq_ignore_ascii_case(id)).ok_or(Failure::Unknown)?;
        let library = self.library();
        let (_one, mut next) = self.edit_fresh();
        if let Some(pinned) = next.sound.device(id) {
            return Ok(Some(pinned.preset.clone()));
        }
        let general = match engine.settled() {
            Ok(general) => general.unwrap_or_else(|| FLAT.to_string()),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(Failure::from_io(error)),
            Err(_) => FLAT.to_string(),
        };
        // Усе на копії: не вдасться записати конфіг чи налаштування — лишиться, як було.
        let before = engine.snapshot().map_err(Failure::from_io)?;
        next.sound.pin(&device.id, &device.name, &general);
        let known = Self::device_snapshot(&next, next.sound.mic.denoise);
        let step = Move::ApplyTo(control::Target::Device(device.id.clone()), general.clone());
        control::perform(engine, &library, &mut next.sound, &step, known.devices()).map_err(|e| match e {
            control::Failure::Io(error) => Failure::from_io(error),
            _ => Failure::Unknown,
        })?;
        self.save_pins(next, Some((engine, before)))?;
        Ok(Some(general))
    }

    /// Знімає закріплення з пристрою: далі він грає загальний пресет.
    pub fn unpin(&self, id: &str) -> Outcome {
        self.unpin_device(id, &self.engine().ok_or(Failure::NoEngine)?)
    }

    fn unpin_device(&self, id: &str, engine: &Engine) -> Outcome {
        let _turn = self.stop_previews();
        let library = self.library();
        let (_one, settings) = self.edit_fresh();
        settings.sound.device(id).ok_or(Failure::Unknown)?;
        let mut next = settings.clone();
        next.sound.unpin(id);
        let general = match engine.settled() {
            Ok(Some(general)) => general,
            // Конфіг не наш: закріплення прибираємо лише в налаштуваннях, конфіг користувача не чіпаємо.
            Ok(None) if !engine.is_managed() => {
                self.save_pins(next, None)?;
                return Ok(None);
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(Failure::from_io(error)),
            _ => FLAT.to_string(),
        };
        let before = engine.snapshot().map_err(Failure::from_io)?;
        let known = Self::device_snapshot(&settings, settings.sound.mic.denoise);
        let step = Move::ApplyGeneral(general.clone());
        control::perform(engine, &library, &mut next.sound, &step, known.devices()).map_err(|e| match e {
            control::Failure::Io(error) => Failure::from_io(error),
            _ => Failure::Unknown,
        })?;
        self.save_pins(next, Some((engine, before)))?;
        Ok(Some(general))
    }

    /// Куди зараз діятимуть клавіші, трей і клік по пресету: назва закріпленого пристрою, що грає
    /// (`None` — діє загальний пресет), і пресет, який там грає (`None` — Opti не керує конфігом).
    pub fn sound_view(&self) -> SoundView {
        let general = self.engine().and_then(|e| e.current());
        let settings = self.settings().clone();
        let playing = Self::playing_device(&settings);
        let (target, preset) = control::active(&settings.sound, general, playing.as_deref());
        let device = match &target {
            control::Target::Device(id) => settings.sound.device(id).map(|d| d.name.clone()),
            control::Target::General => None,
        };
        SoundView { target, device, preset }
    }

    // ------------------------------------------------------------ власні пресети

    pub fn new_custom_id(&self) -> String {
        self.library().new_custom_id(&self.presets_dir)
    }

    /// Вмикає пресет, якого може ще не бути в бібліотеці (чернетку редактора), — щоб чути зміни
    /// під час редагування: `Flow::Render` — на цілі виводу, `Flow::Capture` — на мікрофоні.
    /// Останній пресет не запам'ятовує. Пише фоновий потік: вікно не чекає на зайнятий файл.
    pub fn preview(&'static self, preview: Preview) {
        if self.previews.submit(preview) {
            std::thread::spawn(|| self.previews.work(|preview| self.write_preview(preview)));
        }
    }

    fn write_preview(&self, preview: &Preview) {
        let Some(engine) = self.engine() else { return };
        // Копії: поки файл зайнятий, бібліотека й налаштування потрібні вікну.
        let library = self.library().clone();
        let settings = self.settings().clone();
        let known = Self::device_snapshot(&settings, settings.sound.mic.denoise);
        let (flow, target) = (preview.flow, &preview.target);
        let result = audition(&engine, &library, &settings.sound, &preview.preset, known.devices(), flow, target);
        if may_be_heard(&result) {
            preview.heard.store(true, Ordering::SeqCst);
        }
    }

    /// Старші проби вже не зазвучать: та, що чекала, відкинута, а та, що писалася, закінчилась.
    /// Поки живе результат, нові проби чекають. Не викликати із замком налаштувань чи бібліотеки:
    /// вони потрібні потокові проб.
    pub fn stop_previews(&self) -> Turn<'_, Preview> {
        self.previews.stop()
    }

    /// Зберігає власний пресет на диск і в бібліотеку. Новий одразу стає обраним (коли
    /// `favorite`): для того його й створюють — щоб перемикатися на нього. Обрані — пресети
    /// виводу, тож пресет, створений для мікрофона, туди не додається.
    pub fn save_preset(&self, mut preset: Preset, favorite: bool, is_new: bool) -> Result<(), Failure> {
        let id = preset.id.clone();
        preset.file = Some(save_custom(&self.presets_dir, &preset, is_new).map_err(Failure::from_io)?);
        if !self.library.write().unwrap_or_else(|e| e.into_inner()).upsert(preset) {
            return Err(Failure::Unknown); // ідентифікатор вбудованого пресета
        }
        if is_new && favorite {
            self.update_settings(|s| {
                if !s.sound.is_favorite(&id) {
                    s.sound.favorites.push(id.clone());
                }
            });
        }
        log(&format!("preset saved: {id} (new={is_new})"));
        Ok(())
    }

    /// Видаляє власний пресет. Якщо він чи його чернетка грає — спершу прибирає їх із конфігу (див.
    /// [`control::take_out`]). Не вдалося щось одне — не змінюється нічого.
    pub fn delete_preset(&self, id: &str) -> Result<(), Failure> {
        let turn = self.stop_previews();
        let undo = match self.engine() {
            Some(engine) => self.take_out(id, &engine)?.map(|before| (engine, before)),
            None => None,
        };
        let file = self.preset(id).and_then(|p| p.file).unwrap_or_else(|| own_file(&self.presets_dir, id));
        if let Err(error) = delete_custom(&file) {
            if let Some((engine, before)) = undo {
                put_back(&engine, &before);
            }
            return Err(Failure::from_io(error));
        }
        self.library.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.update_settings(|s| s.forget_preset(id));
        drop(turn);
        log(&format!("preset deleted: {id}"));
        // Правила з цим пресетом прибрано, а сесія правила, що діє, ще пам'ятає його: рішення
        // ухвалюється заново (без жодних замків тут — `auto_changed` бере їх сама). У тестах — ні:
        // потік, який вона запускає, втрутився б у тести `play`.
        #[cfg(not(test))]
        {
            crate::play::forget_preset(id);
            crate::play::auto_changed();
        }
        Ok(())
    }

    /// Прибирає пресет із конфігу; повертає, яким той був, якщо його змінено.
    fn take_out(&self, id: &str, engine: &Engine) -> Result<Option<Snapshot>, Failure> {
        let library = self.library();
        let mut next = self.settings().clone();
        next.forget_preset(id);
        let before = engine.snapshot().map_err(Failure::from_io)?;
        let known = Self::device_snapshot(&next, next.sound.mic.denoise);
        let changed = control::take_out(engine, &library, &next.sound, id, known.devices());
        Ok(changed.map_err(Failure::from_control)?.then_some(before))
    }

    // ------------------------------------------------------------ фонова служба

    pub fn attach_bg(&self, handle: bg::Handle) {
        let _ = self.bg.set(handle);
    }

    pub fn set_tray_icon(&self, icon: std::borrow::Cow<'static, [u8]>) {
        if let Some(bg) = self.bg.get() {
            bg.set_icon(icon);
        }
    }

    /// Оновлює підказку значка в треї; `osd` — ще й показати результат на екрані.
    pub fn announce(&self, outcome: &Outcome, osd: bool) {
        let Some(bg) = self.bg.get() else { return };
        // Якщо перемикання діяло на закріплений пристрій, підпис каже, на який.
        let view = self.sound_view();
        let with_device = |id: &str| match &view.device {
            Some(device) if view.preset.as_deref() == Some(id) => format!("{device} · {}", self.name_of(id)),
            _ => self.name_of(id),
        };
        let text = match outcome {
            Ok(Some(id)) => with_device(id),
            Ok(None) => i18n::t("sound.off"),
            Err(failure) => i18n::t(failure.osd_key()),
        };
        if let Ok(active) = outcome {
            let tip = match active {
                Some(id) => format!("Opti · {}", with_device(id)),
                None => "Opti".to_string(),
            };
            bg.set_tooltip(&tip);
        }
        if osd && self.settings().sound.osd {
            bg.show_osd(&i18n::t("osd.title"), &text);
        }
    }

    /// Підказка на екрані (ігровий режим, сцени). Без фонової служби — нічого.
    pub fn show_osd(&self, title: &str, text: &str) {
        if let Some(bg) = self.bg.get() {
            // Сцени й ігровий режим міняють лише загальний пресет: якщо грає закріплений пристрій, кажемо про це.
            match self.sound_view().device {
                Some(device) => bg.show_osd(title, &format!("{text} · {}", with_name("dev.auto_kept", &device))),
                None => bg.show_osd(title, text),
            }
        }
    }

    /// Реєструє глобальні комбінації згідно з налаштуваннями. Звукові — лише коли вони ввімкнені
    /// й є рушій; комбінації сцен — завжди: сцени працюють і без Equalizer APO.
    pub fn register_hotkeys(&self) {
        let Some(bg) = self.bg.get() else { return };
        // Поки вводять нову комбінацію, усі зняті навмисно; після введення їх зареєструють знову.
        if crate::keycapture::active() {
            log("hotkeys: not registered while a new combination is being entered");
            return;
        }
        let (sound, scenes, pin) = {
            let settings = self.settings();
            (settings.sound.clone(), settings.scenes.clone(), settings.pin.clone())
        };
        let combos = [
            (HOTKEY_NEXT, &sound.hotkey_next),
            (HOTKEY_PREV, &sound.hotkey_prev),
            (HOTKEY_BYPASS, &sound.hotkey_bypass),
            (HOTKEY_COMPARE, &sound.hotkey_compare),
        ];
        let engine_present = self.engine().is_some();
        let mut ok = [false; HOTKEYS];
        for (slot, (id, text)) in combos.into_iter().enumerate() {
            bg.unregister_hotkey(id);
            if sound.hotkeys_enabled && engine_present {
                if let Ok(combo) = hotkey::parse(text) {
                    ok[slot] = bg.register_hotkey(id, combo.modifiers, combo.vk);
                }
            }
        }
        log(&format!(
            "hotkeys enabled={} engine={engine_present} registered(next, prev, bypass, compare)={ok:?}",
            sound.hotkeys_enabled
        ));
        *self.hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner()) = Some(ok);

        let mut scene_ok = Vec::new();
        for index in 0..MAX_SCENE_HOTKEYS {
            let id = HOTKEY_SCENE_BASE + index as i32;
            bg.unregister_hotkey(id);
            let Some(scene) = scenes.get(index) else { continue };
            if let Some(Ok(combo)) = scene.hotkey.as_deref().map(hotkey::parse) {
                scene_ok.push((scene.id.clone(), bg.register_hotkey(id, combo.modifiers, combo.vk)));
            }
        }
        log(&format!("scene hotkeys registered={scene_ok:?}"));
        *self.scene_hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner()) = scene_ok;

        bg.unregister_hotkey(HOTKEY_PIN);
        let pin_ok = match hotkey::parse(&pin.hotkey) {
            Ok(combo) if pin.enabled => Some(bg.register_hotkey(HOTKEY_PIN, combo.modifiers, combo.vk)),
            _ => None,
        };
        log(&format!("pin hotkey enabled={} registered={pin_ok:?}", pin.enabled));
        *self.pin_hotkey_ok.lock().unwrap_or_else(|e| e.into_inner()) = pin_ok;
    }

    /// Знімає всі комбінації — на час, поки користувач вводить нову.
    pub fn unregister_hotkeys(&self) {
        if let Some(bg) = self.bg.get() {
            for id in [HOTKEY_NEXT, HOTKEY_PREV, HOTKEY_BYPASS, HOTKEY_COMPARE] {
                bg.unregister_hotkey(id);
            }
            for index in 0..MAX_SCENE_HOTKEYS {
                bg.unregister_hotkey(HOTKEY_SCENE_BASE + index as i32);
            }
            bg.unregister_hotkey(HOTKEY_PIN);
        }
    }

    /// Saves scene `scene_id`'s combination (`None` — none). Returns the translation key of the
    /// reason when it is refused.
    pub fn set_scene_hotkey(&self, scene_id: &str, combo: Option<&str>) -> Result<(), &'static str> {
        let combo = combo.map(str::to_lowercase);
        if let Some(combo) = &combo {
            hotkey::parse(combo).map_err(|_| "keys.err.invalid")?;
            if combo_taken(&self.settings(), Owner::Scene(scene_id), combo) {
                return Err("keys.err.duplicate");
            }
        }
        self.update_settings(|s| {
            if let Some(scene) = s.scenes.iter_mut().find(|s| s.id == scene_id) {
                scene.hotkey = combo;
            }
        });
        Ok(())
    }

    /// Saves the "always on top" combination; empty — none. Returns the translation key of the
    /// reason when it is refused.
    pub fn set_pin_hotkey(&self, combo: &str) -> Result<(), &'static str> {
        let combo = combo.to_lowercase();
        if !combo.is_empty() {
            hotkey::parse(&combo).map_err(|_| "keys.err.invalid")?;
            if combo_taken(&self.settings(), Owner::Pin, &combo) {
                return Err("keys.err.duplicate");
            }
        }
        self.update_settings(|s| s.pin.hotkey = combo);
        Ok(())
    }

    /// Whether the "always on top" combination got registered. A turned-off one, or one not
    /// registered yet, is not shown as taken.
    pub fn pin_hotkey_ok(&self) -> bool {
        self.pin_hotkey_ok.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(true)
    }

    /// On-screen hint without the pinned-device suffix.
    pub fn show_plain_osd(&self, title: &str, text: &str) {
        if let Some(bg) = self.bg.get() {
            bg.show_osd(title, text);
        }
    }

    /// Чи вдалося зареєструвати збережену комбінацію сцени. Сцену без комбінації,
    /// як і до першої спроби реєстрації, не показуємо як зайняту.
    pub fn scene_hotkey_ok(&self, scene_id: &str) -> bool {
        let results = self.scene_hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner());
        results.iter().find(|(id, _)| id == scene_id).is_none_or(|(_, ok)| *ok)
    }

    /// Зберігає нову комбінацію для дії `slot` (0 — наступний, 1 — попередній, 2 — обхід, 3 — порівняння);
    /// порожня — комбінації немає. Повертає ключ перекладу причини, якщо комбінацію не прийнято.
    pub fn set_hotkey(&self, slot: usize, combo: &str) -> Result<(), &'static str> {
        let combo = combo.to_lowercase();
        if !combo.is_empty() {
            hotkey::parse(&combo).map_err(|_| "keys.err.invalid")?;
            if combo_taken(&self.settings(), Owner::Sound(slot), &combo) {
                return Err("keys.err.duplicate");
            }
        }
        self.update_settings(|s| match slot {
            0 => s.sound.hotkey_next = combo,
            1 => s.sound.hotkey_prev = combo,
            2 => s.sound.hotkey_bypass = combo,
            _ => s.sound.hotkey_compare = combo,
        });
        Ok(())
    }

    /// Чи вдалося зареєструвати комбінації (наступний, попередній, обхід, порівняння).
    /// Поки реєстрацію не пробували, жодну не показуємо як зайняту.
    pub fn hotkeys_ok(&self) -> [bool; HOTKEYS] {
        self.hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or([true; HOTKEYS])
    }

    pub fn tray_menu(&self) -> Vec<MenuItem> {
        // Перевірку рушія — до `play::active_scene()`: вона може перереєструвати клавіші.
        let sound_on = self.sound_available();
        let current = self.sound_view().preset;
        let favorites = self.favorites();
        let compare = self.compare_with();
        let scenes = self.settings().scenes.clone();
        let splash = self.settings().splash;
        let scene_ids: Vec<String> = scenes.iter().map(|s| s.id.clone()).collect();
        // Сцени: клік вмикає, повторний — повертає як було.
        let active = crate::play::active_scene();
        let pinned = crate::pin::titles();
        let label = |command: Command| match command {
            Command::PinnedTitle => i18n::t("tray.pinned"),
            Command::Unpin(index) => pinned.get(index).cloned().unwrap_or_default(),
            Command::Favorite(index) => favorites.get(index).map(|id| self.name_of(id)).unwrap_or_default(),
            Command::Scene(index) => scenes
                .get(index)
                .map(|scene| format!("{} · {}", i18n::t("tray.scene"), crate::play::scene_name(scene)))
                .unwrap_or_default(),
            Command::Next => i18n::t("tray.next"),
            Command::Prev => i18n::t("tray.prev"),
            Command::Bypass => i18n::t("tray.bypass"),
            Command::Compare => {
                format!(
                    "{} · {}",
                    i18n::t("tray.compare"),
                    compare.as_deref().map(|id| self.name_of(id)).unwrap_or_default()
                )
            }
            Command::Splash => i18n::t("tray.splash"),
            Command::Open => i18n::t("tray.open"),
            Command::Quit => i18n::t("tray.quit"),
        };
        // Закріплені пристрої є — меню каже, на що діятимуть пункти нижче.
        let header = (sound_on && !self.settings().sound.devices.is_empty()).then(|| {
            let view = self.sound_view();
            let text = match view.device {
                Some(name) => with_name("tray.dev_pinned", &name),
                None => i18n::t("tray.dev_general"),
            };
            [MenuItem::new(TRAY_DEVICE_HEADER, text).disabled(true), MenuItem::separator()]
        });
        let item = |entry: tray::Entry| match entry.command {
            Some(command) => MenuItem::new(command.id(), label(command))
                .checked(entry.checked)
                .disabled(command == Command::PinnedTitle),
            None => MenuItem::separator(),
        };
        let entries = tray::menu(
            &favorites,
            current.as_deref(),
            &scene_ids,
            active.as_deref(),
            compare.is_some(),
            sound_on,
            splash,
        );
        // Pinned windows go first: they depend on neither sound nor scenes.
        let pinned_items = tray::pinned(pinned.len()).into_iter().map(item);
        pinned_items.chain(header.into_iter().flatten()).chain(entries.into_iter().map(item)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_save_warns_until_the_next_success() {
        let dir = crate::tweakstate::tests::TempDir::new("settings-save");
        let path = dir.0.join("settings.json");
        Settings::default().save(&path).expect("запис");
        let app = App::load(dir.0.clone());
        std::fs::remove_file(&path).expect("прибрати файл");
        std::fs::create_dir(&path).expect("перешкода для запису");
        app.set_hotkey(0, "").expect("зміна клавіші");
        assert!(app.settings_unsaved());
        let log = std::fs::read_to_string(data_dir().join("opti.log")).expect("журнал");
        assert!(log.contains("settings: save failed:"));
        std::fs::remove_dir(&path).expect("дозволити запис");
        app.update_settings(|s| s.language = "en".into());
        assert!(!app.settings_unsaved());
        assert!(Settings::load_checked(&path).expect("налаштування").sound.hotkey_next.is_empty());
    }

    #[test]
    fn locked_settings_are_reloaded_on_the_first_update_after_unlock() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = crate::tweakstate::tests::TempDir::new("settings-locked");
        let path = dir.0.join("settings.json");
        let original = Settings { language: "en".into(), ..Settings::default() };
        original.save(&path).expect("запис");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).expect("замок");
        let app = App::load(dir.0.clone());
        app.reload_settings();
        app.update_settings(|s| s.splash = !original.splash);
        drop(lock);
        assert_eq!(Settings::load_checked(&path), Some(original.clone()));
        app.update_settings(|s| s.splash = !original.splash);
        assert_eq!(Settings::load_checked(&path), Some(Settings { splash: !original.splash, ..original }));
    }

    #[test]
    fn failed_unpin_preserves_the_device_in_memory_and_on_disk() {
        let dir = crate::tweakstate::tests::TempDir::new("unpin");
        let app = App::load(dir.0.clone());
        app.update_settings(|s| {
            s.sound.pin(HEADPHONES, "Навушники", "bass");
            s.sound.device_mut(HEADPHONES).expect("пристрій").play("voice");
        });
        let before = app.settings().sound.clone();
        use std::os::windows::fs::OpenOptionsExt;
        let engine = Engine::new(&dir.0);
        engine.apply(&app.preset("warm").expect("пресет")).expect("запис");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(dir.0.join("config.txt")).expect("замок");
        assert!(app.unpin_device(HEADPHONES, &engine).is_err());
        drop(lock);
        assert_eq!(app.settings().sound, before);
        assert_eq!(App::load(dir.0.clone()).settings().sound, before);
        app.unpin_device(HEADPHONES, &engine).expect("відкріплення");
        assert!(App::load(dir.0.clone()).settings().sound.devices.is_empty());
    }

    #[test]
    fn unpinning_after_detach_leaves_the_users_config_alone() {
        let dir = crate::tweakstate::tests::TempDir::new("unpin-detached");
        let config = dir.0.join("config.txt");
        std::fs::write(&config, "Include: peace.txt\n").expect("запис");
        let app = App::load(dir.0.clone());
        app.update_settings(|s| s.sound.pin(HEADPHONES, "Навушники", "bass"));
        let engine = Engine::new(&dir.0);
        assert_eq!(app.unpin_device(HEADPHONES, &engine), Ok(None));
        assert_eq!(std::fs::read_to_string(&config).expect("конфіг"), "Include: peace.txt\n");
        assert!(App::load(dir.0.clone()).settings().sound.devices.is_empty());
    }

    #[test]
    fn settings_are_read_while_a_change_goes_on_and_no_change_is_lost() {
        let (_temp, app, ..) = speakers_and_headphones("state-changing");
        let (one, mut next) = app.edit();
        // Вікно читає, поки зміна ще не закінчилася.
        assert!(app.settings.try_lock().is_ok());
        std::thread::scope(|scope| {
            let other = scope.spawn(|| app.update_settings(|s| s.eye = "tide".into()));
            next.sound.osd = !next.sound.osd;
            let osd = next.sound.osd;
            app.save_settings(next);
            drop(one);
            other.join().expect("друга зміна");
            for settings in [app.settings().clone(), Settings::load_checked(&app.settings_path).expect("на диску")]
            {
                assert_eq!((settings.sound.osd, settings.eye.as_str()), (osd, "tide"));
            }
        });
    }

    /// Колонки із закріпленим «voice» і навушники, за якими нічого не закріплено; загальний — «warm».
    fn speakers_and_headphones(test: &str) -> (crate::tweakstate::tests::TempDir, App, Engine, [devices::Device; 2]) {
        let dir = crate::tweakstate::tests::TempDir::new(test);
        let app = App::load(dir.0.clone());
        app.update_settings(|s| s.sound.pin(SPEAKERS, "Колонки", "voice"));
        let engine = Engine::new(&dir.0);
        engine.apply(&app.preset("warm").expect("пресет")).expect("запис");
        let speakers = devices::Device { id: SPEAKERS.into(), name: "Колонки".into(), ..device(true) };
        (dir, app, engine, [speakers, device(true)])
    }

    #[test]
    fn pinning_acts_on_the_asked_device_and_leaves_the_others() {
        let (dir, app, engine, list) = speakers_and_headphones("pin");
        // Регістр літер в ідентифікаторі неважливий.
        assert_eq!(app.pin_listed(&HEADPHONES.to_uppercase(), &list, &engine), Ok(Some("warm".into())));
        let sound = App::load(dir.0.clone()).settings().sound.clone();
        assert_eq!(sound, app.settings().sound);
        let pins: Vec<_> = sound.devices.iter().map(|d| (d.id.as_str(), d.preset.as_str())).collect();
        assert_eq!(pins, [(SPEAKERS, "voice"), (HEADPHONES, "warm")]);
        assert_eq!(engine.current().as_deref(), Some("warm"));
        // Уже закріплений — його пресет не міняється на загальний.
        assert_eq!(app.pin_listed(SPEAKERS, &list, &engine), Ok(Some("voice".into())));
        assert_eq!(app.settings().sound, sound);
    }

    #[test]
    fn failed_pin_leaves_the_settings_as_they_were() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, app, engine, list) = speakers_and_headphones("pin-failed");
        let before = app.settings().sound.clone();
        let config = dir.0.join("config.txt");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&config).expect("замок");
        assert!(app.pin_listed(HEADPHONES, &list, &engine).is_err());
        drop(lock);
        assert_eq!(app.settings().sound, before);
        assert_eq!(App::load(dir.0.clone()).settings().sound, before);
    }

    #[test]
    fn pinning_a_device_that_is_gone_changes_nothing() {
        let (dir, app, engine, [speakers, headphones]) = speakers_and_headphones("pin-gone");
        let before = app.settings().sound.clone();
        let config = std::fs::read_to_string(dir.0.join("config.txt")).expect("конфіг");
        let no_apo = devices::Device { apo: false, ..headphones };
        for list in [vec![speakers.clone()], vec![speakers, no_apo]] {
            assert_eq!(app.pin_listed(HEADPHONES, &list, &engine), Err(Failure::Unknown));
            assert_eq!(app.settings().sound, before);
        }
        assert_eq!(std::fs::read_to_string(dir.0.join("config.txt")).expect("конфіг"), config);
    }

    /// Файл, відкритий іншою програмою: `share` — що вона дозволяє решті (1 — лише читати, 0 — нічого).
    fn hold(path: &std::path::Path, share: u32) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(share).open(path).expect("замок")
    }

    /// Файли теки Equalizer APO з їхнім вмістом.
    fn files(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        let names = ["config.txt", "opti-preset.txt", "config.before-opti.txt"];
        names.iter().filter_map(|n| Some((n.to_string(), std::fs::read(dir.join(n)).ok()?))).collect()
    }

    /// Робить так, що settings.json більше не записати.
    fn block_settings(dir: &std::path::Path) {
        let path = dir.join("settings.json");
        std::fs::remove_file(&path).expect("прибрати файл");
        std::fs::create_dir(&path).expect("перешкода для запису");
    }

    #[test]
    fn a_pin_that_cannot_be_saved_puts_the_config_back() {
        for foreign in [false, true] {
            let (dir, app, engine, list) = speakers_and_headphones("pin-unsaved");
            if foreign {
                std::fs::write(dir.0.join("config.txt"), "Include: peace.txt\n").expect("запис");
                std::fs::remove_file(dir.0.join("config.before-opti.txt")).expect("копії ще немає");
            }
            let (before, sound) = (files(&dir.0), app.settings().sound.clone());
            block_settings(&dir.0);
            assert_eq!(app.pin_listed(HEADPHONES, &list, &engine), Err(Failure::Settings));
            assert!(!app.settings_unsaved(), "у пам'яті те саме, що на диску");
            assert_eq!(app.settings().sound, sound);
            assert_eq!(files(&dir.0), before);
            std::fs::remove_dir(dir.0.join("settings.json")).expect("дозволити запис");
            app.pin_listed(HEADPHONES, &list, &engine).expect("закріплення");
        }
    }

    #[test]
    fn an_unpin_that_cannot_be_saved_puts_the_config_back() {
        for foreign in [false, true] {
            let (dir, app, engine, list) = speakers_and_headphones("unpin-unsaved");
            app.pin_listed(HEADPHONES, &list, &engine).expect("закріплення");
            if foreign {
                std::fs::write(dir.0.join("config.txt"), "Include: peace.txt\n").expect("запис");
            }
            let (before, sound) = (files(&dir.0), app.settings().sound.clone());
            block_settings(&dir.0);
            assert_eq!(app.unpin_device(SPEAKERS, &engine), Err(Failure::Settings));
            assert_eq!(app.settings().sound, sound);
            assert_eq!(files(&dir.0), before);
        }
    }

    /// Інакше після перезапуску вікно показувало б «voice», а грав би «bass».
    #[test]
    fn a_pinned_preset_that_cannot_be_saved_is_not_switched() {
        let (dir, app, engine, _) = speakers_and_headphones("pinned-unsaved");
        let to = |id: &str| Action::ApplyTo(control::Target::Device(SPEAKERS.into()), id.into());
        app.run_on(&engine, to("voice")).expect("запис");
        let (before, sound) = (files(&dir.0), app.settings().sound.clone());
        block_settings(&dir.0);
        assert_eq!(app.run_on(&engine, to("bass")), Err(Failure::Settings));
        assert_eq!(app.settings().sound, sound);
        assert_eq!(files(&dir.0), before);
        std::fs::remove_dir(dir.0.join("settings.json")).expect("дозволити запис");
        assert_eq!(app.run_on(&engine, to("bass")), Ok(Some("bass".into())));
        let saved = App::load(dir.0.clone()).settings().sound.clone();
        assert_eq!(saved.device(SPEAKERS).map(|d| d.preset.as_str()), Some("bass"));
    }

    /// Програма з пресетом `custom_1`, обраним і згаданим у правилі, та підставний Equalizer APO.
    fn app_with_custom(test: &str) -> (crate::tweakstate::tests::TempDir, App, PathBuf) {
        let dir = crate::tweakstate::tests::TempDir::new(test);
        let app = App::load(dir.0.clone());
        let preset = Preset::from_apo("custom_1", "test", "Preamp: -2 dB").expect("пресет");
        app.save_preset(preset, true, true).expect("запис");
        app.update_settings(|s| {
            s.auto.rules.push(opti_core::play::AppRule {
                path: r"C:\x.exe".into(),
                preset: "custom_1".into(),
                when: Default::default(),
            })
        });
        let file = dir.0.join("presets").join("custom_1.json");
        (dir, app, file)
    }

    #[test]
    fn a_playing_preset_is_deleted_only_after_the_sound_moved_off_it() {
        let (_apo, engine) = test_apo();
        let (_dir, app, file) = app_with_custom("delete-playing");
        app.perform(Action::Apply("custom_1".into())).expect("увімкнено");
        let (config, settings) = (files(engine.dir()), app.settings().clone());

        let lock = hold(&engine.dir().join("config.txt"), 1);
        assert!(app.delete_preset("custom_1").is_err());
        drop(lock);
        assert!(file.exists() && app.preset("custom_1").is_some());
        assert_eq!((files(engine.dir()), app.settings().clone()), (config.clone(), settings.clone()));

        // Конфіг записати вдалося, а файл пресета зайнятий: грає далі те саме.
        let lock = hold(&file, 0);
        assert!(app.delete_preset("custom_1").is_err());
        drop(lock);
        assert!(file.exists() && app.preset("custom_1").is_some());
        assert_eq!((files(engine.dir()), app.settings().clone()), (config, settings));

        app.delete_preset("custom_1").expect("видалення");
        assert!(!file.exists() && app.preset("custom_1").is_none());
        assert_eq!(engine.current().as_deref(), Some(FLAT));
        let settings = app.settings().clone();
        assert!(!settings.sound.is_favorite("custom_1") && settings.auto.rules.is_empty());
    }

    #[test]
    fn deleting_a_preset_drops_its_draft_from_the_users_config() {
        let (_apo, engine) = test_apo();
        let (_dir, app, file) = app_with_custom("delete-draft");
        std::fs::write(engine.dir().join("config.txt"), "Include: peace.txt\n").expect("запис");
        let (preset, sound) = (app.preset("custom_1").expect("пресет"), app.settings().sound.clone());
        let (devices, target) = (Devices::default(), control::Target::General);
        control::preview(&engine, &app.library(), &sound, &preset, devices, &target).expect("чернетка");
        let draft = files(engine.dir());

        let lock = hold(&file, 0);
        assert!(app.delete_preset("custom_1").is_err());
        drop(lock);
        assert_eq!(files(engine.dir()), draft, "чернетка грає далі");

        app.delete_preset("custom_1").expect("видалення");
        let config = std::fs::read_to_string(engine.dir().join("config.txt")).expect("конфіг");
        assert_eq!(config, "Include: peace.txt\n");
    }

    #[test]
    fn deleting_a_preset_moves_the_pinned_device_off_it() {
        let (_apo, engine) = test_apo();
        let (_dir, app, _) = app_with_custom("delete-pinned");
        app.update_settings(|s| s.sound.pin(HEADPHONES, "Навушники", "custom_1"));
        app.perform(Action::ApplyGeneral("warm".into())).expect("увімкнено");
        assert_eq!(engine.device_presets(), [(HEADPHONES.to_string(), "custom_1".to_string())]);
        app.delete_preset("custom_1").expect("видалення");
        assert_eq!(engine.device_presets(), [(HEADPHONES.to_string(), FLAT.to_string())]);
        assert_eq!(engine.current().as_deref(), Some("warm"));
        assert_eq!(app.settings().sound.device(HEADPHONES).map(|d| d.preset.clone()).as_deref(), Some(FLAT));
    }

    /// Редагують `custom_1`, а грав інший пресет: зміна пристроїв не робить чернетку вибором.
    #[test]
    fn a_draft_is_not_taken_for_the_chosen_preset() {
        let (_apo, engine) = test_apo();
        let (_dir, app, _) = app_with_custom("draft-not-chosen");
        let hear = |app: &App, engine: &Engine, id: &str| {
            let (preset, sound) = (app.preset(id).expect("пресет"), app.settings().sound.clone());
            let target = control::Target::General;
            control::preview(engine, &app.library(), &sound, &preset, Devices::default(), &target).expect("чернетка");
        };
        app.perform(Action::Apply("voice".into())).expect("увімкнено");
        hear(&app, &engine, "custom_1");
        app.rewrite_config();
        assert_eq!(engine.current().as_deref(), Some("voice"));

        let (_dir, app, engine, list) = speakers_and_headphones("pin-draft");
        hear(&app, &engine, "rock");
        assert_eq!(app.pin_listed(HEADPHONES, &list, &engine), Ok(Some("warm".into())));
        hear(&app, &engine, "rock");
        assert_eq!(app.unpin_device(HEADPHONES, &engine), Ok(Some("warm".into())));
    }

    #[test]
    fn a_preset_that_does_not_play_is_deleted_even_if_the_config_is_busy() {
        let (_apo, engine) = test_apo();
        for managed in [true, false] {
            let (_dir, app, file) = app_with_custom("delete-idle");
            let config = engine.dir().join("config.txt");
            if managed {
                app.perform(Action::Apply("warm".into())).expect("увімкнено");
            } else {
                std::fs::write(&config, "Include: peace.txt\n").expect("запис");
            }
            let before = files(engine.dir());
            let lock = hold(&config, 1);
            app.delete_preset("custom_1").expect("видалення");
            drop(lock);
            assert!(!file.exists() && app.preset("custom_1").is_none());
            assert_eq!(files(engine.dir()), before);
        }
    }

    #[test]
    fn a_preset_is_saved_and_deleted_only_in_the_file_it_came_from() {
        let _apo = test_apo();
        let dir = crate::tweakstate::tests::TempDir::new("preset-source");
        let presets = dir.folder("presets");
        // Два файли з одним ідентифікатором; `custom_1.json` немає, тож діє перший.
        let write = |name: &str, preamp: &str| {
            let preset = Preset::from_apo("custom_1", name, preamp).expect("пресет");
            let path = presets.join(name);
            std::fs::write(&path, serde_json::to_string(&preset).expect("json")).expect("запис");
            path
        };
        let (first, second) = (write("A.json", "Preamp: -2 dB"), write("B.json", "Preamp: -5 dB"));
        let app = App::load(dir.0.clone());
        let other = std::fs::read(&second).expect("файл");
        let mut edited = app.preset("custom_1").expect("пресет");
        assert_eq!(edited.gain, -2.0);
        edited.gain = 3.0;

        let lock = hold(&first, 0);
        assert!(app.save_preset(edited.clone(), false, false).is_err());
        assert!(app.delete_preset("custom_1").is_err());
        drop(lock);
        assert_eq!(app.preset("custom_1").expect("пресет").gain, -2.0);
        assert_eq!(std::fs::read(&second).expect("файл"), other);

        // Після збереження шлях той самий.
        for gain in [3.0, 4.0] {
            edited.gain = gain;
            app.save_preset(edited.clone(), false, false).expect("зміна");
            assert_eq!(App::load(dir.0.clone()).preset("custom_1").expect("пресет").gain, gain);
        }
        app.delete_preset("custom_1").expect("видалення");
        assert!(!first.exists());
        assert_eq!(std::fs::read(&second).expect("файл"), other);
    }

    #[test]
    fn a_preset_whose_file_was_busy_at_startup_still_exists() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = crate::tweakstate::tests::TempDir::new("preset-exists");
        let presets = dir.folder("presets");
        let preset = Preset::from_apo("custom_1", "test", "Preamp: -2 dB").expect("пресет");
        let path = save_custom(&presets, &preset, true).expect("запис");
        std::fs::write(presets.join("custom_2.json"), "{").expect("запис");
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).expect("замок");
        let app = App::load(dir.0.clone());
        assert!(app.preset("custom_1").is_none());
        assert!(app.preset_exists("custom_1").is_err(), "зайнятий файл — не видалений пресет");
        drop(lock);
        assert_eq!(app.preset_exists("custom_1").ok(), Some(true));
        assert!(app.preset("custom_1").is_some(), "прочитаний пресет тепер у бібліотеці");
        assert_eq!(app.preset_exists("voice").ok(), Some(true));
        assert_eq!(app.preset_exists("custom_2").ok(), Some(false), "зіпсований файл");
        assert_eq!(app.preset_exists("custom_3").ok(), Some(false), "файла немає");
    }

    #[test]
    fn a_failed_preview_is_undone_only_if_it_could_change_the_config() {
        let io = |kind| Err(control::Failure::Io(io::Error::from(kind)));
        assert!(may_be_heard(&Ok(())));
        assert!(may_be_heard(&io(io::ErrorKind::Other)));
        assert!(!may_be_heard(&io(io::ErrorKind::PermissionDenied)));
        assert!(!may_be_heard(&Err(control::Failure::Unknown)));
    }

    #[test]
    fn new_presets_skip_broken_files_and_refuse_late_collisions() {
        let dir = crate::tweakstate::tests::TempDir::new("preset-collision");
        let presets = dir.0.join("presets");
        std::fs::create_dir(&presets).expect("тека");
        std::fs::write(presets.join("custom_1.json"), "{").expect("запис");
        let app = App::load(dir.0.clone());
        let id = app.new_custom_id();
        assert_eq!(id, "custom_2");
        let path = presets.join("custom_2.json");
        std::fs::write(&path, "mine").expect("запис");
        let mut preset = Preset::from_apo(&id, "test", "Preamp: -2 dB").expect("пресет");
        assert!(app.save_preset(preset.clone(), false, true).is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("файл"), "mine");
        assert!(app.preset(&id).is_none());
        std::fs::remove_file(&path).expect("видалення");
        app.save_preset(preset.clone(), false, true).expect("створення");
        preset.gain = 3.0;
        app.save_preset(preset, false, false).expect("зміна");
        assert_eq!(Library::with_custom(&presets).get(&id).expect("пресет").gain, 3.0);
    }

    #[test]
    fn settings_can_be_saved_after_broken_json_was_moved_aside() {
        let dir = crate::tweakstate::tests::TempDir::new("settings-broken");
        let path = dir.0.join("settings.json");
        std::fs::write(&path, "{").expect("запис");
        let app = App::load(dir.0.clone());
        app.update_settings(|s| s.language = "en".into());
        assert_eq!(Settings::load_checked(&path).expect("налаштування").language, "en");
    }

    #[test]
    fn tests_never_find_the_real_equalizer_apo() {
        let dir = use_test_data_dir();
        assert!(app().engine().is_some_and(|engine| engine.dir().starts_with(&dir)));
    }

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";
    const SPEAKERS: &str = "{0.0.0.00000000}.{11111111-6aaa-4767-bc2c-a0b124f6a944}";

    fn device(apo: bool) -> devices::Device {
        devices::Device { id: HEADPHONES.into(), name: "Навушники".into(), apo, effects_off: false }
    }

    fn pinned() -> SoundSettings {
        let mut sound = SoundSettings::default();
        sound.pin(HEADPHONES, "Навушники", "voice");
        sound
    }

    #[test]
    fn row_for_a_pinned_playing_device_names_it_and_offers_to_unpin() {
        let row = device_row(Some(&device(true)), &pinned());
        assert_eq!((row.id.as_str(), row.text), (HEADPHONES, with_name("dev.pinned", "Навушники")));
        assert!((row.pinned, row.can_pin, row.any_pinned) == (true, false, true));
    }

    #[test]
    fn row_for_an_unpinned_playing_device_names_it_and_offers_to_pin() {
        let row = device_row(Some(&device(true)), &SoundSettings::default());
        assert_eq!(row.text, with_name("dev.all_playing", "Навушники"));
        assert!((row.pinned, row.can_pin, row.any_pinned) == (false, true, false));
    }

    #[test]
    fn playing_device_where_windows_bypasses_effects_says_presets_do_not_apply() {
        assert_ne!(i18n::t("dev.effects_off"), "dev.effects_off", "немає перекладу");
        let bypassed = devices::Device { effects_off: true, ..device(true) };
        let row = device_row(Some(&bypassed), &SoundSettings::default());
        assert_eq!(row.text, with_name("dev.effects_off", "Навушники"));
        assert!(row.can_pin && !row.pinned);
        // Закріплений теж: кнопка лишається «Зняти», але текст — про вимкнені ефекти.
        let row = device_row(Some(&bypassed), &pinned());
        assert_eq!(row.text, with_name("dev.effects_off", "Навушники"));
        assert!(row.pinned && !row.can_pin);
        // Без Equalizer APO прапорець нічого не змінює.
        let plain = devices::Device { effects_off: true, ..device(false) };
        assert_eq!(device_row(Some(&plain), &SoundSettings::default()).text, with_name("dev.noapo", "Навушники"));
    }

    #[test]
    fn device_without_equalizer_apo_cannot_be_pinned() {
        let row = device_row(Some(&device(false)), &SoundSettings::default());
        assert_eq!(row.text, with_name("dev.noapo", "Навушники"));
        assert!(!row.can_pin);
    }

    #[test]
    fn unknown_playing_device_still_says_what_the_switch_applies_to() {
        assert_eq!(device_row(None, &SoundSettings::default()).text, i18n::t("dev.all"));
        let row = device_row(None, &pinned());
        assert_eq!(row.text, i18n::t("dev.unknown"));
        assert!(row.any_pinned && !row.can_pin && !row.pinned);
    }

    #[test]
    fn scene_hotkey_ids_map_to_scene_numbers() {
        assert_eq!(scene_of_hotkey(HOTKEY_SCENE_BASE), Some(0));
        assert_eq!(scene_of_hotkey(HOTKEY_SCENE_BASE + 3), Some(3));
        assert_eq!(scene_of_hotkey(HOTKEY_SCENE_BASE + MAX_SCENE_HOTKEYS as i32 - 1), Some(MAX_SCENE_HOTKEYS - 1));
        assert_eq!(scene_of_hotkey(HOTKEY_SCENE_BASE + MAX_SCENE_HOTKEYS as i32), None);
        assert_eq!(scene_of_hotkey(HOTKEY_NEXT), None);
        assert_eq!(scene_of_hotkey(HOTKEY_COMPARE), None);
        assert_eq!(scene_of_hotkey(i32::MIN), None);
    }

    #[test]
    fn scene_combo_clashes_with_sound_actions_and_other_scenes_only() {
        let mut settings = Settings::default();
        settings.scenes[1].hotkey = Some("ctrl+alt+w".into());
        let work = settings.scenes[1].id.clone();
        let game = settings.scenes[0].id.clone();
        // Звукова комбінація зайнята для будь-якої сцени.
        let next = settings.sound.hotkey_next.clone();
        assert!(combo_taken(&settings, Owner::Scene(&game), &next));
        // Комбінація іншої сцени — зайнята, своя — ні; запис не важить.
        assert!(combo_taken(&settings, Owner::Scene(&game), "Ctrl + Alt + W"));
        assert!(!combo_taken(&settings, Owner::Scene(&work), "ctrl+alt+w"));
        assert!(!combo_taken(&settings, Owner::Scene(&game), "ctrl+alt+g"));
    }

    #[test]
    fn pin_combo_clashes_both_ways() {
        let mut settings = Settings::default();
        settings.scenes[0].hotkey = Some("ctrl+alt+g".into());
        let work = settings.scenes[1].id.clone();
        let pin = settings.pin.hotkey.clone();
        let bypass = settings.sound.hotkey_bypass.clone();
        // Neither sound nor a scene can take the "always on top" combination.
        assert!(combo_taken(&settings, Owner::Sound(0), &pin));
        assert!(combo_taken(&settings, Owner::Scene(&work), &pin));
        // And "always on top" cannot take a sound or scene one; its own is free.
        assert!(combo_taken(&settings, Owner::Pin, &bypass));
        assert!(combo_taken(&settings, Owner::Pin, "ctrl+alt+g"));
        assert!(!combo_taken(&settings, Owner::Pin, &pin));
        // A sound action may keep its own combination.
        assert!(!combo_taken(&settings, Owner::Sound(2), &bypass));
    }

    #[test]
    fn deleted_preset_is_named_in_words_not_by_its_raw_id() {
        // Сесія чи сцена може ще пам'ятати пресет, який уже видалили (`custom_N`).
        let name = app().name_of("custom_999999");
        assert_eq!(name, i18n::t("sound.deleted"));
        assert_ne!(name, "sound.deleted", "ключа перекладу немає");
        assert_eq!(app().name_of("flat"), app().preset_name(&app().preset("flat").expect("вбудований")));
    }

    #[test]
    fn mic_tab_lists_flat_mic_and_custom_only() {
        let library = app().library();
        let by_id = |id: &str| library.get(id).cloned().expect("вбудований пресет");
        let mut custom = by_id("voice");
        custom.id = "custom_1".into();
        custom.category = Category::Custom;
        custom.builtin = false;
        for (preset, input, output) in [
            (by_id(FLAT), true, true),
            (by_id("mic_clean"), true, false),
            (by_id("mic_radio"), true, false),
            (custom, true, true),
            (by_id("voice"), false, true),
            (by_id("balanced"), false, true),
        ] {
            assert_eq!(listed(TAB_INPUT, &preset), input, "{} на «Ввід»", preset.id);
            assert_eq!(listed(TAB_OUTPUT, &preset), output, "{} на «Вивід»", preset.id);
        }
        // Невідома вкладка — як «Вивід»: мікрофонні пресети туди не потрапляють.
        assert!(!listed("", &by_id("mic_clean")));
    }

    #[test]
    fn plugin_line_only_when_dll_is_present() {
        for level in [Level::Off, Level::Light, Level::Medium, Level::Strong] {
            // Без DLL рядок `VSTPlugin:` у конфіг не потрапляє за жодного рівня.
            assert_eq!(plugin_for(level, false), None, "{level:?} без DLL");
            assert_eq!(plugin_for(level, true), denoise::config_line(level), "{level:?} з DLL");
        }
        assert!(plugin_for(Level::Medium, true).is_some_and(|line| line.starts_with("VSTPlugin:")));
    }

    fn mic(name: &str, apo: bool, rate: Option<u32>) -> FlowDevice {
        FlowDevice {
            guid: format!("{{{name}}}"),
            name: name.into(),
            flow: Flow::Capture,
            apo,
            partial: false,
            effects_off: false,
            sample_rate: rate,
        }
    }

    #[test]
    fn mic_card_names_mics_with_apo_and_warns_when_one_is_not_48k() {
        let fifine = mic("Fifine", true, Some(48_000));
        let headset = mic("Гарнітура", true, Some(44_100));
        let camera = mic("Камера", false, Some(16_000));
        assert_eq!(mic_names(&[fifine.clone(), camera.clone(), headset.clone()]), "Fifine · Гарнітура");
        assert_eq!(mic_names(std::slice::from_ref(&camera)), "");
        // Попередження — лише про мікрофони, які Equalizer APO справді обробляє.
        assert!(rate_warning(&[fifine.clone(), headset]));
        assert!(!rate_warning(&[fifine.clone(), camera]));
        // Частоту Windows не записала — не лякаємо даремно.
        assert!(!rate_warning(&[mic("Без формату", true, None), fifine]));
    }

    #[test]
    fn mic_card_warns_when_windows_bypasses_effects_on_a_mic_with_apo() {
        let fifine = mic("Fifine", true, Some(48_000));
        let off = FlowDevice { effects_off: true, ..mic("Гарнітура", true, None) };
        let camera_off = FlowDevice { effects_off: true, ..mic("Камера", false, None) };
        assert!(effects_warning(&[fifine.clone(), off]));
        // Мікрофон без Equalizer APO Opti не обробляє — про нього не попереджаємо.
        assert!(!effects_warning(&[fifine, camera_off]));
        assert!(!effects_warning(&[]));
    }

    #[test]
    fn hidden_mic_keeps_only_a_flat_section() {
        if MIC {
            return;
        }
        // Секція з пресетом мікрофона в конфігу Opti переписується рівною; рівна — ні.
        assert!(hidden_mic_not_flat(true, Some("mic_clean")));
        assert!(!hidden_mic_not_flat(true, Some(FLAT)));
        assert!(!hidden_mic_not_flat(true, None));
        // Чужий конфіг не чіпаємо.
        assert!(!hidden_mic_not_flat(false, Some("mic_clean")));
    }

    #[test]
    fn mic_section_is_rewritten_only_when_it_disagrees_with_devices() {
        // Equalizer APO на мікрофоні ввімкнули поза Opti — секція має з'явитися; вимкнули — зникнути.
        assert!(mic_out_of_sync(true, true, false));
        assert!(mic_out_of_sync(true, false, true));
        // Усе збігається — config.txt не переписуємо.
        assert!(!mic_out_of_sync(true, true, true));
        assert!(!mic_out_of_sync(true, false, false));
        // Конфіг не Opti — не чіпаємо.
        assert!(!mic_out_of_sync(false, true, false));
    }

    #[test]
    fn pinned_device_that_is_not_playing_leaves_the_general_row() {
        let other = devices::Device {
            id: "{0.0.0.00000000}.{other}".into(),
            name: "Колонки".into(),
            apo: true,
            effects_off: false,
        };
        let row = device_row(Some(&other), &pinned());
        assert_eq!(row.text, with_name("dev.all_playing", "Колонки"));
        assert!(row.can_pin && row.any_pinned);
    }
}
