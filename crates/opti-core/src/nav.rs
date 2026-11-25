//! Сторінки програми й вибір тієї, що справді відкриється.

/// Усі сторінки в порядку бічної панелі. "appearance" is last: it opens from the button at the
/// bottom of the rail, not from the list of sections, and has no Ctrl shortcut.
pub const PAGES: [&str; 12] = [
    "home",
    "sound",
    "play",
    "clean",
    "tweaks",
    "startup",
    "procs",
    "disk",
    "net",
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
        assert!(!watched("procs", "home", true));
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
    fn processes_page_exists() {
        assert_eq!(resolve("procs", false), Some("procs"));
    }

    #[test]
    fn net_page_sits_between_disk_and_health() {
        assert_eq!(resolve("net", false), Some("net"));
        assert_eq!(resolve("health", false), Some("health"));
        assert_eq!((PAGES[7], PAGES[8], PAGES[9]), ("disk", "net", "health"));
    }

    #[test]
    fn programs_close_the_system_group() {
        assert_eq!(PAGES[10], "apps");
        // The "Display" page is gone: a remembered one is not a page any more.
        assert_eq!(resolve("display", false), None);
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
