//! Історія показника для графіка: кільцевий буфер фіксованої довжини.

use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct History {
    values: VecDeque<f64>,
    capacity: usize,
}

impl History {
    pub fn new(capacity: usize) -> Self {
        History { values: VecDeque::with_capacity(capacity.max(1)), capacity: capacity.max(1) }
    }

    pub fn push(&mut self, value: f64) {
        if self.values.len() == self.capacity {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn last(&self) -> Option<f64> {
        self.values.back().copied()
    }

    pub fn values(&self) -> impl Iterator<Item = f64> + '_ {
        self.values.iter().copied()
    }

    pub fn max(&self) -> f64 {
        self.values.iter().copied().fold(0.0, f64::max)
    }

    /// Середнє за останні `n` значень.
    pub fn average(&self, n: usize) -> Option<f64> {
        let n = n.min(self.values.len());
        if n == 0 {
            return None;
        }
        Some(self.values.iter().rev().take(n).sum::<f64>() / n as f64)
    }
}

/// Верхня межа графіка: «кругле» число не менше за максимум, щоб пік не впирався в край.
/// Для відсотків — завжди 100.
pub fn nice_ceiling(max: f64) -> f64 {
    if max <= 0.0 {
        return 1.0;
    }
    let magnitude = 10f64.powf(max.log10().floor());
    for step in [1.0, 2.0, 2.5, 5.0, 10.0] {
        let candidate = step * magnitude;
        if candidate >= max * 1.1 {
            return candidate;
        }
    }
    10.0 * magnitude
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oldest_values_drop_out_when_full() {
        let mut h = History::new(3);
        for v in 1..=5 {
            h.push(f64::from(v));
        }
        assert_eq!(h.values().collect::<Vec<_>>(), vec![3.0, 4.0, 5.0]);
        assert_eq!(h.last(), Some(5.0));
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn average_uses_the_most_recent_values() {
        let mut h = History::new(10);
        for v in [10.0, 20.0, 30.0, 40.0] {
            h.push(v);
        }
        assert_eq!(h.average(2), Some(35.0));
        assert_eq!(h.average(100), Some(25.0));
        assert_eq!(History::new(5).average(3), None);
    }

    #[test]
    fn ceiling_leaves_headroom_above_the_peak() {
        assert_eq!(nice_ceiling(0.0), 1.0);
        assert_eq!(nice_ceiling(9.0), 10.0);
        assert_eq!(nice_ceiling(10.0), 20.0);
        assert_eq!(nice_ceiling(42.0), 50.0);
        assert_eq!(nice_ceiling(1_300_000.0), 2_000_000.0);
    }

    #[test]
    fn zero_capacity_is_treated_as_one() {
        let mut h = History::new(0);
        h.push(1.0);
        h.push(2.0);
        assert_eq!(h.values().collect::<Vec<_>>(), vec![2.0]);
    }
}
