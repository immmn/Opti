//! Текстовий формат Equalizer APO: запис пресета й читання чужих конфігів.
//!
//! ```text
//! Preamp: -6 dB
//! Filter: ON PK Fc 2500 Hz Gain 4 dB Q 1.2
//! Filter: ON LSC Fc 100 Hz Gain -3 dB Q 0.71
//! ```

use super::filter::{Filter, FilterKind};
use super::library::Preset;

/// Перший рядок файла пресета: за ним Opti впізнає, який пресет активний.
pub const MARKER: &str = "# Opti: ";

fn code(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::Peak => "PK",
        FilterKind::LowShelf => "LSC",
        FilterKind::HighShelf => "HSC",
        FilterKind::HighPass => "HPQ",
        FilterKind::LowPass => "LPQ",
    }
}

fn kind_of(code: &str) -> Option<FilterKind> {
    match code.to_ascii_uppercase().as_str() {
        "PK" | "PEQ" | "MODAL" => Some(FilterKind::Peak),
        "LSC" | "LS" => Some(FilterKind::LowShelf),
        "HSC" | "HS" => Some(FilterKind::HighShelf),
        "HPQ" | "HP" => Some(FilterKind::HighPass),
        "LPQ" | "LP" => Some(FilterKind::LowPass),
        _ => None,
    }
}

/// Число без зайвих нулів: `4`, `-2.5`, `0.71`.
pub fn number(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// Вміст файла пресета для Equalizer APO. Коментарі — латиницею: файл читає чужа програма.
pub fn render(preset: &Preset) -> String {
    let head = format!("{MARKER}{}\n# Managed by Opti. Edit presets in Opti -> Sound.\n", preset.id);
    head + &body(preset)
}

/// Файл для обміну: без маркера Opti, щоб у чужому конфігу він не видавав себе за керований.
pub fn render_export(preset: &Preset, name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    format!("# {name}\n# Exported from Opti\n") + &body(preset)
}

fn body(preset: &Preset) -> String {
    let mut out = format!("Preamp: {} dB\n", number(preset.preamp()));
    for f in &preset.filters {
        out.push_str(&format!("Filter: ON {} Fc {} Hz", code(f.kind), number(f.fc)));
        if f.has_gain() {
            out.push_str(&format!(" Gain {} dB", number(f.gain)));
        }
        out.push_str(&format!(" Q {}\n", number(f.q)));
    }
    out
}

/// Рядок у `config.txt`, за яким Opti впізнає розкладку «свій пресет для пристрою».
pub const LAYOUT_MARKER: &str = "# Opti layout: per-device";
/// Коментар у секції пристрою: ідентифікатор пристрою і пресет, що на ньому грає.
pub const DEVICE_MARKER: &str = "# Opti device: ";
const GENERAL_MARKER: &str = "# Opti general: ";
/// Коментар у секції мікрофона: ідентифікатор пресета, що грає на вводі.
pub const MIC_MARKER: &str = "# Opti mic: ";

/// Секція мікрофона: пресет і (необов'язково) готовий рядок плагіна шумоприглушення.
#[derive(Debug, Clone, Copy)]
pub struct Mic<'a> {
    pub preset: &'a Preset,
    /// Рядок `VSTPlugin: …`; пишеться першим у секції, щоб шум прибирався до фільтрів.
    pub plugin: Option<&'a str>,
}

/// Що грає на яких пристроях. Пристрої — ідентифікатори кінцевих точок Windows
/// (`{0.0.0.00000000}.{GUID}`).
#[derive(Debug, Clone)]
pub struct Layout<'a> {
    /// Пресет для всіх пристроїв без власного.
    pub general: &'a Preset,
    /// Пристрої зі своїм пресетом.
    pub pinned: Vec<(&'a str, &'a Preset)>,
    /// Решта пристроїв виводу з Equalizer APO: команда `Device:` не вміє «усі, крім»,
    /// тому загальний пресет вмикається їх переліком.
    pub rest: &'a [String],
    /// Пресет мікрофона: `None` — на вводі Equalizer APO немає, секції не буде.
    pub mic: Option<Mic<'a>>,
}

