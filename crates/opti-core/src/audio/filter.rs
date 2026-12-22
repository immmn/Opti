//! Фільтри еквалайзера та їхня частотна характеристика.
//!
//! Коефіцієнти — за «Audio EQ Cookbook» (R. Bristow-Johnson): ті самі формули
//! використовує Equalizer APO, тож намальована крива збігається з тим, що чути.

use super::edit::MAX_FC;
use serde::{Deserialize, Serialize};
use std::f64::consts::{LN_2, PI};

/// Частота дискретизації, для якої рахуємо криву. На чутному діапазоні різниця
/// між 44,1 і 48 кГц непомітна.
const SAMPLE_RATE: f64 = 48_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterKind {
    /// Дзвін: підсилює або послаблює смугу навколо `fc`.
    Peak,
    /// Полиця низьких: усе нижче `fc`.
    LowShelf,
    /// Полиця високих: усе вище `fc`.
    HighShelf,
    /// Зрізає все нижче `fc` (гул, вітер).
    HighPass,
    /// Зрізає все вище `fc` (шипіння).
    LowPass,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub kind: FilterKind,
    /// Частота, Гц.
    pub fc: f64,
    /// Підсилення, дБ. Для зрізів не використовується.
    #[serde(default)]
    pub gain: f64,
    /// Добротність: що більша, то вужча смуга.
    #[serde(default = "default_q")]
    pub q: f64,
}

fn default_q() -> f64 {
    std::f64::consts::FRAC_1_SQRT_2
}

impl Filter {
    pub fn new(kind: FilterKind, fc: f64, gain: f64, q: f64) -> Self {
        Self { kind, fc, gain, q }
    }

    /// Добротність смуги завширшки `octaves` октав — те саме, що `BW Oct` в Equalizer APO.
    /// Множник `w0 / sin w0` враховує, як цифровий фільтр звужує смугу на високих частотах.
    pub fn q_of_bandwidth(fc: f64, octaves: f64) -> f64 {
        let w0 = 2.0 * PI * fc.min(MAX_FC) / SAMPLE_RATE;
        1.0 / (2.0 * (LN_2 / 2.0 * octaves * w0 / w0.sin()).sinh())
    }

    /// Чи має фільтр підсилення (зрізи — ні).
    pub fn has_gain(&self) -> bool {
        !matches!(self.kind, FilterKind::HighPass | FilterKind::LowPass)
    }

    /// Нормовані коефіцієнти біквадратного фільтра: ([b0, b1, b2], [a0, a1, a2]).
    fn coefficients(&self) -> ([f64; 3], [f64; 3]) {
        let w0 = 2.0 * PI * self.fc / SAMPLE_RATE;
        let (sin, cos) = w0.sin_cos();
        let q = self.q.max(0.05);
        let alpha = sin / (2.0 * q);
        let a = 10f64.powf(self.gain / 40.0);
        match self.kind {
            FilterKind::Peak => {
                ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a])
            }
            FilterKind::LowShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    [
                        a * ((a + 1.0) - (a - 1.0) * cos + k),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                        a * ((a + 1.0) - (a - 1.0) * cos - k),
                    ],
                    [
                        (a + 1.0) + (a - 1.0) * cos + k,
                        -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                        (a + 1.0) + (a - 1.0) * cos - k,
                    ],
                )
            }
            FilterKind::HighShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    [
                        a * ((a + 1.0) + (a - 1.0) * cos + k),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                        a * ((a + 1.0) + (a - 1.0) * cos - k),
                    ],
                    [
                        (a + 1.0) - (a - 1.0) * cos + k,
                        2.0 * ((a - 1.0) - (a + 1.0) * cos),
                        (a + 1.0) - (a - 1.0) * cos - k,
                    ],
                )
            }
            FilterKind::HighPass => {
                ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            FilterKind::LowPass => {
                ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
        }
    }

    /// Підсилення цього фільтра на частоті `freq`, дБ.
    pub fn response_db(&self, freq: f64) -> f64 {
        db_at(&self.coefficients(), freq)
    }
}

