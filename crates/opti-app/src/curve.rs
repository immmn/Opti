//! Крива частотної характеристики як SVG-шлях для елемента `Path`.

use opti_core::audio::filter::log_grid;
use opti_core::audio::{response_db, Filter};
use std::fmt::Write;

/// Розмір, якщо справжній ще невідомий (вікно не розкладено).
pub const WIDTH: f64 = 1000.0;
pub const HEIGHT: f64 = 240.0;
/// Половина вертикального діапазону: верх полотна — +12 дБ, низ — −12 дБ.
const RANGE_DB: f64 = 12.0;
const POINTS: usize = 140;

/// Повертає (лінія, заливка під лінією) для фільтрів пресета на полотні `width`×`height`.
///
/// Шлях будується в справжніх пікселях області: `Path` у Slint масштабує шлях зі
/// збереженням пропорцій, тож фіксоване полотно не збігалося б із сіткою децибелів.
pub fn paths(filters: &[Filter], width: f64, height: f64) -> (String, String) {
    let (width, height) = if width < 2.0 || height < 2.0 { (WIDTH, HEIGHT) } else { (width, height) };
    let mut line = String::with_capacity(POINTS * 16);
    for (i, freq) in log_grid(20.0, 20_000.0, POINTS).enumerate() {
        let x = width * i as f64 / (POINTS - 1) as f64;
        let db = response_db(filters, freq).clamp(-RANGE_DB, RANGE_DB);
        let y = height / 2.0 - db / RANGE_DB * (height / 2.0);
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
        let (line, area) = paths(&[], 1000.0, 240.0);
        assert!(line.starts_with("M 0.0 120.0 L "));
        assert!(line.ends_with(" L 1000.0 120.0"));
        assert!(area.ends_with(" L 1000.0 240.0 L 0 240.0 Z"));
    }

    #[test]
    fn boost_moves_the_curve_up() {
        // Вісь Y на екрані спрямована вниз: підсилення — це менше значення.
        let (line, _) = paths(&[Filter::new(FilterKind::LowShelf, 100.0, 6.0, 0.7)], 1000.0, 240.0);
        assert!(line.starts_with("M 0.0 6"), "{}", &line[..24]);
    }

    #[test]
    fn extreme_gain_stays_inside_the_canvas() {
        let (line, _) = paths(&[Filter::new(FilterKind::Peak, 1000.0, 40.0, 1.0)], 1000.0, 240.0);
        assert!(!line.contains('-'));
    }

    #[test]
    fn curve_follows_the_size_of_its_area() {
        let (line, _) = paths(&[], 640.0, 300.0);
        assert!(line.starts_with("M 0.0 150.0"));
        assert!(line.ends_with(" L 640.0 150.0"));
    }

    #[test]
    fn unknown_size_falls_back_to_the_default_canvas() {
        assert_eq!(paths(&[], 0.0, 0.0), paths(&[], WIDTH, HEIGHT));
    }
}
