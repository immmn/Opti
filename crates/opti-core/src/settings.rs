//! Налаштування Opti 3 (`%LOCALAPPDATA%\Opti\v3\settings.json`).
//!
//! Файл окремий від `settings.json` Python-версії: та під час збереження викидає
//! невідомі їй ключі, тож спільний файл втрачав би нові налаштування.

use crate::audio::denoise::Level;
use crate::audio::FLAT;
use crate::fsutil::Load;
use crate::pclook::PcLook;
use crate::play::{scenes, AppRule, Scene};
use crate::system::tier::Tier;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    /// `dark`, `light` or `auto` (as in Windows, see `is_light`).
    pub theme: String,
    pub sound: SoundSettings,
    /// Позначені категорії очищення; `None` — типовий вибір.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clean_selected: Option<Vec<String>>,
    pub game: GameSettings,
    pub scenes: Vec<Scene>,
    /// Звук за програмами.
    pub auto: AutoSettings,
    /// Рівень анімацій; `None` — за рівнем комп'ютера (див. `effective_motion`).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient_motion")]
    pub motion: Option<Motion>,
    /// Заставка при запуску вікна.
    #[serde(deserialize_with = "lenient_splash")]
    pub splash: bool,
    /// "Always on top": the hotkey for the active window.
    pub pin: PinSettings,
    /// "Programs": winget ids the user chose not to update.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps_skip: Vec<String>,
    /// Colour theme id (see `themes::THEMES`); an unknown id is shown as the standard theme.
    #[serde(deserialize_with = "lenient_palette")]
    pub palette: String,
    #[serde(deserialize_with = "lenient_eye")]
    pub eye: String,
    /// The colours of the PC on the live Home; `None` — those of the eye (`pclook::of_eye`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pc_look: Option<PcLook>,
    /// The old menu switch (before `nav_mode`): the expanded menu instead of the icon rail. Read
    /// only to pick the mode of a settings file that has no `nav_mode` yet (see `Settings::nav`).
    #[serde(deserialize_with = "lenient_off")]
    pub nav_expanded: bool,
    /// How the section menu shows; `None` — chosen by `nav_expanded` (see `Settings::nav`).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient_nav_mode")]
    pub nav_mode: Option<NavMode>,
    /// Sort of each list page: page id → sort id. The page checks the id itself
    /// (`listview::sort_or_default`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "lenient_sorts")]
    pub sorts: BTreeMap<String, String>,
    /// The "Startup" page was left on its "Advanced" tab: it opens there next time.
    #[serde(skip_serializing_if = "std::ops::Not::not", deserialize_with = "lenient_off")]
    pub startup_extended: bool,
    /// Where the window was last time; `None` — Windows places it (the first start).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient_window")]
    pub window: Option<WindowPlace>,
}

/// The window's place: the top-left corner of its frame in physical pixels of the virtual screen,
/// the size in logical pixels (the same window on a monitor with another scale) as it is asked of
/// the window system, with a system caption (Opti's own title strip then takes that caption into
/// the window), and whether it was maximized (then the place is the one it returns to).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowPlace {
    /// A size a window can have: anything else came from a broken or edited file.
    pub fn usable(&self) -> bool {
        let fits = |v: f32| v.is_finite() && (100.0..=20_000.0).contains(&v);
        fits(self.width) && fits(self.height)
    }
}

/// A broken or unusable value is no place (Windows places the window), not an error of the whole
/// settings file.
fn lenient_window<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<WindowPlace>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value::<WindowPlace>(value).ok().filter(WindowPlace::usable))
}

/// A broken value is the standard theme, not an error of the whole settings file.
fn lenient_palette<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(value.as_str().map_or_else(|| "standard".to_string(), str::to_string))
}

pub const EYES: [&str; 7] = ["opti", "flower", "tide", "dawn", "eclipse", "wings", "shutter"];

fn lenient_eye<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(value.as_str().filter(|id| EYES.contains(id)).unwrap_or(EYES[0]).into())
}

/// A broken value is `false`, not an error of the whole settings file.
fn lenient_off<'de, D: serde::Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(value.as_bool().unwrap_or(false))
}

