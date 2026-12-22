//! Рекомендації для Головної: що варто зробити, від найважливішого.

use super::{Snapshot, GB};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Проблема, яка відчутно гальмує або загрожує.
    Warn,
    /// Корисно знати.
    Info,
    /// Усе гаразд.
    Ok,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Advice {
    LowDisk {
        letter: char,
        free: u64,
    },
    RamFull {
        pct: f64,
    },
    PowerSaver,
    Uptime {
        secs: u64,
    },
    Startup {
        count: u32,
    },
    Junk {
        bytes: u64,
    },
    SmallRam {
        total: u64,
    },
    Tweaks {
        pending: u32,
    },
    NoSoundEngine,
    /// A monitor runs at a lower refresh rate than it can (`hz` now, `max` possible).
    LowRefresh {
        hz: u32,
        max: u32,
    },
    /// Updates wait for installed programs.
    Updates {
        count: u32,
    },
    AllGood,
}

impl Advice {
    pub fn level(&self) -> Level {
        match self {
            Advice::LowDisk { .. }
            | Advice::RamFull { .. }
            | Advice::PowerSaver
            | Advice::Uptime { .. }
            | Advice::LowRefresh { .. } => Level::Warn,
            Advice::Startup { .. }
            | Advice::Junk { .. }
            | Advice::SmallRam { .. }
            | Advice::Tweaks { .. }
            | Advice::Updates { .. }
            | Advice::NoSoundEngine => Level::Info,
            Advice::AllGood => Level::Ok,
        }
    }

    /// Ключ перекладу тексту поради (з підстановками `{…}`).
    pub fn key(&self) -> &'static str {
        match self {
            Advice::LowDisk { .. } => "advice.low_disk",
            Advice::RamFull { .. } => "advice.ram_full",
            Advice::PowerSaver => "advice.power_saver",
            Advice::Uptime { .. } => "advice.uptime",
            Advice::Startup { .. } => "advice.startup",
            Advice::Junk { .. } => "advice.junk",
            Advice::SmallRam { .. } => "advice.small_ram",
            Advice::Tweaks { .. } => "advice.tweaks",
            Advice::NoSoundEngine => "advice.no_engine",
            Advice::LowRefresh { .. } => "advice.low_refresh",
            Advice::Updates { .. } => "advice.updates",
            Advice::AllGood => "advice.all_good",
        }
    }

    /// Розділ програми, де це виправляється (якщо вже є), or a Windows settings page (`ms-settings:`).
    pub fn page(&self) -> Option<&'static str> {
        match self {
            Advice::NoSoundEngine => None,
            Advice::LowDisk { .. } | Advice::Junk { .. } => Some("clean"),
            Advice::Startup { .. } => Some("startup"),
            Advice::Tweaks { .. } => Some("tweaks"),
            Advice::LowRefresh { .. } => Some("ms-settings:display"),
            Advice::Updates { .. } => Some("apps"),
            _ => None,
        }
    }
}

