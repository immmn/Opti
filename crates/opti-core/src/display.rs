//! "Display": choosing among a monitor's modes, the low refresh rate advice and the scale steps.
//! Reading and changing the modes themselves lives in `opti_win::display`.

use crate::play::{Change, Hdr, Refresh, ScreenChange};
use serde::{Deserialize, Serialize};

/// A display mode: resolution and refresh rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

/// Modes as the driver lists them, without repeats (other color depths and scaling give the same
/// mode several times) and without the "default rate" placeholders 0 and 1.
pub fn tidy(mut modes: Vec<Mode>) -> Vec<Mode> {
    modes.retain(|m| m.hz > 1 && m.width > 0 && m.height > 0);
    modes.sort();
    modes.dedup();
    modes
}

/// Resolutions, the largest first.
pub fn sizes(modes: &[Mode]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = modes.iter().map(|m| (m.width, m.height)).collect();
    out.sort_by_key(|&(w, h)| (std::cmp::Reverse(u64::from(w) * u64::from(h)), std::cmp::Reverse(w)));
    out.dedup();
    out
}

/// Refresh rates at this resolution, the highest first.
pub fn rates(modes: &[Mode], width: u32, height: u32) -> Vec<u32> {
    let mut out: Vec<u32> = modes.iter().filter(|m| m.width == width && m.height == height).map(|m| m.hz).collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out.dedup();
    out
}

/// The highest rate at the current resolution (the current one if the list has nothing better).
pub fn top_rate(modes: &[Mode], current: Mode) -> u32 {
    rates(modes, current.width, current.height).first().copied().unwrap_or(current.hz).max(current.hz)
}

/// The lowest rate at the current resolution.
pub fn bottom_rate(modes: &[Mode], current: Mode) -> u32 {
    rates(modes, current.width, current.height).last().copied().unwrap_or(current.hz).min(current.hz)
}

/// The monitor can do noticeably more than it runs at (144 instead of 60): `Some(best rate)`.
pub fn low_refresh(modes: &[Mode], current: Mode) -> Option<u32> {
    let top = top_rate(modes, current);
    (top >= current.hz + 10 && top > 60).then_some(top)
}

/// What a scene needs to know about a monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// Stable key (device path).
    pub key: String,
    pub current: Mode,
    pub modes: Vec<Mode>,
    /// `None` — no HDR.
    pub hdr: Option<bool>,
}

/// What a scene changes on each monitor: the rate at the current resolution and HDR where the
/// monitor can do it. Monitors already as wanted are left out.
pub fn scene_changes(screens: &[Screen], refresh: Refresh, hdr: Hdr) -> Vec<ScreenChange> {
    screens
        .iter()
        .filter_map(|s| {
            let target = match refresh {
                Refresh::Keep => None,
                Refresh::Max => Some(top_rate(&s.modes, s.current)),
                Refresh::Min => Some(bottom_rate(&s.modes, s.current)),
            };
            let hz = target.filter(|&t| t != s.current.hz).map(|after| Change { before: s.current.hz, after });
            let hdr = match (hdr.wanted(), s.hdr) {
                (Some(want), Some(now)) if want != now => Some(Change { before: now, after: want }),
                _ => None,
            };
            (hz.is_some() || hdr.is_some()).then(|| ScreenChange { monitor: s.key.clone(), hz, hdr })
        })
        .collect()
}

/// Where to return each monitor when a scene ends: (key, rate, HDR). Only what is still as the
/// scene left it; monitors no longer connected are skipped.
pub fn undo_targets(changes: &[ScreenChange], screens: &[Screen]) -> Vec<(String, Option<u32>, Option<bool>)> {
    changes
        .iter()
        .filter_map(|c| {
            let s = screens.iter().find(|s| s.key == c.monitor)?;
            let hz = c.hz.as_ref().and_then(|h| h.back(&s.current.hz));
            let hdr = match (&c.hdr, s.hdr) {
                (Some(h), Some(now)) => h.back(&now),
                _ => None,
            };
            (hz.is_some() || hdr.is_some()).then(|| (c.monitor.clone(), hz, hdr))
        })
        .collect()
}

/// Translation key of a connection type (`DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY`).
pub fn connection_key(tech: u32) -> &'static str {
    match tech {
        0 => "display.conn.vga",
        4 => "display.conn.dvi",
        5 => "display.conn.hdmi",
        10 => "display.conn.dp",
        // LVDS, embedded DisplayPort, embedded UDI and "internal" are a laptop's own screen.
        6 | 11 | 13 | 0x8000_0000 => "display.conn.internal",
        15 => "display.conn.wireless",
        _ => "display.conn.other",
    }
}

/// Scale steps of Windows, in percent.
pub const SCALES: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];

/// The scale of a monitor as Windows counts it: steps relative to the recommended one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    /// Steps from the recommended down to 100 % (zero or negative).
    pub min_rel: i32,
    pub cur_rel: i32,
    /// Steps up to the largest allowed one.
    pub max_rel: i32,
}

impl Scale {
    fn index(&self, rel: i32) -> Option<usize> {
        usize::try_from(rel - self.min_rel).ok().filter(|&i| i < SCALES.len())
    }

    /// Choices: (relative step, percent), from 100 %.
    pub fn options(&self) -> Vec<(i32, u32)> {
        (self.min_rel..=self.max_rel).filter_map(|rel| self.index(rel).map(|i| (rel, SCALES[i]))).collect()
    }

