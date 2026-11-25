//! Monitor modes for the Home page's low refresh rate advice. Reading the modes lives in
//! `opti_win::display`; Opti does not change them.

/// A display mode: resolution and refresh rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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

/// The monitor can do noticeably more than it runs at (144 instead of 60): `Some(best rate)`.
pub fn low_refresh(modes: &[Mode], current: Mode) -> Option<u32> {
    let top = top_rate(modes, current);
    (top >= current.hz + 10 && top > 60).then_some(top)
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
        assert_eq!(rates(&modes, 2560, 1440), vec![144, 120, 60]);
        assert!(rates(&modes, 800, 600).is_empty());
    }

    #[test]
    fn top_rate_stays_at_the_current_resolution() {
        let modes = monitor();
        assert_eq!(top_rate(&modes, m(2560, 1440, 60)), 144, "165 Hz is at another resolution");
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
}
