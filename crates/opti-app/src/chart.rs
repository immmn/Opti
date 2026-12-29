//! Графік показника й шкала оцінки як SVG-шляхи для елемента `Path`.

use std::fmt::Write;
use std::time::{Duration, Instant};

/// The waves move a quarter of a pixel in this time: more often would not be seen.
pub const FRAME: Duration = Duration::from_millis(33);

/// History as a wave: (line, fill). Rounded, but never above or below the readings around it.
///
/// `span` — how many readings fit in the width; a shorter history grows from the right edge.
/// `behind` — how many readings the right edge is late: from 2 down to 1 until the next reading comes
/// (`late`), so the wave runs like water and its bends never change once seen; 0 — it stands still.
pub fn wave(values: &[f64], span: f64, behind: f64, ceiling: f64, width: f64, height: f64) -> (String, String) {
    let last = values.len().saturating_sub(1);
    if values.is_empty() || width < 2.0 || height < 2.0 {
        return (String::new(), String::new());
    }
    let step = width / (span - 1.0).max(1.0);
    let x = |i: usize| width - ((last - i) as f64 - behind) * step;
    let y: Vec<f64> = share(values, ceiling).iter().map(|v| height * (1.0 - f64::from(*v))).collect();
    // Slopes of a monotone curve: flat at every top and bottom.
    let slope = |i: usize| {
        if i == 0 || i == last {
            return 0.0;
        }
        let (a, b) = (y[i] - y[i - 1], y[i + 1] - y[i]);
        if a * b <= 0.0 {
            0.0
        } else {
            2.0 * a * b / (a + b)
        }
    };
    let mut line = String::with_capacity(values.len() * 40);
    let (mut start, mut end) = (None, x(last).min(width));
    for i in 0..last {
        let (from, to) = (x(i), x(i + 1));
        if to <= 0.0 || from >= width {
            continue;
        }
        // The part of the piece inside the chart.
        let (t0, t1) = (((0.0 - from) / step).max(0.0), ((width - from) / step).min(1.0));
        let (c1, c2) = (y[i] + slope(i) / 3.0, y[i + 1] - slope(i + 1) / 3.0);
        let [y0, y1, y2, y3] = cut([y[i], c1, c2, y[i + 1]], t0, t1);
        let (x0, x3) = (from + t0 * step, from + t1 * step);
        if start.is_none() {
            start = Some(x0);
            let _ = write!(line, "M {x0:.2} {y0:.2}");
        }
        let third = (x3 - x0) / 3.0;
        let _ = write!(line, " C {:.2} {y1:.2} {:.2} {y2:.2} {x3:.2} {y3:.2}", x0 + third, x3 - third);
        end = x3;
    }
    let Some(start) = start else { return (String::new(), String::new()) };
    let area = format!("{line} L {end:.2} {height:.2} L {start:.2} {height:.2} Z");
    (line, area)
}

/// `behind` for a wave: the last reading came at `at`, the next one is due in `every`.
pub fn late(at: Instant, every: Duration) -> f64 {
    2.0 - (at.elapsed().as_secs_f64() / every.as_secs_f64()).min(1.0)
}

/// The piece of a Bezier curve between `t0` and `t1`.
fn cut(p: [f64; 4], t0: f64, t1: f64) -> [f64; 4] {
    // The blossom of the curve: its control points for any interval.
    let at = |a: f64, b: f64, c: f64| {
        let mix = |u: f64, v: f64, t: f64| u + (v - u) * t;
        let (q0, q1, q2) = (mix(p[0], p[1], a), mix(p[1], p[2], a), mix(p[2], p[3], a));
        mix(mix(q0, q1, b), mix(q1, q2, b), c)
    };
    [at(t0, t0, t0), at(t0, t0, t1), at(t0, t1, t1), at(t1, t1, t1)]
}

/// Readings as parts of the ceiling, 0–1.
pub fn share(values: &[f64], ceiling: f64) -> Vec<f32> {
    values.iter().map(|v| if ceiling > 0.0 { (v / ceiling).clamp(0.0, 1.0) as f32 } else { 0.0 }).collect()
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

    fn numbers(path: &str) -> Vec<f64> {
        path.split_whitespace().filter_map(|t| t.parse().ok()).collect()
    }

    #[test]
    fn a_full_history_spans_the_whole_width() {
        let (line, area) = wave(&[0.0, 50.0, 100.0], 3.0, 0.0, 100.0, 200.0, 100.0);
        assert!(line.starts_with("M 0.00 100.00 C "), "{line}");
        assert!(line.contains(" 100.00 50.00 C ") && line.ends_with(" 200.00 0.00"), "{line}");
        assert!(area.ends_with(" L 200.00 100.00 L 0.00 100.00 Z"));
    }

    #[test]
    fn a_short_history_grows_from_the_right() {
        let (line, _) = wave(&[10.0, 20.0], 5.0, 0.0, 100.0, 400.0, 100.0);
        assert!(line.starts_with("M 300.00 90.00 C ") && line.ends_with(" 400.00 80.00"), "{line}");
    }

    /// The end of one step and the start of the next are the same picture.
    #[test]
    fn the_wave_runs_without_a_jump() {
        let values = [10.0, 60.0, 30.0, 80.0, 20.0, 90.0];
        let before = numbers(&wave(&values[..5], 3.0, 1.0, 100.0, 90.0, 100.0).0);
        let after = numbers(&wave(&values, 3.0, 2.0, 100.0, 90.0, 100.0).0);
        assert_eq!(before.len(), after.len());
        for (a, b) in before.iter().zip(&after) {
            assert!((a - b).abs() < 0.02, "{before:?} {after:?}");
        }
    }

    #[test]
    fn the_wave_stays_inside_the_chart_and_between_the_readings() {
        let values = [0.0, 100.0, 100.0, 5.0, 250.0, -5.0, 40.0];
        for behind in [0.0, 1.0, 1.3, 2.0] {
            let n = numbers(&wave(&values, 5.0, behind, 100.0, 90.0, 40.0).0);
            assert!(n.chunks(2).all(|p| (-0.01..=90.01).contains(&p[0]) && (-0.01..=40.01).contains(&p[1])), "{n:?}");
        }
        assert_eq!(share(&[250.0, -5.0], 100.0), [1.0, 0.0]);
    }

    #[test]
    fn nothing_to_draw() {
        assert_eq!(wave(&[], 10.0, 0.0, 100.0, 100.0, 100.0).0, "");
        assert_eq!(wave(&[1.0], 10.0, 0.0, 100.0, 90.0, 40.0).0, "");
        assert_eq!(wave(&[1.0, 2.0], 10.0, 0.0, 100.0, 0.0, 0.0).0, "");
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