    pub fn current(&self) -> Option<u32> {
        self.index(self.cur_rel).map(|i| SCALES[i])
    }

    pub fn recommended(&self) -> Option<u32> {
        self.index(0).map(|i| SCALES[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(width: u32, height: u32, hz: u32) -> Mode {
        Mode { width, height, hz }
    }

    fn monitor() -> Vec<Mode> {
        tidy(vec![
            m(2560, 1440, 144),
            m(2560, 1440, 60),
            m(2560, 1440, 120),
            m(2560, 1440, 60),
            m(1920, 1080, 165),
            m(1920, 1080, 60),
            m(1280, 720, 60),
            m(1024, 768, 1),
        ])
    }

    #[test]
    fn modes_are_tidied_and_grouped() {
        let modes = monitor();
        assert_eq!(modes.len(), 6);
        assert_eq!(sizes(&modes), vec![(2560, 1440), (1920, 1080), (1280, 720)]);
        assert_eq!(rates(&modes, 2560, 1440), vec![144, 120, 60]);
        assert!(rates(&modes, 800, 600).is_empty());
    }

    #[test]
    fn top_and_bottom_rates_stay_at_the_current_resolution() {
        let modes = monitor();
        assert_eq!(top_rate(&modes, m(2560, 1440, 60)), 144, "165 Hz is at another resolution");
        assert_eq!(bottom_rate(&modes, m(2560, 1440, 144)), 60);
        assert_eq!(top_rate(&[], m(1920, 1080, 75)), 75, "nothing listed — the current rate");
    }

    #[test]
    fn advice_needs_ten_hertz_more_and_more_than_sixty() {
        let modes = monitor();
        assert_eq!(low_refresh(&modes, m(2560, 1440, 60)), Some(144));
        assert_eq!(low_refresh(&modes, m(2560, 1440, 144)), None);
        assert_eq!(low_refresh(&modes, m(1280, 720, 60)), None);
        let close = tidy(vec![m(1920, 1080, 60), m(1920, 1080, 65)]);
        assert_eq!(low_refresh(&close, m(1920, 1080, 60)), None, "5 Hz is not worth it");
        let sixty = tidy(vec![m(1920, 1080, 50), m(1920, 1080, 60)]);
        assert_eq!(low_refresh(&sixty, m(1920, 1080, 50)), None, "60 Hz is not an upgrade worth advice");
    }

    fn screen(key: &str, hz: u32, hdr: Option<bool>) -> Screen {
        Screen { key: key.into(), current: m(2560, 1440, hz), modes: monitor(), hdr }
    }

    #[test]
    fn scene_changes_only_what_differs() {
        let screens = [screen("A", 60, Some(false)), screen("B", 144, None)];
        let max = scene_changes(&screens, Refresh::Max, Hdr::On);
        assert_eq!(max.len(), 1, "B is already at its best rate and has no HDR");
        assert_eq!(max[0].hz, Some(Change { before: 60, after: 144 }));
        assert_eq!(max[0].hdr, Some(Change { before: false, after: true }));
        let min = scene_changes(&screens, Refresh::Min, Hdr::Keep);
        assert_eq!(min.iter().map(|c| (c.monitor.as_str(), c.hz.clone().map(|h| h.after))).collect::<Vec<_>>(), [("B", Some(60))]);
        assert!(scene_changes(&screens, Refresh::Keep, Hdr::Off).is_empty());
    }

    #[test]
    fn undo_returns_only_untouched_monitors_that_are_still_there() {
        let changes = scene_changes(&[screen("A", 60, Some(false)), screen("B", 144, None)], Refresh::Min, Hdr::On);
        // A: HDR now on (the scene did it), rate unchanged; B: rate 60 (the scene did it).
        let after = [screen("A", 60, Some(true)), screen("B", 60, None)];
        let back = undo_targets(&changes, &after);
        assert_eq!(back, vec![("A".to_string(), None, Some(false)), ("B".to_string(), Some(144), None)]);
        // B was set to 120 by hand, A is unplugged: nothing to return.
        assert!(undo_targets(&changes, &[screen("B", 120, None)]).is_empty());
    }

    #[test]
    fn connections_have_names() {
        assert_eq!(connection_key(5), "display.conn.hdmi");
        assert_eq!(connection_key(10), "display.conn.dp");
        assert_eq!(connection_key(0x8000_0000), "display.conn.internal");
        assert_eq!(connection_key(11), "display.conn.internal");
        assert_eq!(connection_key(0xFFFF_FFFF), "display.conn.other");
    }

    #[test]
    fn scale_steps_are_relative_to_the_recommended_one() {
        // Recommended 150 % (two steps above 100 %), now 125 %, up to 225 %.
        let s = Scale { min_rel: -2, cur_rel: -1, max_rel: 3 };
        assert_eq!(s.options(), vec![(-2, 100), (-1, 125), (0, 150), (1, 175), (2, 200), (3, 225)]);
        assert_eq!(s.current(), Some(125));
        assert_eq!(s.recommended(), Some(150));
        let odd = Scale { min_rel: 0, cur_rel: 20, max_rel: 20 };
        assert_eq!(odd.current(), None);
        assert_eq!(odd.options().len(), SCALES.len());
    }
}