/// Коефіцієнти біквадратного фільтра: ([b0, b1, b2], [a0, a1, a2]).
type Coefficients = ([f64; 3], [f64; 3]);

/// Підсилення фільтра з готовими коефіцієнтами на частоті `freq`, дБ.
fn db_at((b, a): &Coefficients, freq: f64) -> f64 {
    let w = 2.0 * PI * freq / SAMPLE_RATE;
    let (c1, c2) = (w.cos(), (2.0 * w).cos());
    let power = |k: &[f64; 3]| {
        k[0] * k[0] + k[1] * k[1] + k[2] * k[2] + 2.0 * (k[0] * k[1] + k[1] * k[2]) * c1 + 2.0 * k[0] * k[2] * c2
    };
    let (num, den) = (power(b), power(a));
    if num <= 0.0 || den <= 0.0 {
        return -120.0; // нуль передавальної функції: «тиша»
    }
    10.0 * (num / den).log10()
}

/// Набір фільтрів із один раз порахованими коефіцієнтами: для кривої й пошуку піка,
/// де відгук береться в сотнях точок.
pub struct Response(Vec<Coefficients>);

impl Response {
    pub fn new(filters: &[Filter]) -> Self {
        Self(filters.iter().map(Filter::coefficients).collect())
    }

    /// Сумарне підсилення на частоті `freq`, дБ.
    pub fn db(&self, freq: f64) -> f64 {
        self.0.iter().map(|c| db_at(c, freq)).sum()
    }
}

/// Сумарне підсилення всіх фільтрів на частоті `freq`, дБ.
pub fn response_db(filters: &[Filter], freq: f64) -> f64 {
    Response::new(filters).db(freq)
}

/// Логарифмічна сітка частот від `from` до `to` включно.
pub fn log_grid(from: f64, to: f64, points: usize) -> impl Iterator<Item = f64> {
    let steps = points.saturating_sub(1).max(1) as f64;
    let ratio = (to / from).ln();
    (0..points).map(move |i| from * (ratio * i as f64 / steps).exp())
}

