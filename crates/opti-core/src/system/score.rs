//! Оцінка стану 0–100 з прозорою розбивкою: з чого складається кожен бал.
//!
//! Ваги ті самі, що в Python-версії Opti. Складника, якого ще немає (сміття до
//! першого підрахунку, оптимізації до появи їхньої вкладки), просто не рахуємо:
//! оцінка нормується на суму наявних.

use super::{Snapshot, GB};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartId {
    Disk,
    Startup,
    Uptime,
    Ram,
    Junk,
    Tweaks,
}

impl PartId {
    /// Ключ перекладу назви складника.
    pub fn key(self) -> &'static str {
        match self {
            PartId::Disk => "score.disk",
            PartId::Startup => "score.startup",
            PartId::Uptime => "score.uptime",
            PartId::Ram => "score.ram",
            PartId::Junk => "score.junk",
            PartId::Tweaks => "score.tweaks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub id: PartId,
    pub got: f64,
    pub max: f64,
}

impl Part {
    /// Частка набраного, 0–1.
    pub fn ratio(&self) -> f64 {
        if self.max > 0.0 {
            self.got / self.max
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Great,
    Good,
    Fair,
    Bad,
}

impl Verdict {
    pub fn key(self) -> &'static str {
        match self {
            Verdict::Great => "score.v.great",
            Verdict::Good => "score.v.good",
            Verdict::Fair => "score.v.fair",
            Verdict::Bad => "score.v.bad",
        }
    }
}

/// 1, якщо `value` не гірше за `good`; 0, якщо не краще за `bad`; між ними — лінійно.
/// Працює в обидва боки: `good` може бути як більшим, так і меншим за `bad`.
pub fn scale(value: f64, good: f64, bad: f64) -> f64 {
    if good == bad {
        return 1.0;
    }
    ((value - bad) / (good - bad)).clamp(0.0, 1.0)
}

pub fn parts(s: &Snapshot) -> Vec<Part> {
    let mut parts = Vec::new();
    if let Some(d) = s.system_drive() {
        let (pct, gb) = (d.free_ratio() * 100.0, d.free as f64 / GB as f64);
        // Від 200 ГБ вільного частка вже не важить: на великому диску порада теж мовчить.
        let k = scale(pct, 25.0, 5.0).max(scale(gb, 200.0, 100.0)).min(scale(gb, 50.0, 10.0));
        parts.push(Part { id: PartId::Disk, got: 25.0 * k, max: 25.0 });
    }
    if let Some(count) = s.startup_enabled {
        parts.push(Part { id: PartId::Startup, got: 20.0 * scale(f64::from(count), 5.0, 15.0), max: 20.0 });
    }
    let days = s.uptime_secs as f64 / 86_400.0;
    parts.push(Part { id: PartId::Uptime, got: 10.0 * scale(days, 3.0, 14.0), max: 10.0 });
    parts.push(Part { id: PartId::Ram, got: 10.0 * scale(s.ram_used_pct, 60.0, 92.0), max: 10.0 });
    // Вага й формула — як у Python-версії: частка застосованих рекомендованих.
    if let Some((applied, total)) = s.tweaks.filter(|(_, total)| *total > 0) {
        parts.push(Part { id: PartId::Tweaks, got: 25.0 * f64::from(applied) / f64::from(total), max: 25.0 });
    }
    if let Some(junk) = s.junk_bytes {
        parts.push(Part { id: PartId::Junk, got: 10.0 * scale(junk as f64 / GB as f64, 0.5, 5.0), max: 10.0 });
    }
    parts
}

/// Оцінка 0–100.
pub fn value(parts: &[Part]) -> u8 {
    let max: f64 = parts.iter().map(|p| p.max).sum();
    if max <= 0.0 {
        return 0;
    }
    (100.0 * parts.iter().map(|p| p.got).sum::<f64>() / max).round().clamp(0.0, 100.0) as u8
}

pub fn verdict(score: u8) -> Verdict {
    match score {
        85.. => Verdict::Great,
        65..=84 => Verdict::Good,
        45..=64 => Verdict::Fair,
        _ => Verdict::Bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Drive;

    fn healthy() -> Snapshot {
        Snapshot {
            ram_total: 32 * GB,
            ram_used_pct: 40.0,
            uptime_secs: 3600,
            drives: vec![Drive { letter: 'C', label: String::new(), total: 500 * GB, free: 200 * GB, system: true }],
            startup_enabled: Some(4),
            junk_bytes: Some(100 * 1024 * 1024),
            power_saver: false,
            sound_engine: true,
            tweaks: None,
            low_refresh: None,
            updates: None,
        }
    }

    #[test]
    fn scale_works_in_both_directions() {
        assert_eq!(scale(30.0, 25.0, 5.0), 1.0);
        assert_eq!(scale(15.0, 25.0, 5.0), 0.5);
        assert_eq!(scale(1.0, 25.0, 5.0), 0.0);
        assert_eq!(scale(10.0, 5.0, 15.0), 0.5);
        assert_eq!(scale(3.0, 5.0, 5.0), 1.0);
    }

    #[test]
    fn healthy_pc_scores_full_marks() {
        let p = parts(&healthy());
        assert_eq!(p.len(), 5);
        assert_eq!(value(&p), 100);
        assert_eq!(verdict(value(&p)), Verdict::Great);
    }

    #[test]
    fn full_disk_and_long_uptime_pull_the_score_down() {
        let mut s = healthy();
        s.drives[0].free = 4 * GB; // < 1 %
        s.uptime_secs = 20 * 86_400;
        let score = value(&parts(&s));
        // Втрачено диск (25) і час роботи (10): 40 з 75 → 53.
        assert_eq!(score, 53);
        assert_eq!(verdict(score), Verdict::Fair);
    }

    #[test]
    fn missing_parts_are_left_out_instead_of_counting_as_zero() {
        let mut s = healthy();
        s.junk_bytes = None;
        s.startup_enabled = None;
        let p = parts(&s);
        assert_eq!(p.len(), 3);
        assert_eq!(value(&p), 100);
    }

    #[test]
    fn disk_needs_both_enough_percent_and_enough_gigabytes() {
        // 30 % вільно, але лише 30 ГБ: обмежує абсолютне значення.
        let mut s = healthy();
        s.drives[0] = Drive { letter: 'C', label: String::new(), total: 100 * GB, free: 30 * GB, system: true };
        let disk = parts(&s)[0];
        assert!((disk.ratio() - 0.5).abs() < 1e-9, "{}", disk.ratio());
    }

    #[test]
    fn a_huge_drive_with_plenty_of_room_is_not_punished_for_its_percent() {
        let mut s = healthy();
        s.drives[0] = Drive { letter: 'C', label: String::new(), total: 4000 * GB, free: 380 * GB, system: true };
        assert_eq!(parts(&s)[0].ratio(), 1.0);
        s.drives[0].free = 60 * GB;
        assert!(parts(&s)[0].ratio() < 0.1);
    }

    #[test]
    fn tweaks_count_in_proportion() {
        let mut s = healthy();
        s.tweaks = Some((5, 10));
        let p = parts(&s);
        let tw = p.iter().find(|p| p.id == PartId::Tweaks).expect("є");
        assert_eq!((tw.got, tw.max), (12.5, 25.0));
        s.tweaks = Some((0, 0));
        assert!(parts(&s).iter().all(|p| p.id != PartId::Tweaks), "нічого рекомендувати — складника немає");
    }

    #[test]
    fn verdict_thresholds() {
        assert_eq!(verdict(85), Verdict::Great);
        assert_eq!(verdict(84), Verdict::Good);
        assert_eq!(verdict(45), Verdict::Fair);
        assert_eq!(verdict(44), Verdict::Bad);
    }

    #[test]
    fn no_parts_means_zero() {
        assert_eq!(value(&[]), 0);
    }
}
