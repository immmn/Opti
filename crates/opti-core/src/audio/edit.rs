//! Правила редагування пресета: межі значень, типові фільтри, крок кнопок «±».

use super::filter::{Filter, FilterKind};

pub const MIN_FC: f64 = 20.0;
pub const MAX_FC: f64 = 20_000.0;
/// Межі підсилення збігаються з висотою графіка: точку не можна витягти за край.
pub const MAX_GAIN: f64 = 12.0;
pub const MIN_Q: f64 = 0.2;
pub const MAX_Q: f64 = 10.0;
/// Межі підсилення пресета (повзунок «Гучність»), дБ.
pub const MAX_VOLUME: f64 = 20.0;
/// Більше фільтрів не дає чутної різниці, а список стає некерованим.
pub const MAX_FILTERS: usize = 20;

/// Частоти класичного 10-смугового еквалайзера — з них починається новий пресет.
pub const GRAPHIC_BANDS: [f64; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// Добротність, за якої сусідні смуги октавного еквалайзера стикуються без провалів.
const GRAPHIC_Q: f64 = 1.41;

/// Новий пресет: 10 смуг на нулі.
pub fn graphic_eq() -> Vec<Filter> {
    GRAPHIC_BANDS.iter().map(|&fc| Filter::new(FilterKind::Peak, fc, 0.0, GRAPHIC_Q)).collect()
}

/// Повертає фільтр у допустимі межі; підсилення округлює до 0,1 дБ, частоту — до цілих герц.
pub fn clamp(f: Filter) -> Filter {
    let gain = if f.has_gain() { (f.gain.clamp(-MAX_GAIN, MAX_GAIN) * 10.0).round() / 10.0 } else { 0.0 };
    Filter {
        kind: f.kind,
        fc: f.fc.clamp(MIN_FC, MAX_FC).round(),
        gain: if gain == 0.0 { 0.0 } else { gain }, // без «−0»
        q: (f.q.clamp(MIN_Q, MAX_Q) * 100.0).round() / 100.0,
    }
}

/// Наступний тип фільтра по колу (для кнопки зміни типу).
pub fn next_kind(kind: FilterKind) -> FilterKind {
    match kind {
        FilterKind::Peak => FilterKind::LowShelf,
        FilterKind::LowShelf => FilterKind::HighShelf,
        FilterKind::HighShelf => FilterKind::HighPass,
        FilterKind::HighPass => FilterKind::LowPass,
        FilterKind::LowPass => FilterKind::Peak,
    }
}

/// Ключ перекладу назви типу фільтра.
pub fn kind_key(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::Peak => "filter.peak",
        FilterKind::LowShelf => "filter.low_shelf",
        FilterKind::HighShelf => "filter.high_shelf",
        FilterKind::HighPass => "filter.high_pass",
        FilterKind::LowPass => "filter.low_pass",
    }
}

/// Змінює тип і повертає фільтр у межі: у зрізів підсилення немає.
pub fn with_kind(f: Filter, kind: FilterKind) -> Filter {
    let q =
        if matches!(kind, FilterKind::HighPass | FilterKind::LowPass) { std::f64::consts::FRAC_1_SQRT_2 } else { f.q };
    clamp(Filter { kind, q, ..f })
}

/// Частота на `steps` кроків у третину октави вгору (додатні) чи вниз.
pub fn step_fc(fc: f64, steps: i32) -> f64 {
    (fc * 2f64.powf(f64::from(steps) / 3.0)).clamp(MIN_FC, MAX_FC).round()
}

/// Підсилення на `steps` кроків по пів децибела.
pub fn step_gain(gain: f64, steps: i32) -> f64 {
    ((gain + 0.5 * f64::from(steps)) * 2.0).round() / 2.0
}

/// Підсилення пресета в межах ±`MAX_VOLUME`, без «−0».
pub fn clamp_volume(gain: f64) -> f64 {
    let gain = gain.clamp(-MAX_VOLUME, MAX_VOLUME);
    if gain == 0.0 {
        0.0
    } else {
        gain
    }
}

/// Підсилення пресета на `steps` кроків по 1 дБ.
pub fn step_volume(gain: f64, steps: i32) -> f64 {
    clamp_volume((gain + f64::from(steps)).round())
}

/// Добротність на `steps` кроків: множник 1,25 — помітно, але без стрибків.
pub fn step_q(q: f64, steps: i32) -> f64 {
    q * 1.25f64.powi(steps)
}

/// Фільтр, який додає кнопка «+»: дзвін посередині ще не зайнятої ділянки.
pub fn new_filter(existing: &[Filter]) -> Filter {
    // Найбільший проміжок між уже наявними частотами — в логарифмічній шкалі.
    let mut points: Vec<f64> = existing.iter().map(|f| f.fc.ln()).collect();
    points.extend([MIN_FC.ln(), MAX_FC.ln()]);
    points.sort_by(f64::total_cmp);
    let (a, b) = points
        .windows(2)
        .map(|w| (w[0], w[1]))
        .max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))
        .unwrap_or((MIN_FC.ln(), MAX_FC.ln()));
    clamp(Filter::new(FilterKind::Peak, ((a + b) / 2.0).exp(), 0.0, 1.0))
}

