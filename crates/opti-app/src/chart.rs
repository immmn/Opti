//! Графік показника й шкала оцінки як SVG-шляхи для елемента `Path`.

use std::fmt::Write;

/// Графік історії: (лінія, заливка, значення в частках висоти 0–1 для підказки).
///
/// Точки розкладено за повною довжиною історії (`capacity`): поки її ще не набрано,
/// графік росте від правого краю, а «зараз» завжди праворуч.
pub fn series(values: &[f64], capacity: usize, ceiling: f64, width: f64, height: f64) -> (String, String, Vec<f32>) {
    let normalized: Vec<f32> =
        values.iter().map(|v| if ceiling > 0.0 { (v / ceiling).clamp(0.0, 1.0) as f32 } else { 0.0 }).collect();
    if values.is_empty() || width < 2.0 || height < 2.0 {
        return (String::new(), String::new(), normalized);
    }
    let capacity = capacity.max(values.len()).max(2);
    let offset = capacity - values.len();
    let x_of = |i: usize| width * (offset + i) as f64 / (capacity - 1) as f64;
    let mut line = String::with_capacity(values.len() * 16);
    for (i, v) in normalized.iter().enumerate() {
        let y = height * (1.0 - f64::from(*v));
        let _ = write!(line, "{}{:.1} {y:.1}", if i == 0 { "M " } else { " L " }, x_of(i));
    }
    // Одна точка — ще не лінія: продовжуємо її до правого краю.
    if values.len() == 1 {
        let y = height * (1.0 - f64::from(normalized[0]));
        let _ = write!(line, " L {width:.1} {y:.1}");
    }
    let first = x_of(0);
    let area = format!("{line} L {width:.1} {height:.1} L {first:.1} {height:.1} Z");
    (line, area, normalized)
}

/// Вертикальні риски на всю висоту в точках, де `flags` — `true` (втрати пінгу). Точки розкладено
/// так само, як у [`series`].
pub fn marks(flags: &[bool], capacity: usize, width: f64, height: f64) -> String {
    let capacity = capacity.max(flags.len()).max(2);
    let offset = capacity - flags.len();
    let mut out = String::new();
    for (i, _) in flags.iter().enumerate().filter(|(_, on)| **on) {
        let x = width * (offset + i) as f64 / (capacity - 1) as f64;
        let _ = write!(out, "{}M {x:.1} 0.0 L {x:.1} {height:.1}", if out.is_empty() { "" } else { " " });
    }
    out
}

/// Шкала з рисок по колу (як «Total Revenue» на макеті): (засвічені, решта).
/// Дуга — 300°, розрив унизу.
pub fn gauge(score: u8, size: f64, ticks: usize) -> (String, String) {
    let ticks = ticks.max(2);
    let center = size / 2.0;
    let outer = size / 2.0 - 2.0;
    let inner = outer - size * 0.09;
    let lit = (f64::from(score.min(100)) / 100.0 * ticks as f64).round() as usize;
    let (mut on, mut off) = (String::new(), String::new());
    for k in 0..ticks {
        let angle = (-150.0 + 300.0 * k as f64 / (ticks - 1) as f64).to_radians();
        let (sin, cos) = angle.sin_cos();
        let target = if k < lit { &mut on } else { &mut off };
        let _ = write!(
            target,
            "M {:.1} {:.1} L {:.1} {:.1} ",
            center + inner * sin,
            center - inner * cos,
            center + outer * sin,
            center - outer * cos
        );
    }
    (on.trim_end().to_string(), off.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_history_spans_the_whole_width() {
        let (line, area, points) = series(&[0.0, 50.0, 100.0], 3, 100.0, 200.0, 100.0);
        assert_eq!(line, "M 0.0 100.0 L 100.0 50.0 L 200.0 0.0");
        assert!(area.ends_with(" L 200.0 100.0 L 0.0 100.0 Z"));
        assert_eq!(points, vec![0.0, 0.5, 1.0]);
    }

    #[test]
    fn short_history_grows_from_the_right() {
        let (line, _, _) = series(&[10.0, 20.0], 5, 100.0, 400.0, 100.0);
        assert!(line.starts_with("M 300.0 "), "{line}");
        assert!(line.contains(" L 400.0 "), "{line}");
    }

    #[test]
    fn single_point_is_drawn_to_the_edge() {
        let (line, _, _) = series(&[25.0], 10, 100.0, 90.0, 40.0);
        assert_eq!(line, "M 90.0 30.0 L 90.0 30.0");
    }

    #[test]
    fn values_above_the_ceiling_stay_on_the_canvas() {
        let (_, _, points) = series(&[250.0, -5.0], 2, 100.0, 10.0, 10.0);
        assert_eq!(points, vec![1.0, 0.0]);
    }

    #[test]
    fn empty_or_unlaid_chart_draws_nothing() {
        assert_eq!(series(&[], 10, 100.0, 100.0, 100.0).0, "");
        assert_eq!(series(&[1.0], 10, 100.0, 0.0, 0.0).0, "");
    }

    #[test]
    fn marks_line_up_with_the_series() {
        assert_eq!(
            marks(&[false, true, false, true], 5, 400.0, 40.0),
            "M 200.0 0.0 L 200.0 40.0 M 400.0 0.0 L 400.0 40.0"
        );
        assert_eq!(marks(&[false, false], 5, 400.0, 40.0), "");
    }

    #[test]
    fn gauge_lights_ticks_in_proportion_to_the_score() {
        let count = |path: &str| path.matches('M').count();
        let (on, off) = gauge(70, 200.0, 50);
        assert_eq!((count(&on), count(&off)), (35, 15));
        let (on, off) = gauge(0, 200.0, 50);
        assert_eq!((count(&on), count(&off)), (0, 50));
        let (on, off) = gauge(100, 200.0, 50);
        assert_eq!((count(&on), count(&off)), (50, 0));
    }

    #[test]
    fn gauge_ticks_stay_inside_the_box() {
        let (on, off) = gauge(50, 180.0, 40);
        for number in format!("{on} {off}").split_whitespace().filter_map(|t| t.parse::<f64>().ok()) {
            assert!((0.0..=180.0).contains(&number), "{number}");
        }
    }
}
