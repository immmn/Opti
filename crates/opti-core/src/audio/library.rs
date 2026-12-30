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
    Mic,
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
            Category::Mic => "mic",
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
    /// Підсилення в дБ (−20…+20), додається до `Preamp`. Потрібне мікрофонним пресетам.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gain: f64,
    #[serde(skip)]
    pub builtin: bool,
    /// Файл, з якого взято власний пресет: правка й видалення діють саме на нього.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl Preset {
    /// Рядок `Preamp`: послаблення, що не дає звуку перевантажитись, плюс підсилення пресета.
    pub fn preamp(&self) -> f64 {
        auto_preamp(&self.filters) + self.gain
    }

    pub fn name_key(&self) -> String {
        format!("preset.{}.name", self.id)
    }

    pub fn desc_key(&self) -> String {
        format!("preset.{}.desc", self.id)
    }

    /// Власний пресет із тексту у форматі Equalizer APO (так зберігають Peace та AutoEQ).
    pub fn from_apo(id: &str, name: &str, text: &str) -> Result<Self, &'static str> {
        Self::from_apo_counted(id, name, text).map(|(preset, _)| preset)
    }

    /// Те саме, плюс скільки фільтрів з тексту не потрапило в пресет.
    pub fn from_apo_counted(id: &str, name: &str, text: &str) -> Result<(Self, usize), &'static str> {
        let parsed = apo::parse(text);
        if parsed.per_channel {
            return Err("edit.import_channels");
        }
        if parsed.per_device {
            return Err("edit.import_devices");
        }
        let parsed_count = parsed.filters.len();
        let filters = sanitize_filters(parsed.filters)?;
        let skipped = parsed.skipped + parsed_count - filters.len();
        let gain = parsed.preamp.map_or(0.0, |db| edit::clamp_volume(db - auto_preamp(&filters)));
        let preset = Preset {
            id: sanitize_id(id),
            category: Category::Custom,
            filters,
            name: Some(name.to_string()),
            desc: None,
            gain,
            builtin: false,
            file: None,
        };
        Ok((preset, skipped))
    }
}

/// Відкидає фільтри з не-скінченними числами, решту вкладає в межі редактора.
fn sanitize_filters(filters: Vec<Filter>) -> Result<Vec<Filter>, &'static str> {
    if filters.len() > edit::MAX_FILTERS {
        return Err("edit.import_limit");
    }
    Ok(filters
        .into_iter()
        .filter(|f| f.fc.is_finite() && f.gain.is_finite() && f.q.is_finite())
        .map(edit::clamp)
        .collect())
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
        Self::with_custom_report(dir, |_| {})
    }

    pub fn with_custom_report(dir: &Path, oversized: impl FnMut(&Path)) -> Self {
        let mut lib = Self::builtin();
        custom_presets(dir, oversized).into_iter().for_each(|preset| lib.add_missing(preset));
        lib
    }

    fn add_missing(&mut self, preset: Preset) {
        if self.get(&preset.id).is_none() {
            self.presets.push(preset);
        }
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
    pub fn new_custom_id(&self, dir: &Path) -> String {
        (1..)
            .map(|n| format!("custom_{n}"))
            .find(|id| self.get(id).is_none() && !dir.join(format!("{id}.json")).exists())
            .unwrap_or_else(|| "custom".into())
    }
}

/// Власні пресети з теки. З кількох файлів одного пресета діє перший.
fn custom_presets(dir: &Path, mut oversized: impl FnMut(&Path)) -> Vec<Preset> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
        .collect();
    files.sort();
    let (mut presets, mut copies) = (Vec::new(), Vec::new());
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let Ok(mut preset) = serde_json::from_str::<Preset>(&text) else { continue };
        preset.id = sanitize_id(&preset.id);
        let Ok(filters) = sanitize_filters(preset.filters) else {
            oversized(&path);
            continue;
        };
        preset.filters = filters;
        preset.gain = edit::clamp_volume(preset.gain);
        preset.category = Category::Custom;
        preset.builtin = false;
        // Правки пишуться в `<id>.json`, тож копія з іншим іменем («custom_1 - Copy.json»)
        // не має стати на місце свіжішого файла.
        let own = path.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case(&preset.id));
        preset.file = Some(path);
        if own {
            presets.push(preset);
        } else {
            copies.push(preset);
        }
    }
    presets.append(&mut copies);
    presets
}

/// Файл нового власного пресета.
pub fn own_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{}.json", sanitize_id(id)))
}