/// Число для показу на сторінці (не для файлу APO): без зайвих нулів, роздільник за мовою.
pub fn shown_number(value: f64, lang: &str) -> String {
    crate::system::format::decimal_in(&super::apo::number(value), lang)
}

/// Частота для підпису: «80 Гц», «2.5 кГц». Одиниці — з перекладу.
pub fn format_fc(fc: f64, hz: &str, khz: &str, lang: &str) -> String {
    if fc >= 1000.0 {
        let k = fc / 1000.0;
        let text = if k >= 10.0 { format!("{k:.0}") } else { format!("{k:.1}") };
        format!("{} {khz}", crate::system::format::decimal_in(text.trim_end_matches(".0"), lang))
    } else {
        format!("{fc:.0} {hz}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphic_eq_has_ten_flat_bands() {
        let bands = graphic_eq();
        assert_eq!(bands.len(), 10);
        assert!(bands.iter().all(|f| f.kind == FilterKind::Peak && f.gain == 0.0));
    }

    #[test]
    fn clamp_keeps_values_inside_limits() {
        let f = clamp(Filter::new(FilterKind::Peak, 5.0, 40.0, 50.0));
        assert_eq!((f.fc, f.gain, f.q), (MIN_FC, MAX_GAIN, MAX_Q));
        let f = clamp(Filter::new(FilterKind::Peak, 99_999.0, -40.0, 0.0));
        assert_eq!((f.fc, f.gain, f.q), (MAX_FC, -MAX_GAIN, MIN_Q));
    }

    #[test]
    fn clamp_rounds_to_readable_values() {
        let f = clamp(Filter::new(FilterKind::Peak, 1234.56, 3.12345, 0.7049));
        assert_eq!((f.fc, f.gain, f.q), (1235.0, 3.1, 0.7));
    }

    #[test]
    fn clamp_never_produces_negative_zero_gain() {
        let f = clamp(Filter::new(FilterKind::Peak, 100.0, -0.01, 1.0));
        assert!(f.gain == 0.0 && f.gain.is_sign_positive());
    }

    #[test]
    fn cut_filters_lose_their_gain() {
        let f = with_kind(Filter::new(FilterKind::Peak, 80.0, 5.0, 3.0), FilterKind::HighPass);
        assert_eq!(f.gain, 0.0);
        assert_eq!(f.q, 0.71);
    }

    #[test]
    fn kinds_cycle_through_all_five() {
        let mut kind = FilterKind::Peak;
        let mut seen = vec![kind];
        for _ in 0..4 {
            kind = next_kind(kind);
            seen.push(kind);
        }
        assert_eq!(next_kind(kind), FilterKind::Peak);
        seen.dedup();
        assert_eq!(seen.len(), 5);
    }

    #[test]
    fn three_frequency_steps_make_an_octave() {
        assert_eq!(step_fc(1000.0, 3), 2000.0);
        assert_eq!(step_fc(1000.0, -3), 500.0);
        assert_eq!(step_fc(25.0, -3), MIN_FC);
    }

    #[test]
    fn gain_steps_snap_to_half_decibels() {
        assert_eq!(step_gain(1.2, 1), 1.5);
        assert_eq!(step_gain(0.0, -3), -1.5);
    }

    #[test]
    fn step_volume_moves_by_one_db_and_stops_at_limits() {
        assert_eq!(step_volume(0.0, 3), 3.0);
        assert_eq!(step_volume(19.0, 5), 20.0);
        assert_eq!(step_volume(-19.5, -1), -20.0);
    }

    #[test]
    fn new_filter_goes_into_the_widest_gap() {
        let existing = [Filter::new(FilterKind::Peak, 100.0, 0.0, 1.0), Filter::new(FilterKind::Peak, 200.0, 0.0, 1.0)];
        let f = new_filter(&existing);
        assert!(f.fc > 1000.0 && f.fc < 3000.0, "{}", f.fc);
        assert_eq!(new_filter(&[]).fc, 632.0);
    }

    #[test]
    fn shown_numbers_follow_language() {
        assert_eq!(shown_number(1.41, "uk"), "1,41");
        assert_eq!(shown_number(1.41, "en"), "1.41");
        assert_eq!(shown_number(-3.5, "uk"), "-3,5");
        assert_eq!(shown_number(4.0, "uk"), "4");
    }

    #[test]
    fn frequencies_are_formatted_for_people() {
        assert_eq!(format_fc(80.0, "Hz", "kHz", "en"), "80 Hz");
        assert_eq!(format_fc(2500.0, "Hz", "kHz", "en"), "2.5 kHz");
        assert_eq!(format_fc(2500.0, "Гц", "кГц", "uk"), "2,5 кГц");
        assert_eq!(format_fc(1000.0, "Hz", "kHz", "en"), "1 kHz");
        assert_eq!(format_fc(16000.0, "Hz", "kHz", "en"), "16 kHz");
    }
}
