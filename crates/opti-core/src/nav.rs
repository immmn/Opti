//! Сторінки програми й вибір тієї, що справді відкриється.

/// Усі сторінки в порядку бічної панелі. "appearance" is last: it opens from the button at the
/// bottom of the rail, not from the list of sections, and has no Ctrl shortcut.
pub const PAGES: [&str; 9] = [
    "home",
    "sound",
    "play",
    "clean",
    "tweaks",
    "startup",
    "health",
    "apps",
    "appearance",
];

/// Яка сторінка відкриється на запит `requested`. `sound` — чи встановлено
/// звуковий рушій: без нього сторінки «Звук» немає, і запит веде на головну.
/// `None` — такої сторінки не існує.
pub fn resolve(requested: &str, sound: bool) -> Option<&'static str> {
    let page = PAGES.iter().copied().find(|page| *page == requested)?;
    Some(if page == "sound" && !sound { "home" } else { page })
}

/// Чи має сторінка `page` міряти: відкрита (`current`) і вікно показано (є й не згорнуте).
pub fn watched(current: &str, page: &str, shown: bool) -> bool {
    current == page && shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_only_when_visible() {
        assert!(watched("home", "home", true));
        assert!(!watched("home", "home", false));
        assert!(!watched("clean", "home", true));
    }

    #[test]
    fn sound_page_needs_the_engine() {
        assert_eq!(resolve("sound", true), Some("sound"));
        assert_eq!(resolve("sound", false), Some("home"));
    }

    #[test]
    fn other_pages_do_not_depend_on_the_engine() {
        assert_eq!(resolve("play", false), Some("play"));
    }

    #[test]
    fn startup_health_and_programs_follow_the_tweaks() {
        assert_eq!((PAGES[5], PAGES[6], PAGES[7]), ("startup", "health", "apps"));
        // Removed pages: a remembered one is not a page any more.
        for gone in ["display", "procs", "disk", "net"] {
            assert_eq!(resolve(gone, false), None, "{gone}");
        }
    }

    #[test]
    fn appearance_page_exists() {
        assert_eq!(resolve("appearance", false), Some("appearance"));
        // Not a rail list item: it sits last, after the numbered sections.
        assert_eq!(PAGES.last(), Some(&"appearance"));
    }

    #[test]
    fn unknown_page_is_none() {
        assert_eq!(resolve("bogus", true), None);
    }
}