/// Попереднє послаблення (Preamp), яке гарантує, що найвищий пік кривої не
/// перевищить 0 дБ, — інакше гучні місця хриплять. Повертає значення ≤ 0,
/// округлене до пів децибела в безпечний бік.
pub fn auto_preamp(filters: &[Filter]) -> f64 {
    let mut grid: Vec<_> = log_grid(20.0, 20_000.0, 256).chain(filters.iter().map(|f| f.fc)).collect();
    grid.sort_unstable_by(f64::total_cmp);
    grid.dedup();
    let response = Response::new(filters);
    let samples: Vec<_> = grid.iter().map(|&f| response.db(f)).collect();
    let mut peak = samples.iter().copied().fold(0.0_f64, f64::max);
    // Сумарний пік може лежати між центрами сусідніх фільтрів.
    for (freq, db) in grid.windows(3).zip(samples.windows(3)) {
        if db[1] < db[0] || db[1] <= db[2] {
            continue;
        }
        let (mut lo, mut hi) = (freq[0], freq[2]);
        for _ in 0..20 {
            let step = (hi - lo) / 3.0;
            let left = response.db(lo + step);
            let right = response.db(hi - step);
            peak = peak.max(left).max(right);
            if left < right {
                lo += step;
            } else {
                hi -= step;
            }
        }
    }
    if peak <= 0.01 {
        return 0.0;
    }
    -((peak * 2.0 - 1e-9).ceil() / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() < eps
    }

    #[test]
    fn peak_reaches_its_gain_at_center_frequency() {
        let f = Filter::new(FilterKind::Peak, 1000.0, 6.0, 1.0);
        assert!(close(f.response_db(1000.0), 6.0, 0.01));
    }

    #[test]
    fn peak_is_flat_far_from_center() {
        let f = Filter::new(FilterKind::Peak, 1000.0, 6.0, 2.0);
        assert!(close(f.response_db(30.0), 0.0, 0.1));
        assert!(close(f.response_db(15_000.0), 0.0, 0.2));
    }

    #[test]
    fn low_shelf_lifts_lows_and_leaves_highs() {
        let f = Filter::new(FilterKind::LowShelf, 100.0, 5.0, 0.7);
        assert!(close(f.response_db(20.0), 5.0, 0.3));
        assert!(close(f.response_db(100.0), 2.5, 0.05));
        assert!(close(f.response_db(5000.0), 0.0, 0.05));
    }

    #[test]
    fn high_shelf_lifts_highs_and_leaves_lows() {
        let f = Filter::new(FilterKind::HighShelf, 8000.0, -4.0, 0.7);
        assert!(close(f.response_db(18_000.0), -4.0, 0.4));
        assert!(close(f.response_db(8000.0), -2.0, 0.05));
        assert!(close(f.response_db(100.0), 0.0, 0.05));
    }

    #[test]
    fn high_pass_is_three_db_down_at_cutoff() {
        let f = Filter::new(FilterKind::HighPass, 80.0, 0.0, std::f64::consts::FRAC_1_SQRT_2);
        assert!(close(f.response_db(80.0), -3.01, 0.05));
        assert!(f.response_db(20.0) < -20.0);
        assert!(close(f.response_db(2000.0), 0.0, 0.05));
    }

    #[test]
    fn prepared_response_equals_the_sum_of_filters() {
        let filters = [
            Filter::new(FilterKind::Peak, 1000.0, 6.0, 1.0),
            Filter::new(FilterKind::LowShelf, 100.0, -5.0, 0.7),
            Filter::new(FilterKind::HighShelf, 8000.0, 4.0, 0.9),
            Filter::new(FilterKind::HighPass, 40.0, 0.0, 0.7),
            Filter::new(FilterKind::LowPass, 16_000.0, 0.0, 0.7),
        ];
        let response = Response::new(&filters);
        for freq in log_grid(20.0, 20_000.0, 256) {
            let direct: f64 = filters.iter().map(|f| f.response_db(freq)).sum();
            assert_eq!(response.db(freq), direct);
            assert_eq!(response_db(&filters, freq), direct);
        }
    }

    #[test]
    fn no_filters_means_flat_response() {
        assert_eq!(response_db(&[], 1000.0), 0.0);
        assert_eq!(auto_preamp(&[]), 0.0);
    }

    #[test]
    fn auto_preamp_catches_a_narrow_peak_between_grid_points() {
        assert_eq!(auto_preamp(&[Filter::new(FilterKind::Peak, 19_200.0, 12.0, 10.0)]), -12.0);
    }

    #[test]
    fn auto_preamp_finds_the_peak_between_two_centers() {
        let filters =
            [Filter::new(FilterKind::Peak, 19_100.0, 6.0, 10.0), Filter::new(FilterKind::Peak, 19_300.0, 6.0, 10.0)];
        let peak = (20..=20_000).map(|hz| response_db(&filters, hz as f64)).fold(0.0, f64::max);
        assert!((0.0..0.5).contains(&(-auto_preamp(&filters) - peak)));
    }

    #[test]
    fn auto_preamp_cancels_the_highest_peak() {
        let filters = [Filter::new(FilterKind::Peak, 1000.0, 5.2, 1.0)];
        assert_eq!(auto_preamp(&filters), -5.5);
    }

    #[test]
    fn auto_preamp_is_zero_when_filters_only_cut() {
        let filters = [Filter::new(FilterKind::Peak, 1000.0, -6.0, 1.0)];
        assert_eq!(auto_preamp(&filters), 0.0);
    }

    #[test]
    fn auto_preamp_accounts_for_overlapping_boosts() {
        let filters =
            [Filter::new(FilterKind::Peak, 1000.0, 3.0, 1.0), Filter::new(FilterKind::Peak, 1100.0, 3.0, 1.0)];
        assert!(auto_preamp(&filters) <= -5.5);
    }

    #[test]
    fn log_grid_covers_both_ends() {
        let grid: Vec<f64> = log_grid(20.0, 20_000.0, 4).collect();
        assert!(close(grid[0], 20.0, 1e-9));
        assert!(close(grid[1], 200.0, 1e-6));
        assert!(close(grid[3], 20_000.0, 1e-6));
    }
}
