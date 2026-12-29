//! Крива частотної характеристики як SVG-шлях для елемента `Path`.

use opti_core::audio::filter::log_grid;
use opti_core::audio::{Filter, Response};
use std::fmt::Write;

/// Розмір, якщо справжній ще невідомий (вікно не розкладено).
pub const WIDTH: f64 = 1000.0;
pub const HEIGHT: f64 = 240.0;
/// Половина вертикального діапазону: верх полотна — +12 дБ, низ — −12 дБ.
const RANGE_DB: f64 = 12.0;
const POINTS: usize = 140;

/// Ширина діапазону частот у натуральних логарифмах: від 20 Гц до 20 кГц — три декади.
fn span() -> f64 {
    (20_000.0f64 / 20.0).ln()
}

/// Справжній розмір полотна або типовий, якщо вікно ще не розкладено.
fn size(width: f64, height: f64) -> (f64, f64) {
    if width < 2.0 || height < 2.0 {
        (WIDTH, HEIGHT)
    } else {
        (width, height)
    }
}

/// Горизонтальна позиція частоти на полотні шириною `width`.
pub fn x_of(fc: f64, width: f64) -> f64 {
    size(width, 1e9).0 * (fc / 20.0).ln() / span()
}

/// Частота в точці `x`.
pub fn fc_at(x: f64, width: f64) -> f64 {
    20.0 * (x / size(width, 1e9).0 * span()).exp()
}

/// Вертикальна позиція підсилення на полотні висотою `height`.
pub fn y_of(db: f64, height: f64) -> f64 {
    let h = size(1e9, height).1;
    h / 2.0 - db.clamp(-RANGE_DB, RANGE_DB) / RANGE_DB * (h / 2.0)
}

/// Підсилення в точці `y`.
pub fn gain_at(y: f64, height: f64) -> f64 {
    let h = size(1e9, height).1;
    (h / 2.0 - y) / (h / 2.0) * RANGE_DB
}

/// Рівні кривої для фільтрів пресета, дБ: по одному на кожну точку полотна.
pub fn levels(filters: &[Filter]) -> Vec<f64> {
    let response = Response::new(filters);
    // Обрізані, щоб перехід від дуже високої кривої не стояв на місці, поки вона за краєм.
    log_grid(20.0, 20_000.0, POINTS).map(|freq| response.db(freq).clamp(-RANGE_DB, RANGE_DB)).collect()
}

/// Крива на шляху від однієї форми до іншої, `at` — від 0 до 1.
pub fn between(from: &[f64], to: &[f64], at: f64) -> Vec<f64> {
    if from.len() != to.len() || at >= 1.0 {
        return to.to_vec();
    }
    let eased = 1.0 - (1.0 - at.max(0.0)).powi(3);
    from.iter().zip(to).map(|(a, b)| a + (b - a) * eased).collect()
}

/// Повертає (лінія, заливка під лінією) для рівнів кривої на полотні `width`×`height`.
///
/// Шлях будується в справжніх пікселях області: `Path` у Slint масштабує шлях зі
/// збереженням пропорцій, тож фіксоване полотно не збігалося б із сіткою децибелів.
pub fn paths(levels: &[f64], width: f64, height: f64) -> (String, String) {
    let (width, height) = size(width, height);
    let mut line = String::with_capacity(POINTS * 16);
    for (i, &db) in levels.iter().enumerate() {
        let x = width * i as f64 / (POINTS - 1) as f64;
        let y = y_of(db, height);
        let _ = write!(line, "{}{x:.1} {y:.1}", if i == 0 { "M " } else { " L " });
    }
    let area = format!("{line} L {width:.1} {height:.1} L 0 {height:.1} Z");
    (line, area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::audio::FilterKind;

    #[test]
    fn flat_response_is_a_straight_line_through_the_middle() {
        let (line, area) = paths(&levels(&[]), 1000.0, 240.0);
        assert!(line.starts_with("M 0.0 120.0 L "));
        assert!(line.ends_with(" L 1000.0 120.0"));
        assert!(area.ends_with(" L 1000.0 240.0 L 0 240.0 Z"));
    }

    #[test]
    fn boost_moves_the_curve_up() {
        // Вісь Y на екрані спрямована вниз: підсилення — це менше значення.
        let (line, _) = paths(&levels(&[Filter::new(FilterKind::LowShelf, 100.0, 6.0, 0.7)]), 1000.0, 240.0);
        assert!(line.starts_with("M 0.0 6"), "{}", &line[..24]);
    }

    #[test]
    fn extreme_gain_stays_inside_the_canvas() {
        let (line, _) = paths(&levels(&[Filter::new(FilterKind::Peak, 1000.0, 40.0, 1.0)]), 1000.0, 240.0);
        assert!(!line.contains('-'));
    }

    #[test]
    fn curve_follows_the_size_of_its_area() {
        let (line, _) = paths(&levels(&[]), 640.0, 300.0);
        assert!(line.starts_with("M 0.0 150.0"));
        assert!(line.ends_with(" L 640.0 150.0"));
    }

    #[test]
    fn positions_and_values_convert_both_ways() {
        for fc in [20.0, 100.0, 1000.0, 12_345.0, 20_000.0] {
            assert!((fc_at(x_of(fc, 640.0), 640.0) - fc).abs() < 1e-6 * fc);
        }
        for db in [-12.0, -3.5, 0.0, 6.0, 12.0] {
            assert!((gain_at(y_of(db, 300.0), 300.0) - db).abs() < 1e-9);
        }
    }

    #[test]
    fn handle_positions_match_the_curve_grid() {
        assert_eq!(x_of(20.0, 1000.0), 0.0);
        assert!((x_of(20_000.0, 1000.0) - 1000.0).abs() < 1e-9);
        assert_eq!(y_of(0.0, 240.0), 120.0);
        assert_eq!(y_of(12.0, 240.0), 0.0);
        assert_eq!(y_of(40.0, 240.0), 0.0);
    }

    #[test]
    fn a_curve_flows_from_one_shape_to_the_other() {
        let (flat, bass) = (levels(&[]), levels(&[Filter::new(FilterKind::LowShelf, 100.0, 6.0, 0.7)]));
        assert_eq!(between(&flat, &bass, 0.0), flat);
        assert_eq!(between(&flat, &bass, 1.0), bass);
        let half = between(&flat, &bass, 0.5);
        assert!(half[0] > 0.1 && half[0] < bass[0], "{}", half[0]);
        // Перша крива: переходити нема звідки.
        assert_eq!(between(&[], &bass, 0.0), bass);
    }

    #[test]
    fn unknown_size_falls_back_to_the_default_canvas() {
        assert_eq!(paths(&levels(&[]), 0.0, 0.0), paths(&levels(&[]), WIDTH, HEIGHT));
    }
}