pub fn recommendations(s: &Snapshot) -> Vec<Advice> {
    let mut out = Vec::new();
    for d in &s.drives {
        if d.low() {
            out.push(Advice::LowDisk { letter: d.letter, free: d.free });
        }
    }
    if s.ram_used_pct >= 85.0 {
        out.push(Advice::RamFull { pct: s.ram_used_pct });
    }
    if s.power_saver {
        out.push(Advice::PowerSaver);
    }
    if s.uptime_secs > 7 * 86_400 {
        out.push(Advice::Uptime { secs: s.uptime_secs });
    }
    if let Some(count) = s.startup_enabled.filter(|&c| c > 10) {
        out.push(Advice::Startup { count });
    }
    if let Some(bytes) = s.junk_bytes.filter(|&b| b >= GB) {
        out.push(Advice::Junk { bytes });
    }
    if let Some((applied, total)) = s.tweaks.filter(|(a, t)| a < t) {
        out.push(Advice::Tweaks { pending: total - applied });
    }
    if s.ram_total > 0 && s.ram_total < 7 * GB + GB / 2 {
        out.push(Advice::SmallRam { total: s.ram_total });
    }
    if let Some((hz, max)) = s.low_refresh {
        out.push(Advice::LowRefresh { hz, max });
    }
    if let Some(count) = s.updates.filter(|&c| c > 0) {
        out.push(Advice::Updates { count });
    }
    if !s.sound_engine {
        out.push(Advice::NoSoundEngine);
    }
    out.sort_by_key(Advice::level); // стабільне: усередині рівня лишається порядок важливості
    if out.is_empty() {
        out.push(Advice::AllGood);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Drive;

    fn calm() -> Snapshot {
        Snapshot {
            ram_total: 16 * GB,
            ram_used_pct: 50.0,
            uptime_secs: 3600,
            drives: vec![Drive { letter: 'C', label: String::new(), total: 500 * GB, free: 200 * GB, system: true }],
            startup_enabled: Some(5),
            junk_bytes: Some(0),
            power_saver: false,
            sound_engine: true,
            tweaks: Some((10, 10)),
            low_refresh: None,
            updates: None,
        }
    }

    #[test]
    fn calm_system_says_all_good() {
        assert_eq!(recommendations(&calm()), vec![Advice::AllGood]);
    }

    #[test]
    fn every_drive_that_is_almost_full_is_reported() {
        let mut s = calm();
        s.drives.push(Drive { letter: 'D', label: String::new(), total: 1000 * GB, free: 50 * GB, system: false });
        s.drives.push(Drive { letter: 'E', label: String::new(), total: 100 * GB, free: 9 * GB, system: false });
        let r = recommendations(&s);
        assert_eq!(
            r,
            vec![Advice::LowDisk { letter: 'D', free: 50 * GB }, Advice::LowDisk { letter: 'E', free: 9 * GB }]
        );
    }

    #[test]
    fn small_empty_and_huge_drives_are_not_low() {
        let drive = |total: u64, free: u64| {
            let mut s = calm();
            s.drives =
                vec![Drive { letter: 'D', label: String::new(), total: total * GB, free: free * GB, system: false }];
            recommendations(&s)
        };
        assert_eq!(drive(10, 9), vec![Advice::AllGood]);
        assert_eq!(drive(4000, 380), vec![Advice::AllGood]);
        assert_eq!(drive(4000, 60), vec![Advice::LowDisk { letter: 'D', free: 60 * GB }]);
        assert_eq!(drive(100, 14), vec![Advice::LowDisk { letter: 'D', free: 14 * GB }]);
    }

    #[test]
    fn warnings_come_before_information() {
        let mut s = calm();
        s.sound_engine = false;
        s.uptime_secs = 10 * 86_400;
        let r = recommendations(&s);
        assert_eq!(r[0], Advice::Uptime { secs: 10 * 86_400 });
        assert_eq!(r[1], Advice::NoSoundEngine);
        assert_eq!(r[1].page(), None);
    }

    #[test]
    fn pending_recommended_tweaks_are_suggested() {
        let mut s = calm();
        s.tweaks = Some((7, 10));
        assert_eq!(recommendations(&s), vec![Advice::Tweaks { pending: 3 }]);
        assert_eq!(Advice::Tweaks { pending: 3 }.page(), Some("tweaks"));
    }

    #[test]
    fn advice_leads_to_the_page_that_fixes_it() {
        assert_eq!(Advice::Junk { bytes: GB }.page(), Some("clean"));
        assert_eq!(Advice::LowDisk { letter: 'C', free: GB }.page(), Some("clean"));
        assert_eq!(Advice::Startup { count: 20 }.page(), Some("startup"));
        assert_eq!(Advice::Uptime { secs: 1 }.page(), None);
    }

    #[test]
    fn thresholds_match_the_python_version() {
        let mut s = calm();
        s.startup_enabled = Some(10);
        s.junk_bytes = Some(GB - 1);
        s.ram_used_pct = 84.9;
        s.ram_total = 8 * GB;
        assert_eq!(recommendations(&s), vec![Advice::AllGood]);
        s.startup_enabled = Some(11);
        s.junk_bytes = Some(GB);
        s.ram_used_pct = 85.0;
        s.ram_total = 4 * GB;
        let r = recommendations(&s);
        assert_eq!(r.len(), 4);
        assert!(r.contains(&Advice::SmallRam { total: 4 * GB }));
    }

    #[test]
    fn low_refresh_warns_and_updates_inform() {
        let mut s = calm();
        s.low_refresh = Some((60, 144));
        s.updates = Some(4);
        let r = recommendations(&s);
        assert_eq!(r, vec![Advice::LowRefresh { hz: 60, max: 144 }, Advice::Updates { count: 4 }]);
        assert_eq!((r[0].page(), r[1].page()), (Some("ms-settings:display"), Some("apps")));
        s.low_refresh = None;
        s.updates = Some(0);
        assert_eq!(recommendations(&s), vec![Advice::AllGood]);
    }

    #[test]
    fn unknown_values_produce_no_advice() {
        let mut s = calm();
        s.startup_enabled = None;
        s.junk_bytes = None;
        s.ram_total = 0;
        assert_eq!(recommendations(&s), vec![Advice::AllGood]);
    }
}
