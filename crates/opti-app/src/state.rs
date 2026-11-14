//! Стан програми та дії над звуком. Усе тут можна викликати з будь-якого потоку:
//! з вікна, з потоку трея й гарячих клавіш, з командного рядка.

use opti_core::audio::library::{delete_custom, save_custom};
use opti_core::audio::{switch, Engine, Library, Preset, FLAT};
use opti_core::settings::Settings;
use opti_core::{hotkey, i18n};
use opti_win::apo;
use opti_win::bg::{self, MenuItem};
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard};

pub const HOTKEY_NEXT: i32 = 1;
pub const HOTKEY_PREV: i32 = 2;
pub const HOTKEY_BYPASS: i32 = 3;

pub const MENU_OPEN: u32 = 1;
pub const MENU_BYPASS: u32 = 2;
pub const MENU_QUIT: u32 = 3;
pub const MENU_NEXT: u32 = 4;
pub const MENU_PREV: u32 = 5;
/// Пункти обраних пресетів: `MENU_FAVORITE + номер у списку`.
pub const MENU_FAVORITE: u32 = 100;
/// Пункти сцен: `MENU_SCENE + номер сцени`.
pub const MENU_SCENE: u32 = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Apply(String),
    /// Гортання обраних: +1 — наступний, −1 — попередній.
    Step(i32),
    /// Перемикання між пресетом і «без обробки».
    Bypass,
    /// Повернути конфіг, який був до Opti.
    Detach,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NoEngine,
    Denied,
    NoFavorites,
    Unknown,
    Io(String),
}

impl Failure {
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
            Failure::Unknown => "sound.err.unknown",
            Failure::Io(_) => "sound.err.io",
        }
    }

    /// Ключ короткого тексту для підказки на екрані.
    fn osd_key(&self) -> &'static str {
        match self {
            Failure::NoEngine => "osd.missing",
            Failure::Denied => "osd.denied",
            Failure::NoFavorites => "osd.nofav",
            Failure::Unknown | Failure::Io(_) => "osd.error",
        }
    }
}

/// Результат дії: ідентифікатор активного пресета (`None` — Opti від'єднано).
pub type Outcome = Result<Option<String>, Failure>;

pub struct App {
    library: RwLock<Library>,
    presets_dir: PathBuf,
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    bg: OnceLock<bg::Handle>,
    /// `None` — реєстрацію ще не пробували (фонову службу не запущено).
    hotkeys_ok: Mutex<Option<[bool; 3]>>,
}

static APP: OnceLock<App> = OnceLock::new();

/// Тека даних Opti 3. `OPTI_DATA_DIR` підміняє її в тестах і для знімків екрана.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OPTI_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Opti").join("v3")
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
        let dir = data_dir();
        let settings_path = dir.join("settings.json");
        let settings = Settings::load(&settings_path);
        i18n::set_language(&settings.language);
        App {
            library: RwLock::new(Library::with_custom(&dir.join("presets"))),
            presets_dir: dir.join("presets"),
            settings: Mutex::new(settings),
            settings_path,
            bg: OnceLock::new(),
            hotkeys_ok: Mutex::new(None),
        }
    })
}

pub fn app() -> &'static App {
    init()
}