/// Зберігає власний пресет: новий — у `dir/<id>.json`, наявний — у файл, з якого його взято
/// (`Preset::file`). Зайнятий файл — помилка, а не привід узяти іншу копію пресета.
pub fn save_custom(dir: &Path, preset: &Preset, is_new: bool) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    if is_new {
        use std::io::Write;
        let path = own_file(dir, &preset.id);
        let text = serde_json::to_string_pretty(preset).map_err(io::Error::other)?;
        let mut file = fs::File::create_new(&path)?;
        if let Err(error) = file.write_all(text.as_bytes()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    } else {
        let path = preset.file.clone().unwrap_or_else(|| own_file(dir, &preset.id));
        crate::fsutil::write_json(&path, preset)?;
        Ok(path)
    }
}

/// Видаляє файл власного пресета. Відсутній файл — не помилка.
pub fn delete_custom(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Пресет із вмісту імпортованого файла: власний JSON Opti або текст Equalizer APO
/// (так зберігають AutoEQ і Peace). У разі помилки повертає ключ перекладу.
pub fn import(id: &str, fallback_name: &str, text: &str) -> Result<Preset, &'static str> {
    import_counted(id, fallback_name, text).map(|(preset, _)| preset)
}

/// Те саме, плюс скільки фільтрів файла пропущено (зіпсовані рядки APO).
pub fn import_counted(id: &str, fallback_name: &str, text: &str) -> Result<(Preset, usize), &'static str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (preset, skipped) = if let Ok(mut preset) = serde_json::from_str::<Preset>(text) {
        preset.id = id.to_string();
        preset.filters = sanitize_filters(preset.filters)?;
        preset.gain = edit::clamp_volume(preset.gain);
        preset.category = Category::Custom;
        preset.builtin = false;
        preset.name = preset.name.filter(|n| !n.trim().is_empty()).or_else(|| Some(fallback_name.to_string()));
        (preset, 0)
    } else {
        Preset::from_apo_counted(id, fallback_name, text)?
    };
    (!preset.filters.is_empty()).then_some((preset, skipped)).ok_or("edit.import_empty")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{filter::log_grid, Filter, FilterKind, Response};

    #[test]
    fn builtin_ids_and_categories_stay_in_order() {
        use Category::{Fix, Games, Mic, Music, Voice};

        // На ці ідентифікатори посилаються налаштування, обране, сцени й правила.
        let expected = [
            ("flat", Music),
            ("balanced", Music),
            ("bass", Music),
            ("deep_bass", Music),
            ("vshape", Music),
            ("vocal", Music),
            ("warm", Music),
            ("detail", Music),
            ("rock", Music),
            ("electronic", Music),
            ("hiphop", Music),
            ("acoustic", Music),
            ("quiet", Music),
            ("steps", Games),
            ("immersive", Games),
            ("voice", Voice),
            ("movie", Voice),
            ("calls", Voice),
            ("night", Voice),
            ("laptop", Fix),
            ("soft_highs", Fix),
            ("mic_clean", Mic),
            ("mic_rumble", Mic),
            ("mic_hum", Mic),
            ("mic_calls", Mic),
            ("mic_radio", Mic),
            ("mic_quiet", Mic),
            ("mic_headset", Mic),
        ];
        let lib = Library::builtin();
        let found: Vec<_> = lib.all().iter().map(|p| (p.id.as_str(), p.category)).collect();
        assert_eq!(found, expected);
        assert!(lib.all().iter().all(|p| p.builtin));
        assert_eq!(Mic.id(), "mic");
    }

    #[test]
    fn builtin_response_after_preamp_stays_below_zero_db() {
        for preset in Library::builtin().all() {
            let response = Response::new(&preset.filters);
            let preamp = preset.preamp() - preset.gain;
            // Густіша сітка виявить пік, який пропустив auto_preamp.
            for hz in log_grid(20.0, 20_000.0, 8192) {
                let db = response.db(hz) + preamp;
                assert!(db <= 0.001, "{}: {db:.5} дБ на {hz:.2} Гц", preset.id);
            }
        }
    }

    #[test]
    fn builtin_curves_are_distinct_after_level_alignment() {
        // До оновлення найближча пара відрізнялася на 0,35 дБ RMS.
        // Ці межі ми обрали для захисту від копій. Вони не визначають поріг чутності.
        let lib = Library::builtin();
        for (mic, minimum) in [(false, 0.6), (true, 1.0)] {
            let mut curves = Vec::new();
            for preset in lib.all().iter().filter(|p| (p.category == Category::Mic) == mic) {
                let response = Response::new(&preset.filters);
                let mut curve: Vec<_> = log_grid(30.0, 16_000.0, 4096).map(|hz| response.db(hz)).collect();
                let mean = curve.iter().sum::<f64>() / curve.len() as f64;
                for db in &mut curve {
                    *db -= mean;
                }
                curves.push((&preset.id, curve));
            }
            for (i, (id, a)) in curves.iter().enumerate() {
                for (other, b) in &curves[i + 1..] {
                    let sum = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>();
                    let rms = (sum / a.len() as f64).sqrt();
                    assert!(rms >= minimum, "{id} і {other}: {rms:.3} дБ RMS, мінімум {minimum} дБ");
                }
            }
        }
    }

    #[test]
    fn gain_is_added_to_auto_preamp() {
        let lib = Library::builtin();
        assert_eq!(lib.get("mic_quiet").expect("є").preamp(), 9.0);
        let boosted = Preset { gain: 2.0, ..custom("c", 6.0) };
        assert_eq!(boosted.preamp(), -4.0);
    }

    #[test]
    fn broken_gain_is_sanitized() {
        let dir = std::env::temp_dir().join(format!("opti-lib-gain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("тека");
        // 1e400 serde_json відхиляє ще на читанні числа: такий файл пропускається, як зіпсований.
        fs::write(dir.join("a.json"), r#"{"id":"a","gain":1e400}"#).expect("запис");
        fs::write(dir.join("b.json"), r#"{"id":"b","gain":50}"#).expect("запис");
        let lib = Library::with_custom(&dir);
        assert!(lib.get("a").is_none());
        assert_eq!(lib.get("b").expect("є").gain, edit::MAX_VOLUME);
        let imported =
            import("custom_1", "x", r#"{"id":"z","gain":-50,"filters":[{"kind":"peak","fc":1000,"gain":1,"q":1}]}"#)
                .expect("є фільтр");
        assert_eq!(imported.gain, -edit::MAX_VOLUME);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zero_gain_is_not_written() {
        let json = serde_json::to_string(&custom("c", 1.0)).expect("json");
        let top: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert!(top.get("gain").is_none(), "{json}");
        let loud = serde_json::to_value(Preset { gain: 3.0, ..custom("c", 1.0) }).expect("json");
        assert_eq!(loud["gain"], 3.0);
    }

    #[test]
    fn flat_preset_has_no_filters() {
        let lib = Library::builtin();
        assert!(lib.get(FLAT).expect("flat є завжди").filters.is_empty());
    }

    #[test]
    fn every_builtin_filter_is_within_sane_limits() {
        for preset in Library::builtin().all() {
            // Мікрофонним пресетам потрібні вузькі глибокі провали (гул) і підсилення.
            let (max_gain, max_q) = if preset.category == Category::Mic { (12.0, 10.0) } else { (8.0, 5.0) };
            for f in &preset.filters {
                assert!((20.0..=20_000.0).contains(&f.fc), "{}: fc {}", preset.id, f.fc);
                assert!(f.gain.abs() <= max_gain, "{}: gain {}", preset.id, f.gain);
                assert!((0.3..=max_q).contains(&f.q), "{}: q {}", preset.id, f.q);
                if !f.has_gain() {
                    assert_eq!(f.gain, 0.0, "{}: зріз не має підсилення", preset.id);
                }
            }
        }
    }

    #[test]
    fn no_builtin_preset_needs_more_than_six_db_of_preamp() {
        for preset in Library::builtin().all() {
            let preamp = preset.preamp();
            // Підсилення мікрофона (`gain`) свідомо додається зверху.
            let range = if preset.gain > 0.0 { -6.0..=preset.gain } else { -6.0..=0.0 };
            assert!(range.contains(&preamp), "{}: preamp {}", preset.id, preamp);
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
            gain: 0.0,
            builtin: false,
            file: None,
        };
        save_custom(&dir, &mine, true).expect("запис у тимчасову теку");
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
        let p = Preset::from_apo("HD 600", "HD 600", "Preamp: -3 dB\nFilter 1: ON PK Fc 105 Hz Gain -2.5 dB Q 0.7\n")
            .expect("пресет");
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
            gain: 0.0,
            builtin: false,
            file: None,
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
        let dir = crate::testutil::TempDir::new("opti-custom-id");
        assert_eq!(lib.new_custom_id(dir.path()), "custom_1");
        lib.upsert(custom("custom_1", 1.0));
        lib.upsert(custom("custom_2", 1.0));
        assert_eq!(lib.new_custom_id(dir.path()), "custom_3");
    }

    #[test]
    fn deleting_a_custom_file_twice_is_fine() {
        let dir = std::env::temp_dir().join(format!("opti-lib-del-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = save_custom(&dir, &custom("custom_1", 1.0), true).expect("запис");
        delete_custom(&file).expect("видалення");
        delete_custom(&file).expect("повторне видалення — не помилка");
        assert!(Library::with_custom(&dir).get("custom_1").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_recovers_gain_from_the_exported_preamp() {
        let p = Preset { gain: 6.0, ..custom("x", 4.0) };
        let imported = import("x", "x", &apo::render_export(&p, "x")).expect("пресет");
        assert_eq!(imported.gain, 6.0);
        assert_eq!(imported.preamp(), 2.0);
    }

    #[test]
    fn import_clamps_gain_only_for_finite_preamp() {
        for (header, gain) in [("", 0.0), ("Preamp: NaN", 0.0), ("Preamp: 99", 20.0), ("Preamp: -99", -20.0)] {
            let text = format!("{header}\nFilter 1: ON PK Fc 1000 Hz Gain 6 dB Q 1\n");
            assert_eq!(import("x", "x", &text).expect("пресет").gain, gain);
        }
    }

    fn many_filters(count: usize) -> Preset {
        Preset {
            filters: vec![Filter::new(FilterKind::Peak, 1000.0, 1.0, 1.0); count],
            ..custom(&format!("p{count}"), 0.0)
        }
    }

    #[test]
    fn import_limits_both_json_and_apo_to_twenty_filters() {
        for count in [20, 21] {
            let p = many_filters(count);
            for text in [serde_json::to_string(&p).expect("json"), apo::render_export(&p, "x")] {
                assert_eq!(import("x", "x", &text).err(), (count == 21).then_some("edit.import_limit"));
            }
        }
    }

    #[test]
    fn library_skips_oversized_presets_and_preserves_the_file() {
        let dir = std::env::temp_dir().join(format!("opti-lib-limit-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("тека");
        let original = serde_json::to_string(&many_filters(21)).expect("json");
        fs::write(dir.join("p21.json"), &original).expect("запис");
        save_custom(&dir, &many_filters(20), false).expect("запис");
        let mut skipped = Vec::new();
        let lib = Library::with_custom_report(&dir, |path| skipped.push(path.to_owned()));
        assert_eq!(skipped, [dir.join("p21.json")]);
        assert!(lib.get("p20").is_some());
        assert!(lib.get("p21").is_none());
        assert_eq!(fs::read_to_string(dir.join("p21.json")).expect("файл"), original);
        fs::remove_dir_all(dir).expect("прибирання");
    }

    #[test]
    fn a_copied_file_does_not_replace_the_edited_preset() {
        let dir = crate::testutil::TempDir::new("opti-lib-copy");
        save_custom(dir.path(), &custom("custom_1", 1.0), true).expect("запис");
        fs::copy(dir.path().join("custom_1.json"), dir.path().join("custom_1 - Copy.json")).expect("копія");
        save_custom(dir.path(), &custom("custom_1", 5.0), false).expect("правка");
        let lib = Library::with_custom(dir.path());
        assert_eq!(lib.get("custom_1").expect("є").filters[0].gain, 5.0);
        // Файл з іншим іменем, але вільним ідентифікатором, вантажиться й далі.
        fs::remove_file(dir.path().join("custom_1.json")).expect("видалення");
        assert_eq!(Library::with_custom(dir.path()).get("custom_1").expect("є").filters[0].gain, 1.0);
    }

    /// Тека, де `custom_1.json` зіпсований, а пресет узято з копії з іншим іменем.
    fn broken_original_with_a_copy(name: &str) -> (crate::testutil::TempDir, PathBuf, PathBuf) {
        let dir = crate::testutil::TempDir::new(name);
        let (original, copy) = (dir.path().join("custom_1.json"), dir.path().join("custom_1 - Copy.json"));
        fs::write(&original, "{ \"id\": \"custom_1\", ").expect("запис");
        fs::write(&copy, serde_json::to_string(&custom("custom_1", 1.0)).expect("json")).expect("запис");
        (dir, original, copy)
    }

    /// Правка пресета `custom_1`, узятого з бібліотеки.
    fn edited(dir: &Path) -> Preset {
        let loaded = Library::with_custom(dir).get("custom_1").expect("є").clone();
        Preset { filters: custom("custom_1", 5.0).filters, ..loaded }
    }

    #[test]
    fn an_edit_goes_to_the_file_the_preset_came_from() {
        let (dir, original, copy) = broken_original_with_a_copy("opti-lib-edit-copy");
        let before = fs::read(&original).expect("файл");
        let saved = save_custom(dir.path(), &edited(dir.path()), false).expect("правка");
        assert_eq!(saved, copy);
        assert_eq!(fs::read(&original).expect("файл"), before);
        assert_eq!(Library::with_custom(dir.path()).get("custom_1").expect("є").filters[0].gain, 5.0);
    }

    #[test]
    fn a_deleted_preset_does_not_come_back_from_a_copy_it_was_loaded_from() {
        let (dir, original, copy) = broken_original_with_a_copy("opti-lib-delete-copy");
        delete_custom(edited(dir.path()).file.as_deref().expect("файл")).expect("видалення");
        assert!(Library::with_custom(dir.path()).get("custom_1").is_none());
        assert!(original.exists() && !copy.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_busy_file_is_not_passed_over_for_its_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = crate::testutil::TempDir::new("opti-lib-busy");
        let original = save_custom(dir.path(), &custom("custom_1", 1.0), true).expect("запис");
        let copy = dir.path().join("custom_1 - Copy.json");
        fs::copy(&original, &copy).expect("копія");
        let (before, edited) = (fs::read(&copy).expect("файл"), edited(dir.path()));
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&original).expect("замок");
        assert!(save_custom(dir.path(), &edited, false).is_err());
        assert!(delete_custom(edited.file.as_deref().expect("файл")).is_err());
        drop(lock);
        assert_eq!(fs::read(&copy).expect("копія на місці"), before);
    }

    #[test]
    fn deleting_leaves_the_users_other_copies() {
        let dir = crate::testutil::TempDir::new("opti-lib-copies");
        let original = save_custom(dir.path(), &custom("custom_1", 1.0), true).expect("запис");
        let copy = dir.path().join("custom_1 - Copy.json");
        fs::copy(&original, &copy).expect("копія");
        delete_custom(edited(dir.path()).file.as_deref().expect("файл")).expect("видалення");
        assert!(!original.exists() && copy.exists());
    }

    #[test]
    fn import_refuses_filters_of_single_channels() {
        let text =
            "Channel: L\nFilter: ON PK Fc 100 Hz Gain 3 dB Q 1\nChannel: R\nFilter: ON PK Fc 100 Hz Gain 3 dB Q 1\n";
        assert_eq!(import("x", "x", text).err(), Some("edit.import_channels"));
    }

    #[test]
    fn import_refuses_filters_of_different_devices() {
        let lib = Library::builtin();
        let get = |id: &str| lib.get(id).expect("є");
        let mic = Some(apo::Mic { preset: get(FLAT), plugin: None });
        let layout = |pinned| apo::render_layout(&apo::Layout { general: get("rock"), pinned, rest: &[], mic });
        let device = |n: u8| format!("{{0.0.0.00000000}}.{{2671aa9f-6aaa-4767-bc2c-a0b124f6a94{n}}}");
        let (first, second) = (device(1), device(2));
        let two = layout(vec![(first.as_str(), get("bass")), (second.as_str(), get("voice"))]);
        assert_eq!(import("x", "x", &two).err(), Some("edit.import_devices"));
        // Одна секція, що діє, і рівний мікрофон — звичайний пресет.
        let one = import("x", "x", &layout(vec![(first.as_str(), get("bass"))])).expect("пресет");
        assert_eq!(one.filters.len(), get("bass").filters.len());
        assert!(import("x", "x", &layout(vec![])).is_ok());
        // Про канали кажемо першими.
        let both = format!("Channel: L\n{two}");
        assert_eq!(import("x", "x", &both).err(), Some("edit.import_channels"));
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
        assert!(import(
            "custom_1",
            "x",
            "Filter 1: ON PK Fc 1000 Hz Gain nan dB Q 1
"
        )
        .is_err());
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
    fn import_counts_skipped_filters() {
        let text = "Filter 1: ON PK Fc 1000 Hz Gain 1 dB Q 1\n\
                    Filter 2: ON PK Fc 1000 Hz Gain abc dB Q 1\n\
                    Filter 3: ON PK Fc 1000 Hz Gain nan dB Q 1\n\
                    Filter 4: ON AP Fc 100 Hz Q 1\n";
        let (p, skipped) = import_counted("custom_1", "x", text).expect("є фільтр");
        assert_eq!((p.filters.len(), skipped), (1, 3));
    }

    #[test]
    fn import_rejects_files_without_filters() {
        assert!(import("custom_1", "x", "just some text\n").is_err());
        assert!(import("custom_1", "x", "Preamp: -3 dB\n").is_err());
    }
}
