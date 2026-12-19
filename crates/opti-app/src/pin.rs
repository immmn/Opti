//! "Always on top": the hotkey toggles the active window, the tray menu releases a window,
//! and quitting Opti releases every window Opti pinned.
//!
//! The list lives in memory only: pins are not remembered between Opti runs.

use crate::state;
use opti_core::i18n;
use opti_core::tray::MAX_PINNED;
use opti_win::pin;
use std::sync::Mutex;

/// Windows pinned by Opti, in the order they were pinned.
static PINNED: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn pinned() -> std::sync::MutexGuard<'static, Vec<isize>> {
    PINNED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Longest window name in the tray menu and on the OSD.
const MAX_TITLE: usize = 40;

/// A human name: the window title, or the program name when the title is empty.
fn name_of(window: isize) -> String {
    let title = pin::title(window);
    let title = if title.trim().is_empty() {
        opti_win::procs::path(pin::pid(window)).map(|path| crate::play::title_of(&path)).unwrap_or_default()
    } else {
        title
    };
    shorten(title.trim(), MAX_TITLE)
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

/// Drops windows that are gone or were released some other way.
fn prune(list: &mut Vec<isize>) {
    list.retain(|&window| pin::exists(window) && pin::is_topmost(window));
}

/// Hotkey: pin the active window or release it. The OSD says what happened.
pub fn toggle() {
    let Some(window) = pin::foreground() else {
        state::log("pin: no window to pin (desktop or taskbar)");
        return;
    };
    let name = name_of(window);
    let on = !pin::is_topmost(window);
    let ok = pin::set_topmost(window, on);
    state::log(&format!("pin: window={window:#x} on={on} ok={ok}"));
    {
        let mut list = pinned();
        list.retain(|&w| w != window);
        if on && ok {
            list.push(window);
        }
        prune(&mut list);
    }
    let (title, text) = match (on, ok) {
        (true, true) => (i18n::t("osd.pin_on"), name),
        (false, true) => (i18n::t("osd.pin_off"), name),
        (_, false) => (i18n::t("osd.pin_failed"), format!("{name} · {}", i18n::t("pin.denied"))),
    };
    state::app().show_plain_osd(&title, &text);
}

thread_local! {
    // Меню та його відповідь обробляє один потік трею.
    static MENU: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Names of pinned windows for the tray menu (no more than the menu holds).
pub fn titles() -> Vec<String> {
    let mut list = pinned();
    prune(&mut list);
    let menu: Vec<_> = list.iter().copied().take(MAX_PINNED).collect();
    let titles = menu.iter().map(|&window| name_of(window)).collect();
    MENU.set(menu);
    titles
}

fn selected(menu: &[isize], current: &[isize], index: usize) -> Option<isize> {
    menu.get(index).copied().filter(|w| current.contains(w))
}

/// Tray menu click: release the window at this place in the pinned list.
pub fn release(index: usize) {
    let window = {
        let mut list = pinned();
        prune(&mut list);
        let Some(window) = selected(&MENU.take(), &list, index) else { return };
        list.retain(|&w| w != window);
        window
    };
    let ok = pin::set_topmost(window, false);
    state::log(&format!("pin: released window={window:#x} ok={ok}"));
}

/// Quitting Opti: without it nothing would be left to release the pins.
pub fn release_all() {
    let list = std::mem::take(&mut *pinned());
    for window in list {
        if pin::exists(window) && pin::is_topmost(window) {
            pin::set_topmost(window, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_keeps_window_identity_after_pruning() {
        let menu = [1, 2, 3];
        assert_eq!(selected(&menu, &[2, 3], 1), Some(2));
        assert_eq!(selected(&menu, &[1, 3], 1), None);
    }

    #[test]
    fn long_titles_are_cut_with_an_ellipsis() {
        assert_eq!(shorten("Блокнот", 40), "Блокнот");
        let long = "а".repeat(50);
        let cut = shorten(&long, 40);
        assert_eq!(cut.chars().count(), 40);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn gone_windows_drop_out_of_the_list() {
        let mut list = vec![0x7FFF_FFF1, 0x7FFF_FFF3];
        prune(&mut list);
        assert!(list.is_empty());
    }
}
