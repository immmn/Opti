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
    let mut out = String::new();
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

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    pub preamp: Option<f64>,
    pub filters: Vec<Filter>,
    /// Скільки рядків `Filter:` не вдалося зрозуміти (невідомий тип тощо).
    pub skipped: usize,
}

/// Значення, що стоїть після слова `name` (наприклад, `Fc 100` → 100).
fn value_after(tokens: &[&str], name: &str) -> Option<f64> {
    let pos = tokens.iter().position(|t| t.eq_ignore_ascii_case(name))?;
    tokens.get(pos + 1)?.replace(',', ".").parse().ok()
}

/// Читає конфіг Equalizer APO. Розуміє й нумеровані рядки (`Filter 3: ...`),
/// як їх пише AutoEQ; вимкнені фільтри (`OFF`) пропускає мовчки.
pub fn parse(text: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((head, body)) = line.split_once(':') else { continue };
        let head = head.trim().to_ascii_lowercase();
        let tokens: Vec<&str> = body.split_whitespace().collect();
        if head == "preamp" {
            parsed.preamp = tokens.first().and_then(|t| t.replace(',', ".").parse().ok());
        } else if head == "filter" || head.starts_with("filter ") {
            match tokens.as_slice() {
                [state, ..] if state.eq_ignore_ascii_case("OFF") => {}
                [state, kind, rest @ ..] if state.eq_ignore_ascii_case("ON") => {
                    let filter = kind_of(kind).and_then(|kind| {
                        let fc = value_after(rest, "Fc")?;
                        let gain = value_after(rest, "Gain").unwrap_or(0.0);
                        let q = value_after(rest, "Q").unwrap_or(std::f64::consts::FRAC_1_SQRT_2);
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
        let lib = Library::builtin();
        let text = render(lib.get("calls").expect("є"));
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
}
