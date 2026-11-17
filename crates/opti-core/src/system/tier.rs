//! Рівень ресурсів (розділ 4.2 плану): скільки програма може собі дозволити на цьому ПК.

use super::GB;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Lite,
    Standard,
    Max,
}

/// Графік завжди показує дві хвилини; змінюється лише частота точок.
const WINDOW_SECS: u64 = 120;

impl Tier {
    /// За обсягом пам'яті й кількістю логічних ядер.
    pub fn detect(ram_total: u64, cores: usize) -> Tier {
        if ram_total < 4 * GB + GB / 2 || cores <= 2 {
            Tier::Lite
        } else if ram_total >= 15 * GB + GB / 2 && cores >= 6 {
            Tier::Max
        } else {
            Tier::Standard
        }
    }

    /// Як часто оновлювати живі показники.
    pub fn interval(self) -> Duration {
        Duration::from_millis(match self {
            Tier::Lite => 2000,
            Tier::Standard => 1000,
            Tier::Max => 500,
        })
    }

    /// Скільки точок тримати в історії графіка.
    pub fn history_len(self) -> usize {
        (WINDOW_SECS * 1000 / self.interval().as_millis() as u64) as usize
    }

    /// Скільки потоків віддати скануванню диска: Lite — один, Standard — половину ядер, Max — усі.
    pub fn scan_threads(self, cores: usize) -> usize {
        match self {
            Tier::Lite => 1,
            Tier::Standard => (cores / 2).max(1),
            Tier::Max => cores.max(1),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tier::Lite => "tier.lite",
            Tier::Standard => "tier.standard",
            Tier::Max => "tier.max",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_machines_get_lite() {
        assert_eq!(Tier::detect(4 * GB, 8), Tier::Lite);
        assert_eq!(Tier::detect(16 * GB, 2), Tier::Lite);
    }

    #[test]
    fn strong_machines_get_max() {
        // 16 ГБ у Windows видно як ~15.8 ГБ — це все одно «16».
        assert_eq!(Tier::detect(16 * GB - GB / 4, 12), Tier::Max);
        assert_eq!(Tier::detect(32 * GB, 6), Tier::Max);
    }

    #[test]
    fn everything_else_is_standard() {
        assert_eq!(Tier::detect(8 * GB, 4), Tier::Standard);
        assert_eq!(Tier::detect(16 * GB, 4), Tier::Standard);
    }

    #[test]
    fn scan_threads_follow_the_tier() {
        assert_eq!(Tier::Lite.scan_threads(8), 1);
        assert_eq!(Tier::Standard.scan_threads(8), 4);
        assert_eq!(Tier::Standard.scan_threads(1), 1);
        assert_eq!(Tier::Max.scan_threads(8), 8);
    }

    #[test]
    fn every_tier_shows_two_minutes() {
        for tier in [Tier::Lite, Tier::Standard, Tier::Max] {
            assert_eq!(tier.history_len() as u128 * tier.interval().as_millis(), 120_000);
        }
    }
}
