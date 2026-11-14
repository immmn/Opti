//! Бібліотека пресетів: вбудовані (з `data/presets.json`) і власні (JSON-файли в теці користувача).

use super::apo;
use super::edit;
use super::filter::{auto_preamp, Filter};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Пресет «без обробки». Він же — режим обходу.
pub const FLAT: &str = "flat";

const BUILTIN_JSON: &str = include_str!("../../../../data/presets.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Music,
    Games,
    Voice,
    Fix,
    Custom,
}

impl Category {
    /// Ідентифікатор для фільтра в інтерфейсі та ключа перекладу `cat.<id>`.
    pub fn id(self) -> &'static str {
        match self {
            Category::Music => "music",
            Category::Games => "games",
            Category::Voice => "voice",
            Category::Fix => "fix",
            Category::Custom => "custom",
        }
    }
}

fn custom_category() -> Category {
    Category::Custom
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    #[serde(default = "custom_category")]
    pub category: Category,
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// Назва власного пресета. У вбудованих її немає — береться з перекладу.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desc: Option<String>,
    #[serde(skip)]
    pub builtin: bool,
}

impl Preset {
    /// Попереднє послаблення, яке не дає звуку перевантажитись.
    pub fn preamp(&self) -> f64 {
        auto_preamp(&self.filters)
    }

    pub fn name_key(&self) -> String {
        format!("preset.{}.name", self.id)
    }

    pub fn desc_key(&self) -> String {
        format!("preset.{}.desc", self.id)
    }

    /// Власний пресет із тексту у форматі Equalizer APO (так зберігають Peace та AutoEQ).
    pub fn from_apo(id: &str, name: &str, text: &str) -> Self {
        Preset {
            id: sanitize_id(id),
            category: Category::Custom,
            filters: sanitize_filters(apo::parse(text).filters),
            name: Some(name.to_string()),
            desc: None,
            builtin: false,
        }
    }
}

/// Відкидає фільтри з не-скінченними числами, решту вкладає в межі редактора.
fn sanitize_filters(filters: Vec<Filter>) -> Vec<Filter> {
    filters.into_iter().filter(|f| f.fc.is_finite() && f.gain.is_finite() && f.q.is_finite()).map(edit::clamp).collect()
}

/// Старі версії Opti називали пресет «Яскравий» як `music`.
pub fn canonical_id(id: &str) -> &str {
    match id {
        "music" => "vshape",
        other => other,
    }
}

/// Лишає в ідентифікаторі тільки безпечні для імені файлу символи.
pub fn sanitize_id(raw: &str) -> String {
    let id: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    if id.is_empty() {
        "preset".into()
    } else {
        id
    }
}

#[derive(Debug, Clone)]
pub struct Library {
    presets: Vec<Preset>,
}

impl Library {
    /// Лише вбудовані пресети.
    pub fn builtin() -> Self {
        let mut presets: Vec<Preset> =
            serde_json::from_str(BUILTIN_JSON).expect("data/presets.json вшито в програму й перевірено тестом");
        for p in &mut presets {
            p.builtin = true;
        }
        Library { presets }
    }

    /// Вбудовані плюс власні з теки `dir`. Зіпсований файл чи збіг імені з
    /// вбудованим пресетом не зупиняє програму — такий файл пропускається.
    pub fn with_custom(dir: &Path) -> Self {
        let mut lib = Self::builtin();
        let Ok(entries) = fs::read_dir(dir) else {
            return lib;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
            .collect();
        files.sort();
        for path in files {
            let Ok(text) = fs::read_to_string(&path) else { continue };
            let Ok(mut preset) = serde_json::from_str::<Preset>(&text) else { continue };
            preset.id = sanitize_id(&preset.id);
            preset.filters = sanitize_filters(preset.filters);
            preset.category = Category::Custom;
            preset.builtin = false;
            if lib.get(&preset.id).is_none() {
                lib.presets.push(preset);
            }
        }
        lib
    }

    pub fn all(&self) -> &[Preset] {
        &self.presets
    }

    pub fn get(&self, id: &str) -> Option<&Preset> {
        let id = canonical_id(id);
        self.presets.iter().find(|p| p.id == id)
    }

    /// Додає власний пресет або замінює власний з тим самим ідентифікатором.
    /// Вбудований пресет замінити не можна — тоді повертає `false`.
    pub fn upsert(&mut self, preset: Preset) -> bool {
        match self.presets.iter().position(|p| p.id == preset.id) {
            Some(i) if self.presets[i].builtin => false,
            Some(i) => {
                self.presets[i] = Preset { builtin: false, category: Category::Custom, ..preset };
                true
            }
            None => {
                self.presets.push(Preset { builtin: false, category: Category::Custom, ..preset });
                true
            }
        }
    }

    /// Прибирає власний пресет. Вбудовані не прибираються.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.presets.len();
        self.presets.retain(|p| p.builtin || p.id != id);
        self.presets.len() != before
    }