/// Шаблон для команди `Device:` — GUID пристрою у фігурних дужках. Перевірено вживу на
/// Equalizer APO 1.4.2 (14.11.2026): `{guid}` збігається (регістр не важливий), а GUID
/// без дужок — ні, і секція мовчки пропускається. `None` — в ідентифікаторі немає GUID.
pub fn device_pattern(endpoint_id: &str) -> Option<String> {
    let start = endpoint_id.rfind('{')? + 1;
    let guid = endpoint_id[start..].strip_suffix('}')?;
    // Лише цифри GUID: ідентифікатор приходить із файла налаштувань, і зайвий символ
    // (новий рядок, «;», слово «all») дописав би в конфіг чужі команди.
    let valid = guid.len() == 36 && guid.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    valid.then(|| format!("{{{}}}", guid.to_ascii_lowercase()))
}

/// Секції `Device:` для `config.txt`. Фільтри пишуться просто тут, а не в підключених
/// файлах: довідка Equalizer APO не каже, чи діє вибір пристрою всередині `Include:`.
pub fn render_layout(layout: &Layout) -> String {
    if layout.pinned.is_empty() && layout.mic.is_none() {
        return String::new();
    }
    let mut out = String::new();
    // Без `Stage:` пресет виводу діяв би й на мікрофон (типово обрані post-mix і capture).
    if layout.mic.is_some() {
        out.push_str("Stage: post-mix\n");
    }
    let mut pinned_patterns = Vec::new();
    for (device, preset) in &layout.pinned {
        let Some(pattern) = device_pattern(device) else { continue };
        out.push_str(&format!("Device: {pattern}\n{DEVICE_MARKER}{device} {}\n", one_line(&preset.id)));
        out.push_str(&body(preset));
        pinned_patterns.push(pattern);
    }
    let rest: Vec<String> =
        layout.rest.iter().filter_map(|id| device_pattern(id)).filter(|p| !pinned_patterns.contains(p)).collect();
    if !rest.is_empty() && !pinned_patterns.is_empty() {
        out.push_str(&format!("Device: {}\n{GENERAL_MARKER}{}\n", rest.join("; "), one_line(&layout.general.id)));
        out.push_str(&body(layout.general));
    } else if pinned_patterns.is_empty() && layout.mic.is_some() {
        // Закріплень немає: загальний пресет без `Device:` діє на весь вивід.
        out.push_str(&format!("{GENERAL_MARKER}{}\n", one_line(&layout.general.id)));
        out.push_str(&body(layout.general));
    }
    if let Some(mic) = &layout.mic {
        // `Device: all` обов'язковий: інакше останній `Device:` виводу відсік би мікрофон.
        out.push_str(&format!("Device: all\nStage: capture\n{MIC_MARKER}{}\n", one_line(&mic.preset.id)));
        if let Some(plugin) = mic.plugin {
            out.push_str(&one_line(plugin));
            out.push('\n');
        }
        out.push_str(&body(mic.preset));
    }
    out
}

/// Текст для коментаря в один рядок: без символів, що почали б новий рядок конфігу.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// Які пристрої мають власний пресет у цьому `config.txt`: (пристрій, пресет).
pub fn parse_layout(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(DEVICE_MARKER))
        .filter_map(|rest| rest.split_once(' '))
        .map(|(device, preset)| (device.to_string(), preset.trim().to_string()))
        .collect()
}