impl App {
    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Змінює налаштування й одразу зберігає їх на диск.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings();
        change(&mut settings);
        // Не вдалося зберегти (диск повний, тека захищена) — працюємо далі з тим, що в пам'яті.
        let _ = settings.save(&self.settings_path);
    }

    /// Перечитує налаштування з диска (їх могла змінити інша копія програми).
    pub fn reload_settings(&self) {
        *self.settings() = Settings::load(&self.settings_path);
    }

    pub fn library(&self) -> RwLockReadGuard<'_, Library> {
        self.library.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Копія пресета: щоб не тримати бібліотеку заблокованою, поки з ним працюють.
    pub fn preset(&self, id: &str) -> Option<Preset> {
        self.library().get(id).cloned()
    }

    pub fn engine(&self) -> Option<Engine> {
        apo::locate().map(Engine::new)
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
        self.preset(id).map(|p| self.preset_name(&p)).unwrap_or_else(|| id.to_string())
    }

    /// Обрані пресети, які справді є в бібліотеці, у порядку гортання.
    pub fn favorites(&self) -> Vec<String> {
        let favorites = self.settings().sound.favorites.clone();
        let library = self.library();
        favorites.into_iter().filter(|id| library.get(id).is_some()).collect()
    }

    /// Від якого пресета рахувати «наступний»: в обході — від того, що грав перед ним.
    pub fn cycle_base(&self, current: Option<&str>, order: &[String]) -> Option<String> {
        match current {
            Some(FLAT) if !order.iter().any(|id| id == FLAT) => self.settings().sound.last_preset.clone(),
            other => other.map(String::from),
        }
    }

    fn apply(&self, engine: &Engine, id: &str) -> Outcome {
        let preset = self.preset(id).ok_or(Failure::Unknown)?;
        engine.apply(&preset).map_err(Failure::from_io)?;
        if preset.id != FLAT {
            self.update_settings(|s| s.sound.last_preset = Some(preset.id.clone()));
        }
        Ok(Some(preset.id.clone()))
    }

    pub fn perform(&self, action: Action) -> Outcome {
        let outcome = self.run(action.clone());
        log(&format!("{action:?} -> {outcome:?}"));
        outcome
    }

    fn run(&self, action: Action) -> Outcome {
        let engine = self.engine().ok_or(Failure::NoEngine)?;
        match action {
            Action::Apply(id) => self.apply(&engine, &id),
            Action::Step(delta) => {
                let order = self.favorites();
                let base = self.cycle_base(engine.current().as_deref(), &order);
                let target = switch::step(&order, base.as_deref(), delta).ok_or(Failure::NoFavorites)?.to_string();
                self.apply(&engine, &target)
            }
            Action::Bypass => {
                if engine.current().as_deref() != Some(FLAT) {
                    return self.apply(&engine, FLAT);
                }
                let last = self.settings().sound.last_preset.clone();
                let back = last
                    .filter(|id| self.preset(id).is_some())
                    .or_else(|| self.favorites().into_iter().find(|id| id != FLAT))
                    .ok_or(Failure::NoFavorites)?;
                self.apply(&engine, &back)
            }
            Action::Detach => {
                engine.detach().map_err(Failure::from_io)?;
                Ok(None)
            }
        }
    }

    // ------------------------------------------------------------ власні пресети

    pub fn new_custom_id(&self) -> String {
        self.library().new_custom_id()
    }

    /// Вмикає пресет, якого може ще не бути в бібліотеці (чернетку редактора), — щоб
    /// чути зміни під час редагування. Останній пресет не запам'ятовує.
    pub fn preview(&self, preset: &Preset) -> Result<(), Failure> {
        let engine = self.engine().ok_or(Failure::NoEngine)?;
        engine.apply(preset).map_err(Failure::from_io)
    }

    /// Зберігає власний пресет на диск і в бібліотеку. Новий одразу стає обраним:
    /// для того його й створюють — щоб перемикатися на нього.
    pub fn save_preset(&self, preset: Preset) -> Result<(), Failure> {
        save_custom(&self.presets_dir, &preset).map_err(Failure::from_io)?;
        let id = preset.id.clone();
        let is_new = self.preset(&id).is_none();
        if !self.library.write().unwrap_or_else(|e| e.into_inner()).upsert(preset) {
            return Err(Failure::Unknown); // ідентифікатор вбудованого пресета
        }
        if is_new {
            self.update_settings(|s| {
                if !s.sound.is_favorite(&id) {
                    s.sound.favorites.push(id.clone());
                }
            });
        }
        log(&format!("preset saved: {id} (new={is_new})"));
        Ok(())
    }

    /// Видаляє власний пресет. Якщо він грав — вмикає «без обробки», щоб у конфігу
    /// не лишилося посилання на неіснуючий пресет.
    pub fn delete_preset(&self, id: &str) -> Result<(), Failure> {
        delete_custom(&self.presets_dir, id).map_err(Failure::from_io)?;
        self.library.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.update_settings(|s| {
            s.sound.favorites.retain(|f| f != id);
            if s.sound.last_preset.as_deref() == Some(id) {
                s.sound.last_preset = None;
            }
        });
        if let Some(engine) = self.engine() {
            if engine.current().as_deref() == Some(id) {
                let _ = self.perform(Action::Apply(FLAT.into()));
            }
        }
        log(&format!("preset deleted: {id}"));
        Ok(())
    }

    // ------------------------------------------------------------ фонова служба

    pub fn attach_bg(&self, handle: bg::Handle) {
        let _ = self.bg.set(handle);
    }

    /// Оновлює підказку значка в треї; `osd` — ще й показати результат на екрані.
    pub fn announce(&self, outcome: &Outcome, osd: bool) {
        let Some(bg) = self.bg.get() else { return };
        let text = match outcome {
            Ok(Some(id)) => self.name_of(id),
            Ok(None) => i18n::t("sound.off"),
            Err(failure) => i18n::t(failure.osd_key()),
        };
        if let Ok(active) = outcome {
            let tip = match active {
                Some(id) => format!("Opti · {}", self.name_of(id)),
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
            bg.show_osd(title, text);
        }
    }

    /// Реєструє глобальні комбінації згідно з налаштуваннями.
    pub fn register_hotkeys(&self) {
        let Some(bg) = self.bg.get() else { return };
        let sound = self.settings().sound.clone();
        let combos = [
            (HOTKEY_NEXT, &sound.hotkey_next),
            (HOTKEY_PREV, &sound.hotkey_prev),
            (HOTKEY_BYPASS, &sound.hotkey_bypass),
        ];
        let mut ok = [false; 3];
        for (slot, (id, text)) in combos.into_iter().enumerate() {
            bg.unregister_hotkey(id);
            if sound.hotkeys_enabled {
                if let Ok(combo) = hotkey::parse(text) {
                    ok[slot] = bg.register_hotkey(id, combo.modifiers, combo.vk);
                }
            }
        }
        log(&format!("hotkeys enabled={} registered(next, prev, bypass)={ok:?}", sound.hotkeys_enabled));
        *self.hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner()) = Some(ok);
    }

    /// Знімає всі комбінації — на час, поки користувач вводить нову.
    pub fn unregister_hotkeys(&self) {
        if let Some(bg) = self.bg.get() {
            for id in [HOTKEY_NEXT, HOTKEY_PREV, HOTKEY_BYPASS] {
                bg.unregister_hotkey(id);
            }
        }
    }

    /// Зберігає нову комбінацію для дії `slot` (0 — наступний, 1 — попередній, 2 — обхід).
    /// Повертає ключ перекладу причини, якщо комбінацію не прийнято.
    pub fn set_hotkey(&self, slot: usize, combo: &str) -> Result<(), &'static str> {
        let combo = combo.to_lowercase();
        let parsed = hotkey::parse(&combo).map_err(|_| "keys.err.invalid")?;
        let sound = self.settings().sound.clone();
        let others = [&sound.hotkey_next, &sound.hotkey_prev, &sound.hotkey_bypass];
        let clash = others.iter().enumerate().any(|(i, other)| {
            i != slot && hotkey::parse(other).is_ok_and(|o| (o.modifiers, o.vk) == (parsed.modifiers, parsed.vk))
        });
        if clash {
            return Err("keys.err.duplicate");
        }
        self.update_settings(|s| match slot {
            0 => s.sound.hotkey_next = combo,
            1 => s.sound.hotkey_prev = combo,
            _ => s.sound.hotkey_bypass = combo,
        });
        Ok(())
    }

    /// Чи вдалося зареєструвати комбінації (наступний, попередній, обхід).
    /// Поки реєстрацію не пробували, жодну не показуємо як зайняту.
    pub fn hotkeys_ok(&self) -> [bool; 3] {
        self.hotkeys_ok.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or([true; 3])
    }

    pub fn tray_menu(&self) -> Vec<MenuItem> {
        let current = self.engine().and_then(|e| e.current());
        let is = |id: &str| current.as_deref() == Some(id);
        let mut items: Vec<MenuItem> = self
            .favorites()
            .iter()
            .enumerate()
            .map(|(i, id)| MenuItem::new(MENU_FAVORITE + i as u32, self.name_of(id)).checked(is(id)))
            .collect();
        if !items.is_empty() {
            items.push(MenuItem::separator());
            items.push(MenuItem::new(MENU_NEXT, i18n::t("tray.next")));
            items.push(MenuItem::new(MENU_PREV, i18n::t("tray.prev")));
        }
        items.push(MenuItem::new(MENU_BYPASS, i18n::t("tray.bypass")).checked(is(FLAT)));
        items.push(MenuItem::separator());
        // Сцени: клік вмикає, повторний — повертає як було.
        let active = crate::play::active_scene();
        for (i, scene) in self.settings().scenes.iter().enumerate() {
            let label = format!("{} · {}", i18n::t("tray.scene"), crate::play::scene_name(scene));
            items.push(MenuItem::new(MENU_SCENE + i as u32, label).checked(active.as_deref() == Some(scene.id.as_str())));
        }
        items.push(MenuItem::separator());
        items.push(MenuItem::new(MENU_OPEN, i18n::t("tray.open")));
        items.push(MenuItem::new(MENU_QUIT, i18n::t("tray.quit")));
        items
    }
}