/// How the section menu shows (the user's wish, 25.11.2026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavMode {
    /// Icons; pointing at them expands the menu with names, which pushes the page aside.
    Hover,
    /// No menu on the window; a button in the title strip opens it over the page.
    Hidden,
    /// The menu with names always open.
    Open,
}

impl NavMode {
    pub const ALL: [NavMode; 3] = [NavMode::Hover, NavMode::Hidden, NavMode::Open];

    /// The id in `settings.json`, the window and the text keys.
    pub fn id(self) -> &'static str {
        match self {
            NavMode::Hover => "hover",
            NavMode::Hidden => "hidden",
            NavMode::Open => "open",
        }
    }

    pub fn from_id(id: &str) -> Option<NavMode> {
        NavMode::ALL.into_iter().find(|m| m.id() == id)
    }
}

/// An unknown value is `None` (the mode by `nav_expanded`), not an error of the whole settings file.
fn lenient_nav_mode<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<NavMode>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(value).ok())
}

impl Settings {
    /// The menu mode: the chosen one; without it the old switch's — expanded is "always open",
    /// the icon rail is "on hover" (it expanded on a click before).
    pub fn nav(&self) -> NavMode {
        self.nav_mode.unwrap_or(if self.nav_expanded { NavMode::Open } else { NavMode::Hover })
    }
}

/// A value that is not an object is an empty map; entries whose sort is not a string are dropped.
/// Either way the rest of the settings file survives.
fn lenient_sorts<'de, D: serde::Deserializer<'de>>(de: D) -> Result<BTreeMap<String, String>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    let entries = value.as_object().into_iter().flatten();
    Ok(entries.filter_map(|(page, sort)| Some((page.clone(), sort.as_str()?.to_string()))).collect())
}

/// "Always on top". On by default, `Ctrl+Alt+T`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinSettings {
    pub enabled: bool,
    pub hotkey: String,
}

impl Default for PinSettings {
    fn default() -> Self {
        PinSettings { enabled: true, hotkey: "ctrl+alt+t".into() }
    }
}

/// Рівень анімацій для всієї програми. Поки немає перемикача у вікні, міняється лише в `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Без анімації.
    Off,
    /// Лише переходи у відповідь на дію. The old "live" level reads as this one: the pages with live
    /// animation are gone.
    #[serde(alias = "live")]
    Transitions,
}

/// Невідоме значення (`"fast"`, `"Live"`) — це `None`, а не помилка всього файлу налаштувань.
fn lenient_motion<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<Motion>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(value).ok())
}

/// Зламане значення — типове (`true`), а не помилка всього файлу налаштувань.
fn lenient_splash<'de, D: serde::Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(value.as_bool().unwrap_or(true))
}

/// Чинний рівень: явно заданий; без нього — `Off` на рівні Lite чи коли анімації вимкнено у Windows
/// (`system_animates`), інакше `Transitions`.
pub fn effective_motion(setting: Option<Motion>, tier: Tier, system_animates: bool) -> Motion {
    setting.unwrap_or(match tier {
        Tier::Standard | Tier::Max if system_animates => Motion::Transitions,
        _ => Motion::Off,
    })
}

/// Whether the saved `theme` is light now; `system_light` (the mode of Windows apps) is asked only
/// for `auto`. Anything unknown is dark.
pub fn is_light(theme: &str, system_light: impl FnOnce() -> bool) -> bool {
    theme == "light" || (theme == "auto" && system_light())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSettings {
    pub enabled: bool,
    pub rules: Vec<AppRule>,
    /// Rules outrank scenes and game mode that have their own sound (see `PlayState::rules_paused`).
    #[serde(deserialize_with = "lenient_over_scenes")]
    pub over_scenes: bool,
}

impl Default for AutoSettings {
    fn default() -> Self {
        AutoSettings { enabled: true, rules: Vec::new(), over_scenes: false }
    }
}

/// A broken value is `false`, not an error of the whole settings file.
fn lenient_over_scenes<'de, D: serde::Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(value.as_bool().unwrap_or(false))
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
    /// Пристрої виводу зі своїм пресетом. Решта грає загальний.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<DeviceSound>,
    /// Мікрофон: один пресет на всі пристрої вводу.
    #[serde(skip_serializing_if = "MicSound::is_default")]
    pub mic: MicSound,
}

