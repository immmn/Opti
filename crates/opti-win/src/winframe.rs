//! Title bar and border colours of a window (Windows 11, build 22000+, honours them; older Windows
//! ignores the attributes and keeps its own frame), bringing it to the front, and whether a saved
//! place is still on a monitor.

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAK, DWMWA_COLOR_NONE, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible, IsZoomed, SetForegroundWindow};

/// `COLORREF` (0x00BBGGRR) of an RGB colour.
fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

/// Paints the title bar of `hwnd` in `caption` with `text`, without a border line, and gives the
/// caption buttons the glyphs of a dark or light frame. Without this an active window takes the
/// Windows accent colour when "Show accent colour on title bars" is on.
pub fn color(hwnd: isize, caption: [u8; 3], text: [u8; 3], dark: bool) {
    let set = |attribute: i32, value: u32| {
        // SAFETY: `value` lives through the call and its size is passed; a stale or foreign
        // handle only makes the call fail.
        unsafe {
            DwmSetWindowAttribute(hwnd as _, attribute as u32, (&raw const value).cast(), 4);
        }
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(DWMWA_CAPTION_COLOR, colorref(caption));
    set(DWMWA_TEXT_COLOR, colorref(text));
    set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
}

/// Makes `hwnd` the active window in front. Windows allows it only to a program the user has just
/// used (a click on its tray icon, or another copy started and passing the right on); otherwise
/// the call does nothing.
pub fn to_front(hwnd: isize) {
    // SAFETY: a stale or foreign handle only makes the call fail.
    unsafe {
        SetForegroundWindow(hwnd as _);
    }
}

/// Cloaks the window (`on`) or uncloaks it: a cloaked window is shown and painted as usual, but the
/// desktop does not show it.
pub fn cloak(hwnd: isize, on: bool) {
    let value: i32 = on.into();
    // SAFETY: a stale handle only makes the call fail; the value lives through the call.
    unsafe {
        DwmSetWindowAttribute(hwnd as _, DWMWA_CLOAK as u32, (&raw const value).cast(), size_of::<i32>() as u32);
    }
}

/// Whether the window is on screen as a normal window: shown, not maximized or minimized. Asked
/// of Windows at the moment of the call.
pub fn is_normal(hwnd: isize) -> bool {
    // SAFETY: a stale or foreign handle only makes the calls return 0.
    unsafe { IsWindowVisible(hwnd as _) != 0 && IsZoomed(hwnd as _) == 0 && IsIconic(hwnd as _) == 0 }
}

/// Whether a window whose frame starts at `(x, y)` (physical pixels of the virtual screen) can be
/// grabbed there: a point of its title strip lies on a monitor that is connected now.
pub fn on_screen(x: i32, y: i32) -> bool {
    let grip = POINT { x: x.saturating_add(120), y: y.saturating_add(16) };
    // SAFETY: a plain call on a value.
    !unsafe { MonitorFromPoint(grip, MONITOR_DEFAULTTONULL) }.is_null()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_monitor_is_on_screen_and_far_away_is_not() {
        assert!(on_screen(0, 0));
        assert!(!on_screen(-40_000, -40_000));
        assert!(!on_screen(i32::MAX, i32::MAX));
    }

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0x12, 0x34, 0x56]), 0x0056_3412);
    }
}