/// Пресет мікрофона в цьому `config.txt` (ідентифікатор із рядка `# Opti mic:`).
pub fn parse_mic(text: &str) -> Option<String> {
    text.lines().find_map(|line| line.trim().strip_prefix(MIC_MARKER)).map(|id| id.trim().to_string())
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    /// Сума всіх рядків `Preamp:` — так їх складає й Equalizer APO.
    pub preamp: Option<f64>,
    pub filters: Vec<Filter>,
    /// Скільки рядків `Filter:` не вдалося зрозуміти (невідомий тип тощо).
    pub skipped: usize,
    /// Щось діє не на всі канали (`Channel: L`): у пресеті Opti каналів немає, і фільтри обох
    /// каналів склалися б в один подвійний.
    pub per_channel: bool,
    /// Діють фільтри чи `Preamp` різних секцій (`Device:`, `Stage:`): пресет Opti один, і вони
    /// склалися б у звук, якого немає на жодному пристрої.
    pub per_device: bool,
}

/// Значення, що стоїть після слова `name` (наприклад, `Fc 100` → 100): `Ok(None)` — слова немає,
/// `Err` — слово є, а числа після нього немає чи воно зіпсоване (`Gain abc`).
fn value_after(tokens: &[&str], name: &str) -> Result<Option<f64>, ()> {
    let Some(pos) = tokens.iter().position(|t| t.eq_ignore_ascii_case(name)) else { return Ok(None) };
    tokens.get(pos + 1).and_then(|t| t.replace(',', ".").parse().ok()).map(Some).ok_or(())
}