/// Звук мікрофона: що грає на вводі й чи ввімкнено шумоприглушення.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MicSound {
    /// Пресет мікрофона; `flat` — без обробки.
    pub preset: String,
    /// Останній справжній пресет — до нього повертає вимкнення обходу. `flat` не запам'ятовується.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_preset: Option<String>,
    #[serde(default)]
    pub denoise: Level,
}

impl Default for MicSound {
    fn default() -> Self {
        MicSound { preset: FLAT.to_string(), last_preset: None, denoise: Level::Off }
    }
}

impl MicSound {
    /// Типовий стан у файл не пишеться.
    pub fn is_default(&self) -> bool {
        *self == MicSound::default()
    }
}

/// Власний звук одного пристрою виводу: він не залежить ні від загального пресета,
/// ні від інших пристроїв.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceSound {
    /// Ідентифікатор кінцевої точки Windows: `{0.0.0.00000000}.{GUID}`.
    pub id: String,
    /// Назва на момент закріплення — щоб показати пристрій, якого зараз немає.
    #[serde(default)]
    pub name: String,
    /// Що грає на пристрої; `flat` — обхід.
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_preset: Option<String>,
}

impl DeviceSound {
    /// Вмикає пресет на цьому пристрої й запам'ятовує його для обходу та A/B.
    pub fn play(&mut self, preset: &str) {
        self.preset = preset.to_string();
        remember(&mut self.last_preset, &mut self.previous_preset, preset);
    }
}

/// Пам'ять перемикання: останній пресет і той, що грав перед ним (пара для A/B).
/// «Без обробки» не запам'ятовується: з нього повертає обхід.
fn remember(last: &mut Option<String>, previous: &mut Option<String>, id: &str) {
    if id == FLAT || last.as_deref() == Some(id) {
        return;
    }
    *previous = last.replace(id.to_string());
}

/// Прибирає видалений пресет із пам'яті перемикання.
fn forget(last: &mut Option<String>, previous: &mut Option<String>, id: &str) {
    if previous.as_deref() == Some(id) {
        *previous = None;
    }
    if last.as_deref() == Some(id) {
        *last = previous.take();
    }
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
            motion: None,
            splash: true,
            pin: PinSettings::default(),
            apps_skip: Vec::new(),
            palette: "standard".into(),
            eye: EYES[0].into(),
            pc_look: None,
            nav_expanded: false,
            nav_mode: None,
            sorts: BTreeMap::new(),
            startup_extended: false,
            window: None,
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
            devices: Vec::new(),
            mic: MicSound::default(),
        }
    }
}

impl Settings {
    /// Читає налаштування; відсутній або зіпсований файл дає типові значення.
    pub fn load(path: &Path) -> Self {
        Self::load_checked(path).unwrap_or_default()
    }

    /// `None` — файл є, але не прочитався (зайнятий чи зіпсований): тоді налаштування в пам'яті
    /// краще не підміняти типовими, бо наступне збереження стерло б дані користувача.
    pub fn load_checked(path: &Path) -> Option<Self> {
        match crate::fsutil::load_json(path) {
            Load::Ok(settings) => Some(settings),
            Load::Missing => Some(Self::default()),
            Load::Broken => None,
        }
    }

    /// Зберігає файл цілком або ніяк (тимчасовий файл + перейменування).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::fsutil::write_json(path, self)
    }

    /// Прибирає видалений пресет звідусіль: з обраних і пам'яті перемикання, зі сцен та
    /// ігрового режиму (там звук стає «не змінювати») і правила програм, що на нього вказували.
    pub fn forget_preset(&mut self, id: &str) {
        self.sound.forget(id);
        for scene in &mut self.scenes {
            if scene.sound.as_deref() == Some(id) {
                scene.sound = None;
            }
        }
        if self.game.sound.as_deref() == Some(id) {
            self.game.sound = None;
        }
        self.auto.rules.retain(|r| r.preset != id);
    }
}