    /// Вільний ідентифікатор для нового власного пресета: `custom_1`, `custom_2`, …
    ///
    /// Не з назви: назва зазвичай кирилицею, а ідентифікатор іде в ім'я файла й у
    /// конфіг Equalizer APO, тож лишається латиницею.
    pub fn new_custom_id(&self) -> String {
        (1..).map(|n| format!("custom_{n}")).find(|id| self.get(id).is_none()).unwrap_or_else(|| "custom".into())
    }
}

/// Зберігає власний пресет у `dir/<id>.json`.
pub fn save_custom(dir: &Path, preset: &Preset) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", sanitize_id(&preset.id)));
    let text = serde_json::to_string_pretty(preset).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Видаляє файл власного пресета. Відсутній файл — не помилка.
pub fn delete_custom(dir: &Path, id: &str) -> io::Result<()> {
    match fs::remove_file(dir.join(format!("{}.json", sanitize_id(id)))) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Пресет із вмісту імпортованого файла: власний JSON Opti або текст Equalizer APO
/// (так зберігають AutoEQ і Peace). `None` — у файлі немає жодного зрозумілого фільтра.
pub fn import(id: &str, fallback_name: &str, text: &str) -> Option<Preset> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Ok(mut preset) = serde_json::from_str::<Preset>(text) {
        preset.id = id.to_string();
        preset.filters = sanitize_filters(preset.filters);
        preset.category = Category::Custom;
        preset.builtin = false;
        preset.name = preset.name.filter(|n| !n.trim().is_empty()).or_else(|| Some(fallback_name.to_string()));
        return (!preset.filters.is_empty()).then_some(preset);
    }
    let preset = Preset::from_apo(id, fallback_name, text);
    (!preset.filters.is_empty()).then_some(preset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Filter, FilterKind};
    use std::collections::HashSet;

    #[test]
    fn builtin_library_loads_with_unique_ids() {
        let lib = Library::builtin();
        let ids: HashSet<&str> = lib.all().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), lib.all().len());
        assert!(lib.all().len() >= 20);
        assert_eq!(lib.all()[0].id, FLAT);
        assert!(lib.all().iter().all(|p| p.builtin));
    }

    #[test]
    fn flat_preset_has_no_filters() {
        let lib = Library::builtin();
        assert!(lib.get(FLAT).expect("flat є завжди").filters.is_empty());
    }

    #[test]
    fn every_builtin_filter_is_within_sane_limits() {
        for preset in Library::builtin().all() {
            for f in &preset.filters {
                assert!((20.0..=20_000.0).contains(&f.fc), "{}: fc {}", preset.id, f.fc);
                assert!(f.gain.abs() <= 8.0, "{}: gain {}", preset.id, f.gain);
                assert!((0.3..=5.0).contains(&f.q), "{}: q {}", preset.id, f.q);
                if !f.has_gain() {
                    assert_eq!(f.gain, 0.0, "{}: зріз не має підсилення", preset.id);
                }
            }
        }
    }

    #[test]
    fn no_builtin_preset_needs_more_than_nine_db_of_preamp() {
        for preset in Library::builtin().all() {
            let preamp = preset.preamp();
            assert!((-9.0..=0.0).contains(&preamp), "{}: preamp {}", preset.id, preamp);
        }
    }

    #[test]
    fn ids_from_the_old_python_version_still_resolve() {
        let lib = Library::builtin();
        for old in ["flat", "steps", "voice", "bass", "music"] {
            assert!(lib.get(old).is_some(), "старий ідентифікатор {old}");
        }
        assert_eq!(lib.get("music").map(|p| p.id.as_str()), Some("vshape"));
    }

    #[test]
    fn sanitize_id_keeps_only_file_safe_characters() {
        assert_eq!(sanitize_id("  My Preset/№1 "), "my_preset__1");
        assert_eq!(sanitize_id(""), "preset");
    }

    #[test]
    fn custom_presets_are_saved_and_loaded_back() {
        let dir = std::env::temp_dir().join(format!("opti-lib-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mine = Preset {
            id: "mine".into(),
            category: Category::Custom,
            filters: vec![Filter::new(FilterKind::Peak, 1000.0, 2.0, 1.0)],
            name: Some("Мій".into()),
            desc: None,
            builtin: false,
        };
        save_custom(&dir, &mine).expect("запис у тимчасову теку");
        fs::write(dir.join("broken.json"), "{ not json").expect("запис");
        fs::write(dir.join("bass.json"), r#"{"id":"bass","filters":[]}"#).expect("запис");

        let lib = Library::with_custom(&dir);
        let loaded = lib.get("mine").expect("власний пресет завантажено");
        assert_eq!(loaded.name.as_deref(), Some("Мій"));
        assert_eq!(loaded.filters, mine.filters);
        assert!(!loaded.builtin);
        assert!(lib.get("bass").expect("вбудований лишився").builtin, "файл не підміняє вбудований пресет");
        assert_eq!(lib.all().len(), Library::builtin().all().len() + 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_is_built_from_equalizer_apo_text() {
        let p = Preset::from_apo("HD 600", "HD 600", "Preamp: -3 dB\nFilter 1: ON PK Fc 105 Hz Gain -2.5 dB Q 0.7\n");
        assert_eq!(p.id, "hd_600");
        assert_eq!(p.filters.len(), 1);
        assert_eq!(p.category, Category::Custom);
    }

    fn custom(id: &str, gain: f64) -> Preset {
        Preset {
            id: id.into(),
            category: Category::Custom,
            filters: vec![Filter::new(FilterKind::Peak, 1000.0, gain, 1.0)],
            name: Some(id.into()),
            desc: None,
            builtin: false,
        }
    }

    #[test]
    fn upsert_adds_then_replaces_a_custom_preset() {
        let mut lib = Library::builtin();
        let count = lib.all().len();
        assert!(lib.upsert(custom("custom_1", 2.0)));
        assert!(lib.upsert(custom("custom_1", -3.0)));
        assert_eq!(lib.all().len(), count + 1);
        assert_eq!(lib.get("custom_1").expect("є").filters[0].gain, -3.0);
    }

    #[test]
    fn builtin_presets_cannot_be_replaced_or_removed() {
        let mut lib = Library::builtin();
        assert!(!lib.upsert(custom("bass", 9.0)));
        assert!(!lib.remove("bass"));
        assert!(lib.get("bass").expect("є").builtin);
    }

    #[test]
    fn remove_drops_a_custom_preset() {
        let mut lib = Library::builtin();
        lib.upsert(custom("custom_1", 2.0));
        assert!(lib.remove("custom_1"));
        assert!(lib.get("custom_1").is_none());
        assert!(!lib.remove("custom_1"));
    }

    #[test]
    fn new_custom_id_skips_taken_ones() {
        let mut lib = Library::builtin();
        assert_eq!(lib.new_custom_id(), "custom_1");
        lib.upsert(custom("custom_1", 1.0));
        lib.upsert(custom("custom_2", 1.0));
        assert_eq!(lib.new_custom_id(), "custom_3");
    }

    #[test]
    fn deleting_a_custom_file_twice_is_fine() {
        let dir = std::env::temp_dir().join(format!("opti-lib-del-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        save_custom(&dir, &custom("custom_1", 1.0)).expect("запис");
        delete_custom(&dir, "custom_1").expect("видалення");
        delete_custom(&dir, "custom_1").expect("повторне видалення — не помилка");
        assert!(Library::with_custom(&dir).get("custom_1").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_reads_equalizer_apo_text() {
        let text = "\u{feff}Preamp: -6 dB\nFilter 1: ON PK Fc 105 Hz Gain -2.5 dB Q 0.7\n";
        let p = import("custom_4", "HD 600", text).expect("є фільтр");
        assert_eq!((p.id.as_str(), p.name.as_deref()), ("custom_4", Some("HD 600")));
        assert_eq!(p.filters.len(), 1);
    }

    #[test]
    fn import_reads_an_exported_opti_preset_and_keeps_its_name() {
        let json = serde_json::to_string(&custom("whatever", 2.0)).expect("json");
        let p = import("custom_9", "file name", &json).expect("є фільтр");
        assert_eq!(p.id, "custom_9");
        assert_eq!(p.name.as_deref(), Some("whatever"));
        assert!(!p.builtin);
    }

    #[test]
    fn import_rejects_nan_and_clamps_extremes() {
        let text = "Filter 1: ON PK Fc 1000 Hz Gain nan dB Q 1
Filter 2: ON PK Fc 500 Hz Gain 1e300 dB Q 1
";
        let p = import("custom_1", "x", text).expect("другий фільтр лишився");
        assert_eq!(p.filters.len(), 1);
        assert_eq!(p.filters[0].gain, edit::MAX_GAIN);
        assert!(import("custom_1", "x", "Filter 1: ON PK Fc 1000 Hz Gain nan dB Q 1
").is_none());
    }

    #[test]
    fn custom_json_presets_are_clamped_when_loaded() {
        let dir = std::env::temp_dir().join(format!("opti-lib-nan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        let json = r#"{"id":"c1","filters":[{"kind":"peak","fc":1000.0,"gain":1e300,"q":1.0}]}"#;
        fs::write(dir.join("c1.json"), json).expect("запис");
        let lib = Library::with_custom(&dir);
        let p = lib.get("c1").expect("пресет завантажено");
        assert_eq!(p.filters[0].gain, edit::MAX_GAIN);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_rejects_files_without_filters() {
        assert!(import("custom_1", "x", "just some text\n").is_none());
        assert!(import("custom_1", "x", "Preamp: -3 dB\n").is_none());
    }
}