/// Читає конфіг Equalizer APO. Розуміє й нумеровані рядки (`Filter 3: ...`),
/// як їх пише AutoEQ; вимкнені фільтри (`OFF`) пропускає мовчки.
pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    let mut all_channels = true;
    // Вибір пристроїв і етапів. Без `Device:` діє на всі, без `Stage:` — на post-mix і capture.
    let mut scope = ("all".to_string(), "post-mix".to_string());
    // Секція першого рядка, що справді змінює звук.
    let mut acted: Option<(String, String)> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((head, body)) = line.split_once(':') else { continue };
        let head = head.trim().to_ascii_lowercase();
        let tokens: Vec<&str> = body.split_whitespace().collect();
        if head == "channel" {
            all_channels = tokens.iter().any(|t| t.eq_ignore_ascii_case("all"));
        } else if head == "device" {
            scope.0 = body.trim().to_lowercase();
        } else if head == "stage" {
            // На виводі «post-mix capture» — те саме, що post-mix.
            let mut stages: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();
            if stages.iter().any(|s| s == "post-mix") {
                stages.retain(|s| s != "capture");
            }
            stages.sort();
            scope.1 = stages.join(" ");
        } else if head == "preamp" {
            let db = tokens.first().and_then(|t| t.replace(',', ".").parse::<f64>().ok()).filter(|db| db.is_finite());
            if let Some(db) = db {
                parsed.preamp = Some(parsed.preamp.unwrap_or(0.0) + db);
                parsed.per_channel |= !all_channels;
                if db != 0.0 {
                    parsed.per_device |= *acted.get_or_insert_with(|| scope.clone()) != scope;
                }
            }
        } else if head == "filter" || head.starts_with("filter ") {
            match tokens.as_slice() {
                [state, ..] if state.eq_ignore_ascii_case("OFF") => {}
                // Порожнє місце в експорті Room EQ Wizard — не фільтр.
                [state, kind, ..] if state.eq_ignore_ascii_case("ON") && kind.eq_ignore_ascii_case("None") => {}
                [state, kind, rest @ ..] if state.eq_ignore_ascii_case("ON") => {
                    parsed.per_channel |= !all_channels;
                    parsed.per_device |= *acted.get_or_insert_with(|| scope.clone()) != scope;
                    let filter = kind_of(kind).and_then(|kind| {
                        let fc = value_after(rest, "Fc").ok()??;
                        let gain = value_after(rest, "Gain").ok()?.unwrap_or(0.0);
                        // `BW Oct 0.5` замість `Q`; у полиць Equalizer APO його не читає.
                        let shelf = matches!(kind, FilterKind::LowShelf | FilterKind::HighShelf);
                        let octaves = if shelf { None } else { value_after(rest, "Oct").ok()? };
                        let q = match octaves {
                            Some(octaves) => Filter::q_of_bandwidth(fc, octaves),
                            None => value_after(rest, "Q").ok()?.unwrap_or(std::f64::consts::FRAC_1_SQRT_2),
                        };
                        (fc > 0.0 && q > 0.0).then(|| Filter::new(kind, fc, gain, q))
                    });
                    match filter {
                        Some(f) => parsed.filters.push(f),
                        None => parsed.skipped += 1,
                    }
                }
                _ => parsed.skipped += 1,
            }
        }
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Library;

    const HEADPHONES: &str = "{0.0.0.00000000}.{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}";
    const SPEAKERS: &str = "{0.0.0.00000000}.{3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}";
    const MONITOR: &str = "{0.0.0.00000000}.{49432f33-89ff-4d98-9469-519a79becc50}";

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn mic_preset(id: &str) -> Preset {
        let mut preset = Library::builtin().get("flat").expect("є").clone();
        preset.id = id.to_string();
        preset
    }

    #[test]
    fn preamp_line_includes_gain() {
        let lib = Library::builtin();
        assert!(render(lib.get("mic_quiet").expect("є")).contains("Preamp: 9 dB"));
        assert!(render_export(lib.get("mic_quiet").expect("є"), "x").contains("Preamp: 9 dB"));
    }

    #[test]
    fn no_pins_and_no_mic_render_nothing() {
        let lib = Library::builtin();
        let layout = Layout { general: lib.get("balanced").expect("є"), pinned: vec![], rest: &[], mic: None };
        assert_eq!(render_layout(&layout), "");
    }

    #[test]
    fn mic_section_follows_output_and_selects_all_devices() {
        let lib = Library::builtin();
        let mic = mic_preset("mic_clean");
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![],
            rest: &[],
            mic: Some(Mic { preset: &mic, plugin: None }),
        };
        let text = render_layout(&layout);
        assert!(text.starts_with("Stage: post-mix\n# Opti general: balanced\n"), "{text}");
        assert!(text.contains("Device: all\nStage: capture\n# Opti mic: mic_clean\nPreamp: "), "{text}");
        let capture = text.find("Stage: capture").expect("є");
        let last_filter = text.rfind("Filter:").expect("є");
        assert!(capture > last_filter, "{text}");
    }

    #[test]
    fn mic_section_with_pins_keeps_device_sections() {
        let lib = Library::builtin();
        let mic = mic_preset("mic_clean");
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &[],
            mic: Some(Mic { preset: &mic, plugin: None }),
        };
        let text = render_layout(&layout);
        let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle}: {text}"));
        let order = [at("Stage: post-mix"), at("Device: {2671aa9f"), at("Device: all"), at("Stage: capture")];
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{text}");
    }

    #[test]
    fn plugin_line_goes_first_in_the_mic_section() {
        let lib = Library::builtin();
        let mic = mic_preset("mic_clean");
        let plugin = "VSTPlugin: Library \"Opti\\x.dll\" ChunkData \"QUJD\"";
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![],
            rest: &[],
            mic: Some(Mic { preset: &mic, plugin: Some(plugin) }),
        };
        let text = render_layout(&layout);
        assert!(text.contains(&format!("# Opti mic: mic_clean\n{plugin}\nPreamp: ")), "{text}");
    }

    #[test]
    fn mic_marker_cannot_inject_commands() {
        let lib = Library::builtin();
        let mic = mic_preset("mic\nInclude: evil.txt");
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![],
            rest: &[],
            mic: Some(Mic { preset: &mic, plugin: None }),
        };
        let text = render_layout(&layout);
        assert!(!text.lines().any(|l| l.starts_with("Include:")), "{text}");
        assert_eq!(parse_mic(&text).as_deref(), Some("micInclude: evil.txt"));
    }

    #[test]
    fn parse_mic_reads_the_marker() {
        assert_eq!(parse_mic("Device: all\n# Opti mic: mic_radio\nPreamp: 0 dB\n").as_deref(), Some("mic_radio"));
        assert_eq!(parse_mic("Include: opti-preset.txt\n"), None);
    }

    #[test]
    fn device_pattern_is_the_guid_of_the_endpoint_in_braces() {
        assert_eq!(device_pattern(HEADPHONES).as_deref(), Some("{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}"));
    }

    #[test]
    fn device_pattern_cannot_smuggle_a_second_line_into_the_config() {
        let hostile = "{0.0.0.00000000}.{2671aa9f\nFilter: ON PK Fc 50 Hz Gain 30 dB Q 1; all}";
        assert_eq!(device_pattern(hostile), None);
    }

    #[test]
    fn device_pattern_needs_a_guid() {
        assert_eq!(device_pattern("Speakers"), None);
    }

    #[test]
    fn pinned_device_gets_its_own_section_with_the_filters_inline() {
        let lib = Library::builtin();
        let rest = ids(&[SPEAKERS]);
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &rest,
            mic: None,
        };
        let text = render_layout(&layout);
        let expected = format!(
            "Device: {{2671aa9f-6aaa-4767-bc2c-a0b124f6a944}}\n{DEVICE_MARKER}{HEADPHONES} bass\nPreamp: -5 dB\n\
             Filter: ON LSC Fc 100 Hz Gain 5 dB Q 0.7\n"
        );
        assert!(text.starts_with(&expected), "{text}");
    }

    #[test]
    fn general_preset_is_switched_on_for_the_listed_rest_of_devices() {
        let lib = Library::builtin();
        let rest = ids(&[SPEAKERS, MONITOR]);
        let layout = Layout {
            general: lib.get("flat").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &rest,
            mic: None,
        };
        let text = render_layout(&layout);
        let tail = "Device: {3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}; {49432f33-89ff-4d98-9469-519a79becc50}\n\
                    # Opti general: flat\nPreamp: 0 dB\n";
        assert!(text.ends_with(tail), "{text}");
    }

    #[test]
    fn pinned_device_is_never_listed_among_the_rest() {
        let lib = Library::builtin();
        let rest = ids(&[HEADPHONES, SPEAKERS]);
        let layout = Layout {
            general: lib.get("flat").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &rest,
            mic: None,
        };
        let text = render_layout(&layout);
        assert!(text.contains("\nDevice: {3dc975bb-cd7d-4a4e-ab23-97a6ccd3479b}\n"), "{text}");
    }

    #[test]
    fn general_section_is_left_out_when_every_device_is_pinned() {
        let lib = Library::builtin();
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &[],
            mic: None,
        };
        let text = render_layout(&layout);
        assert_eq!(text.matches("Device:").count(), 1, "{text}");
    }

    #[test]
    fn layout_does_not_rely_on_included_files() {
        let lib = Library::builtin();
        let rest = ids(&[SPEAKERS]);
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є"))],
            rest: &rest,
            mic: None,
        };
        assert!(!render_layout(&layout).contains("Include"));
    }

    #[test]
    fn device_with_a_broken_id_gets_no_section() {
        let lib = Library::builtin();
        let layout = Layout {
            general: lib.get("flat").expect("є"),
            pinned: vec![("???", lib.get("bass").expect("є"))],
            rest: &[],
            mic: None,
        };
        assert_eq!(render_layout(&layout), "");
    }

    #[test]
    fn written_layout_reads_back_as_device_and_preset_pairs() {
        let lib = Library::builtin();
        let rest = ids(&[MONITOR]);
        let layout = Layout {
            general: lib.get("balanced").expect("є"),
            pinned: vec![(HEADPHONES, lib.get("bass").expect("є")), (SPEAKERS, lib.get("rock").expect("є"))],
            rest: &rest,
            mic: None,
        };
        let pairs = parse_layout(&render_layout(&layout));
        assert_eq!(
            pairs,
            vec![(HEADPHONES.to_string(), "bass".to_string()), (SPEAKERS.to_string(), "rock".to_string())]
        );
    }

    #[test]
    fn plain_config_has_no_device_presets() {
        assert_eq!(parse_layout("Include: opti-preset.txt\n"), Vec::new());
    }

    #[test]
    fn numbers_are_written_without_trailing_zeros() {
        assert_eq!(number(4.0), "4");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(0.71), "0.71");
        assert_eq!(number(-0.001), "0");
    }

    #[test]
    fn rendered_preset_starts_with_marker_and_preamp() {
        let lib = Library::builtin();
        let text = render(lib.get("bass").expect("є"));
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("# Opti: bass"));
        assert!(text.contains("\nPreamp: -5 dB\n"), "{text}");
        assert!(text.contains("Filter: ON LSC Fc 100 Hz Gain 5 dB Q 0.7\n"), "{text}");
    }

    #[test]
    fn export_has_no_opti_marker_and_reads_back() {
        let lib = Library::builtin();
        let preset = lib.get("bass").expect("є");
        let text = render_export(preset, "Мій\nбас");
        assert!(text.starts_with("# Мійбас\n# Exported from Opti\nPreamp: -5 dB\n"), "{text}");
        assert!(!text.contains(MARKER));
        assert_eq!(parse(&text).filters.len(), preset.filters.len());
    }

    #[test]
    fn cut_filters_are_written_without_gain() {
        let mut preset = mic_preset("cut");
        preset.filters = vec![Filter::new(FilterKind::HighPass, 80.0, 0.0, 0.71)];
        let text = render(&preset);
        assert!(text.contains("Filter: ON HPQ Fc 80 Hz Q 0.71\n"), "{text}");
    }

    #[test]
    fn flat_preset_renders_only_zero_preamp() {
        let lib = Library::builtin();
        let text = render(lib.get("flat").expect("є"));
        assert!(text.ends_with("Preamp: 0 dB\n"));
        assert!(!text.contains("Filter"));
    }

    #[test]
    fn every_builtin_preset_survives_a_render_parse_round_trip() {
        for preset in Library::builtin().all() {
            let parsed = parse(&render(preset));
            assert_eq!(parsed.skipped, 0, "{}", preset.id);
            assert_eq!(parsed.preamp, Some(preset.preamp()), "{}", preset.id);
            assert_eq!(parsed.filters.len(), preset.filters.len(), "{}", preset.id);
            for (a, b) in parsed.filters.iter().zip(&preset.filters) {
                assert_eq!(a.kind, b.kind);
                assert!((a.fc - b.fc).abs() < 0.01 && (a.gain - b.gain).abs() < 0.01 && (a.q - b.q).abs() < 0.01);
            }
        }
    }

    #[test]
    fn parses_autoeq_style_numbered_lines() {
        let parsed = parse(
            "Preamp: -6.2 dB\n\
             Filter 1: ON PK Fc 105 Hz Gain -2.5 dB Q 0.70\n\
             Filter 2: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70\n\
             Filter 3: OFF PK Fc 2000 Hz Gain 3 dB Q 1\n",
        );
        assert_eq!(parsed.preamp, Some(-6.2));
        assert_eq!(parsed.filters.len(), 2);
        assert_eq!(parsed.filters[1].kind, FilterKind::LowShelf);
        assert_eq!(parsed.skipped, 0);
    }

    #[test]
    fn unknown_filter_types_are_counted_not_fatal() {
        let parsed = parse("Filter: ON AP Fc 100 Hz Q 1\nFilter: ON PK Fc 1000 Hz Gain 1 dB Q 1\nDevice: all\n");
        assert_eq!(parsed.filters.len(), 1);
        assert_eq!(parsed.skipped, 1);
    }

    #[test]
    fn bandwidth_in_octaves_becomes_q() {
        let parsed = parse(
            "Filter 1: ON PEQ Fc 50 Hz Gain -10 dB BW Oct 0.1667\n\
             Filter 2: ON PK Fc 1000 Hz Gain 3 dB BW Oct 1\n\
             Filter 3: ON PK Fc 1000 Hz Gain 3 dB BW Oct abc\n\
             Filter 4: ON PK Fc 1000 Hz Gain 3 dB BW Oct -1\n\
             Filter 5: ON LSC Fc 100 Hz Gain 3 dB Q 0.9 BW Oct 2\n",
        );
        let q: Vec<f64> = parsed.filters.iter().map(|f| (f.q * 100.0).round() / 100.0).collect();
        assert_eq!(q, [8.65, 1.41, 0.9]);
        assert_eq!(parsed.skipped, 2);
    }

    #[test]
    fn preamp_lines_add_up_as_in_equalizer_apo() {
        let parsed = parse("Preamp: -6 dB\nPreamp: abc\nPreamp: -1,5 dB\n");
        assert_eq!(parsed.preamp, Some(-7.5));
        assert_eq!(parse("Preamp: NaN\n").preamp, None);
    }

    #[test]
    fn empty_slots_of_room_eq_wizard_are_not_skipped_filters() {
        let parsed = parse("Filter  1: ON  PK  Fc  63.8 Hz  Gain  -7.0 dB  Q  4.00\nFilter  2: ON  None\n");
        assert_eq!((parsed.filters.len(), parsed.skipped), (1, 0));
    }

    #[test]
    fn filters_of_single_channels_are_noticed() {
        let filter = "Filter: ON PK Fc 100 Hz Gain 3 dB Q 1\n";
        for (text, per_channel) in [
            (format!("Channel: L\n{filter}Channel: R\n{filter}"), true),
            (format!("{filter}Channel: 1\nPreamp: -3 dB\n"), true),
            (format!("Channel: ALL\n{filter}"), false),
            // Канал вибрано й знову знято, нічого до нього не застосувавши.
            (format!("Channel: L\nChannel: all\n{filter}"), false),
        ] {
            assert_eq!(parse(&text).per_channel, per_channel, "{text}");
        }
    }

    #[test]
    fn filters_of_different_devices_or_stages_are_noticed() {
        let filter = "Filter: ON PK Fc 100 Hz Gain 3 dB Q 1\n";
        for (text, per_device) in [
            (format!("Device: Speakers\n{filter}Device: Headphones\n{filter}"), true),
            (format!("{filter}Device: Headphones\nPreamp: -3 dB\n"), true),
            (format!("{filter}Stage: capture\n{filter}"), true),
            (format!("Stage: pre-mix\n{filter}Stage: post-mix\n{filter}"), true),
            (format!("Device: Speakers\n{filter}"), false),
            (format!("{filter}Device: ALL\n{filter}"), false),
            (format!("Device: Speakers\n{filter}Device:  speakers \n{filter}"), false),
            // Без `Stage:` Equalizer APO діє на post-mix і capture; для виводу це те саме, що post-mix.
            (format!("{filter}Stage: post-mix\n{filter}Stage: Capture Post-Mix\n{filter}"), false),
            // Секція, що нічого не змінює: так Opti пише рівний мікрофон.
            (
                format!("{filter}Device: all\nStage: capture\nPreamp: 0 dB\nFilter: OFF PK Fc 100 Hz Gain 3 dB Q 1\n"),
                false,
            ),
        ] {
            assert_eq!(parse(&text).per_device, per_device, "{text}");
        }
    }

    #[test]
    fn broken_gain_or_q_skips_the_filter_but_missing_q_gets_the_default() {
        let parsed = parse(
            "Filter 1: ON PK Fc 1000 Hz Gain 3 dB Q 2\n\
             Filter 2: ON PK Fc 1000 Hz Gain 3 dB\n\
             Filter 3: ON PK Fc 1000 Hz Gain abc dB Q 2\n\
             Filter 4: ON PK Fc 1000 Hz Gain 3 dB Q abc\n",
        );
        assert_eq!(parsed.filters.len(), 2);
        assert_eq!(parsed.filters[1].q, std::f64::consts::FRAC_1_SQRT_2);
        assert_eq!(parsed.skipped, 2);
    }
}
