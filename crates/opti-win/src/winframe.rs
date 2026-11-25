//! Title bar and border colours of a window (Windows 11, build 22000+, honours them; older Windows
//! ignores the attributes and keeps its own frame), and bringing it to the front.

use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0x12, 0x34, 0x56]), 0x0056_3412);
    }
}