impl SoundSettings {
    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|f| f == id)
    }

    /// Запам'ятовує щойно ввімкнений пресет; той, що грав перед ним, лишається
    /// для A/B-порівняння. «Без обробки» не запам'ятовується: з нього повертає обхід.
    pub fn remember(&mut self, id: &str) {
        remember(&mut self.last_preset, &mut self.previous_preset, id);
    }

    /// Прибирає видалений пресет з обраних і з пам'яті перемикання.
    pub fn forget(&mut self, id: &str) {
        self.favorites.retain(|f| f != id);
        forget(&mut self.last_preset, &mut self.previous_preset, id);
        for device in &mut self.devices {
            forget(&mut device.last_preset, &mut device.previous_preset, id);
            // Закріплення лишається, але грати видалений пресет пристрій не може.
            if device.preset == id {
                device.preset = FLAT.to_string();
            }
        }
        if self.mic.last_preset.as_deref() == Some(id) {
            self.mic.last_preset = None;
        }
        if self.mic.preset == id {
            self.mic.preset = FLAT.to_string();
        }
    }

    /// Закріплений пристрій за ідентифікатором (регістр літер неважливий).
    pub fn device(&self, id: &str) -> Option<&DeviceSound> {
        self.devices.iter().find(|d| d.id.eq_ignore_ascii_case(id))
    }

    pub fn device_mut(&mut self, id: &str) -> Option<&mut DeviceSound> {
        self.devices.iter_mut().find(|d| d.id.eq_ignore_ascii_case(id))
    }

    /// Закріплює пресет за пристроєм; для вже закріпленого — змінює пресет.
    pub fn pin(&mut self, id: &str, name: &str, preset: &str) {
        if self.device(id).is_none() {
            self.devices.push(DeviceSound {
                id: id.to_string(),
                name: name.to_string(),
                preset: preset.to_string(),
                last_preset: None,
                previous_preset: None,
            });
        }
        if let Some(device) = self.device_mut(id) {
            device.play(preset);
        }
    }

    /// Знімає закріплення: пристрій знову грає загальний пресет.
    pub fn unpin(&mut self, id: &str) {
        self.devices.retain(|d| !d.id.eq_ignore_ascii_case(id));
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
    fn broken_file_is_not_replaced_by_defaults_on_reload() {
        let path = temp_file("broken-reload");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, "{ \"sound\": ").expect("запис");
        assert_eq!(Settings::load_checked(&path), None);
        assert_eq!(Settings::load_checked(Path::new("Z:/no/such/settings.json")), Some(Settings::default()));
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn splash_defaults_on_and_survives_bad_value() {
        let s: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("читається");
        assert!(s.splash);
        let s: Settings = serde_json::from_str(r#"{ "theme": "light", "splash": "так" }"#).expect("читається");
        assert!(s.splash && s.theme == "light");
    }

    #[test]
    fn eye_round_trips_and_unknown_values_use_opti() {
        for json in [r#"{}"#, r#"{"eye":"future"}"#, r#"{"eye":5}"#] {
            let s: Settings = serde_json::from_str(json).expect("settings");
            assert_eq!(serde_json::to_value(s).expect("writes")["eye"], "opti");
        }
        let s: Settings = serde_json::from_str(r#"{"eye":"wings"}"#).expect("settings");
        let json = serde_json::to_string(&s).expect("writes");
        assert!(json.contains(r#""eye":"wings""#));
        assert_eq!(serde_json::from_str::<Settings>(&json).expect("reads"), s);
    }

    #[test]
    fn appearance_fields_are_lenient() {
        let s: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("reads");
        assert_eq!((s.palette.as_str(), s.nav_expanded), ("standard", false));
        let bad = r#"{ "theme": "light", "palette": 5, "nav_expanded": "yes", "startup_extended": 1 }"#;
        let s: Settings = serde_json::from_str(bad).expect("reads");
        assert_eq!((s.palette.as_str(), s.nav_expanded, s.theme.as_str()), ("standard", false, "light"));
        assert!(!s.startup_extended);
        // The basic tab is not written at all; the advanced one is.
        assert!(!serde_json::to_string(&Settings::default()).expect("writes").contains("startup_extended"));
        let advanced = Settings { startup_extended: true, ..Settings::default() };
        let json = serde_json::to_string(&advanced).expect("writes");
        assert!(serde_json::from_str::<Settings>(&json).expect("reads").startup_extended);
        let custom = Settings { palette: "glass".into(), nav_expanded: true, ..Settings::default() };
        let json = serde_json::to_string(&custom).expect("writes");
        assert!(json.contains(r#""palette":"glass""#), "{json}");
        assert_eq!(serde_json::from_str::<Settings>(&json).expect("reads"), custom);
    }

    #[test]
    fn the_menu_mode_comes_from_the_old_switch_until_one_is_chosen() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).expect("reads");
        assert_eq!(read(r#"{ "theme": "light" }"#).nav(), NavMode::Hover);
        assert_eq!(read(r#"{ "nav_expanded": true }"#).nav(), NavMode::Open);
        assert_eq!(read(r#"{ "nav_expanded": true, "nav_mode": "hidden" }"#).nav(), NavMode::Hidden);
        assert_eq!(read(r#"{ "nav_mode": "sideways" }"#).nav(), NavMode::Hover, "unknown value");
        let chosen = Settings { nav_mode: Some(NavMode::Hidden), ..Settings::default() };
        let json = serde_json::to_string(&chosen).expect("writes");
        assert!(json.contains(r#""nav_mode":"hidden""#), "{json}");
        assert_eq!(read(&json), chosen);
        assert!(!serde_json::to_string(&Settings::default()).expect("writes").contains("nav_mode"));
        for mode in NavMode::ALL {
            assert_eq!(NavMode::from_id(mode.id()), Some(mode));
        }
    }

    #[test]
    fn over_scenes_is_off_by_default_and_loads_leniently() {
        let read = |json: &str| serde_json::from_str::<Settings>(json).expect("reads");
        assert!(!read(r#"{ "theme": "light" }"#).auto.over_scenes);
        assert!(!read(r#"{ "auto": { "enabled": false } }"#).auto.over_scenes);
        let bad = read(
            r#"{ "theme": "light", "auto": { "enabled": false, "over_scenes": "yes",
                "rules": [ { "path": "a.exe", "preset": "bass" } ] } }"#,
        );
        assert!(!bad.auto.over_scenes);
        assert_eq!((bad.theme.as_str(), bad.auto.enabled, bad.auto.rules.len()), ("light", false, 1));
        let on = Settings { auto: AutoSettings { over_scenes: true, ..Default::default() }, ..Settings::default() };
        let json = serde_json::to_string(&on).expect("writes");
        assert!(json.contains(r#""over_scenes":true"#), "{json}");
        assert_eq!(read(&json), on);
    }

    #[test]
    fn sorts_round_trip_and_load_leniently() {
        let s: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("reads");
        assert!(s.sorts.is_empty());
        assert!(!serde_json::to_string(&s).expect("writes").contains("sorts"));
        let mut custom = Settings::default();
        custom.sorts.insert("procs".into(), "memory".into());
        custom.sorts.insert("startup".into(), "name".into());
        let json = serde_json::to_string(&custom).expect("writes");
        assert!(json.contains(r#""sorts":{"procs":"memory","startup":"name"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Settings>(&json).expect("reads"), custom);
        for bad in [r#""name""#, "5", "[]", "null"] {
            let json = format!(r#"{{ "theme": "light", "sorts": {bad}, "palette": "glass" }}"#);
            let s: Settings = serde_json::from_str(&json).expect("reads");
            assert!(s.sorts.is_empty(), "{bad}");
            assert_eq!((s.theme.as_str(), s.palette.as_str()), ("light", "glass"), "{bad}");
        }
        let mixed = r#"{ "sorts": { "procs": "memory", "startup": 3, "links": null }, "theme": "light" }"#;
        let s: Settings = serde_json::from_str(mixed).expect("reads");
        assert_eq!(s.sorts.into_iter().collect::<Vec<_>>(), [("procs".to_string(), "memory".to_string())]);
        assert_eq!(s.theme, "light");
    }

    #[test]
    fn motion_defaults_to_tier() {
        assert_eq!(effective_motion(None, Tier::Lite, true), Motion::Off);
        assert_eq!(effective_motion(None, Tier::Standard, true), Motion::Transitions);
        assert_eq!(effective_motion(None, Tier::Max, true), Motion::Transitions);
        assert_eq!(effective_motion(None, Tier::Max, false), Motion::Off, "animations are off in Windows");
        assert_eq!(effective_motion(Some(Motion::Transitions), Tier::Lite, false), Motion::Transitions);
        assert_eq!(effective_motion(Some(Motion::Off), Tier::Max, true), Motion::Off);
    }

    #[test]
    fn windows_is_asked_only_for_the_auto_theme() {
        assert!(is_light("light", || unreachable!()));
        assert!(!is_light("dark", || unreachable!()));
        assert!(!is_light("purple", || unreachable!()));
        assert!(is_light("auto", || true));
        assert!(!is_light("auto", || false));
    }

    #[test]
    fn settings_without_motion_still_load() {
        let settings: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("читається");
        assert_eq!(settings.motion, None);
        assert!(!serde_json::to_string(&settings).expect("запис").contains("motion"));
        for bad in [r#""fast""#, r#""Live""#, "3", "null"] {
            let json = format!(r#"{{ "theme": "light", "motion": {bad} }}"#);
            let loaded: Settings = serde_json::from_str(&json).expect("файл читається");
            assert_eq!((loaded.motion, loaded.theme.as_str()), (None, "light"), "{bad}");
        }
        let off = Settings { motion: Some(Motion::Off), ..Settings::default() };
        let json = serde_json::to_string(&off).expect("запис");
        assert!(json.contains(r#""motion":"off""#), "{json}");
        assert_eq!(serde_json::from_str::<Settings>(&json).expect("читається").motion, Some(Motion::Off));
        // The level the settings of older versions may still hold.
        let old: Settings = serde_json::from_str(r#"{ "motion": "live" }"#).expect("читається");
        assert_eq!(old.motion, Some(Motion::Transitions));
    }

    #[test]
    fn window_place_round_trips_and_a_broken_one_is_dropped() {
        assert_eq!(Settings::default().window, None);
        assert!(!serde_json::to_string(&Settings::default()).expect("json").contains("window"));
        let place = WindowPlace { x: -1200, y: 40, width: 1180.0, height: 760.0, maximized: true };
        let saved = Settings { window: Some(place), ..Settings::default() };
        let json = serde_json::to_string(&saved).expect("json");
        assert_eq!(serde_json::from_str::<Settings>(&json).expect("reads").window, Some(place));
        // An older place without `maximized` is a normal window.
        let old = r#"{ "window": { "x": 10, "y": 20, "width": 1000, "height": 700 }, "theme": "light" }"#;
        let s: Settings = serde_json::from_str(old).expect("reads");
        assert_eq!(s.window, Some(WindowPlace { x: 10, y: 20, width: 1000.0, height: 700.0, maximized: false }));
        for bad in [
            "3",
            r#""x""#,
            "null",
            r#"{ "x": 1 }"#,
            r#"{ "x": 1, "y": 2, "width": 0, "height": 700 }"#,
            r#"{ "x": 1, "y": 2, "width": 1000, "height": 1e9 }"#,
        ] {
            let json = format!(r#"{{ "window": {bad}, "theme": "light" }}"#);
            let s: Settings = serde_json::from_str(&json).expect("the rest survives");
            assert_eq!((s.window, s.theme.as_str()), (None, "light"), "{bad}");
        }
    }

    #[test]
    fn pin_settings_default_on_and_survive_missing_key() {
        let settings: Settings = serde_json::from_str(r#"{ "theme": "light" }"#).expect("читається");
        assert_eq!(settings.pin, PinSettings { enabled: true, hotkey: "ctrl+alt+t".into() });
        let partial: Settings = serde_json::from_str(r#"{ "pin": { "enabled": false } }"#).expect("reads");
        assert_eq!(partial.pin, PinSettings { enabled: false, hotkey: "ctrl+alt+t".into() });
    }

    #[test]
    fn default_pin_hotkey_is_valid_and_not_a_sound_one() {
        let pin = PinSettings::default().hotkey;
        crate::hotkey::parse(&pin).expect("default combination is valid");
        let s = SoundSettings::default();
        for other in [&s.hotkey_next, &s.hotkey_prev, &s.hotkey_bypass, &s.hotkey_compare] {
            assert!(!crate::hotkey::same(other, &pin), "{other}");
        }
        for scene in crate::play::scenes::defaults() {
            assert!(scene.hotkey.as_deref().is_none_or(|h| !crate::hotkey::same(h, &pin)), "{}", scene.id);
        }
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

    #[test]
    fn old_settings_without_mic_load_with_flat() {
        let path = temp_file("nomic");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, r#"{"sound":{"osd":false}}"#).expect("запис");
        let settings = Settings::load(&path);
        assert_eq!((settings.sound.mic.preset.as_str(), settings.sound.mic.denoise), (FLAT, Level::Off));
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn default_mic_is_not_written() {
        let json = serde_json::to_string(&Settings::default()).expect("json");
        assert!(!json.contains("\"mic\""), "{json}");
        let mut settings = Settings::default();
        settings.sound.mic.denoise = Level::Light;
        assert!(serde_json::to_string(&settings).expect("json").contains("\"mic\""));
    }

    #[test]
    fn forgetting_a_preset_resets_the_mic() {
        let mut settings = Settings::default();
        settings.sound.mic.preset = "custom_3".into();
        settings.sound.mic.last_preset = Some("custom_3".into());
        settings.forget_preset("custom_3");
        assert_eq!((settings.sound.mic.preset.as_str(), settings.sound.mic.last_preset.clone()), (FLAT, None));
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

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";
    const SPEAKERS: &str = "{0.0.0.00000000}.{3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}";

    fn pinned(pairs: &[(&str, &str)]) -> SoundSettings {
        let mut s = SoundSettings::default();
        for (device, preset) in pairs {
            s.pin(device, "Пристрій", preset);
        }
        s
    }

    #[test]
    fn settings_file_from_before_devices_has_none_pinned() {
        let path = temp_file("no-devices");
        fs::create_dir_all(path.parent().expect("тека")).expect("тека");
        fs::write(&path, r#"{"sound":{"favorites":["bass"],"last_preset":"bass"}}"#).expect("запис");
        assert!(Settings::load(&path).sound.devices.is_empty());
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn settings_without_pinned_devices_do_not_write_the_field() {
        let text = serde_json::to_string(&Settings::default()).expect("серіалізація");
        assert!(!text.contains("devices"), "{text}");
    }

    #[test]
    fn pinned_devices_survive_a_save_and_load() {
        let path = temp_file("devices");
        let mut settings = Settings::default();
        settings.sound.pin(HEADPHONES, "Навушники", "voice");
        settings.sound.device_mut(HEADPHONES).expect("закріплено").play("bass");
        settings.save(&path).expect("запис");
        assert_eq!(Settings::load(&path), settings);
        let _ = fs::remove_dir_all(path.parent().expect("тека"));
    }

    #[test]
    fn pinned_device_plays_its_preset() {
        let s = pinned(&[(HEADPHONES, "voice")]);
        assert_eq!(s.device(HEADPHONES).map(|d| d.preset.as_str()), Some("voice"));
    }

    #[test]
    fn pinned_device_keeps_the_name_it_had() {
        let mut s = SoundSettings::default();
        s.pin(HEADPHONES, "Навушники (USB Audio)", "voice");
        assert_eq!(s.device(HEADPHONES).map(|d| d.name.as_str()), Some("Навушники (USB Audio)"));
    }

    #[test]
    fn pinning_a_device_again_changes_its_preset_instead_of_adding_a_copy() {
        let s = pinned(&[(HEADPHONES, "voice"), (HEADPHONES, "bass")]);
        assert_eq!(s.devices.iter().map(|d| d.preset.as_str()).collect::<Vec<_>>(), vec!["bass"]);
    }

    #[test]
    fn device_is_found_whatever_the_letter_case_of_its_id() {
        let s = pinned(&[(HEADPHONES, "voice")]);
        assert!(s.device(&HEADPHONES.to_uppercase()).is_some());
    }

    #[test]
    fn unpinned_device_is_gone() {
        let mut s = pinned(&[(HEADPHONES, "voice"), (SPEAKERS, "bass")]);
        s.unpin(HEADPHONES);
        assert_eq!(s.devices.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), vec![SPEAKERS]);
    }

    #[test]
    fn device_remembers_its_own_pair_for_comparison() {
        let mut s = pinned(&[(HEADPHONES, "voice")]);
        s.device_mut(HEADPHONES).expect("закріплено").play("bass");
        let d = s.device(HEADPHONES).expect("закріплено");
        assert_eq!(
            (d.preset.as_str(), d.last_preset.as_deref(), d.previous_preset.as_deref()),
            ("bass", Some("bass"), Some("voice"))
        );
    }

    #[test]
    fn bypass_on_a_device_keeps_the_preset_to_return_to() {
        let mut s = pinned(&[(HEADPHONES, "voice")]);
        s.device_mut(HEADPHONES).expect("закріплено").play(FLAT);
        let d = s.device(HEADPHONES).expect("закріплено");
        assert_eq!((d.preset.as_str(), d.last_preset.as_deref()), (FLAT, Some("voice")));
    }

    #[test]
    fn playing_on_a_device_does_not_touch_the_general_memory() {
        let mut s = heard(&["rock", "jazz"]);
        s.pin(HEADPHONES, "Навушники", "voice");
        s.device_mut(HEADPHONES).expect("закріплено").play("bass");
        assert_eq!((s.last_preset.as_deref(), s.previous_preset.as_deref()), (Some("jazz"), Some("rock")));
    }

    #[test]
    fn playing_on_one_device_does_not_touch_another() {
        let mut s = pinned(&[(HEADPHONES, "voice"), (SPEAKERS, "rock")]);
        let before = s.device(SPEAKERS).cloned();
        s.device_mut(HEADPHONES).expect("закріплено").play("bass");
        assert_eq!(s.device(SPEAKERS).cloned(), before);
    }

    #[test]
    fn device_playing_a_deleted_preset_falls_back_to_flat() {
        let mut s = pinned(&[(HEADPHONES, "voice")]);
        s.forget("voice");
        let d = s.device(HEADPHONES).expect("закріплення лишається");
        assert_eq!((d.preset.as_str(), d.last_preset.as_deref()), (FLAT, None));
    }

    #[test]
    fn deleted_preset_leaves_the_compare_pair_of_a_device() {
        let mut s = pinned(&[(HEADPHONES, "voice")]);
        s.device_mut(HEADPHONES).expect("закріплено").play("bass");
        s.forget("voice");
        let d = s.device(HEADPHONES).expect("закріплено");
        assert_eq!((d.preset.as_str(), d.previous_preset.as_deref()), ("bass", None));
    }

    #[test]
    fn toggling_a_favorite_adds_then_removes_it() {
        let mut s = SoundSettings::default();
        assert!(s.toggle_favorite("rock"));
        assert!(s.is_favorite("rock"));
        assert!(!s.toggle_favorite("rock"));
        assert!(!s.is_favorite("rock"));
    }

    #[test]
    fn forgetting_a_preset_clears_scenes_game_and_rules() {
        use crate::play::{AppRule, Scene};
        let scene = |id: &str, sound: &str| Scene {
            id: id.into(),
            name: None,
            sound: Some(sound.into()),
            power: Default::default(),
            apps: Vec::new(),
            hotkey: None,
        };
        let rule =
            |path: &str, preset: &str| AppRule { path: path.into(), preset: preset.into(), when: Default::default() };
        let mut s = Settings {
            scenes: vec![scene("a", "bass"), scene("b", "rock")],
            auto: AutoSettings { rules: vec![rule("a.exe", "bass"), rule("b.exe", "rock")], ..Default::default() },
            ..Default::default()
        };
        s.game.sound = Some("bass".into());
        s.forget_preset("bass");
        assert_eq!(s.scenes[0].sound, None);
        assert_eq!(s.scenes[1].sound.as_deref(), Some("rock"));
        assert_eq!(s.game.sound, None);
        assert_eq!(s.auto.rules.len(), 1);
        assert_eq!(s.auto.rules[0].preset, "rock");
    }
}
