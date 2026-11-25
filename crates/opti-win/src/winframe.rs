//! Title bar and border colours of a window (Windows 11, build 22000+, honours them; older Windows
//! ignores the attributes and keeps its own frame), and whether another window covers it.

use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED,
    DWMWA_COLOR_NONE, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindow, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_HWNDPREV, WS_EX_TOPMOST,
};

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

/// The visible bounds of a window, without the invisible resize border Windows 10+ adds around it.
fn bounds(hwnd: HWND) -> Option<RECT> {
    // SAFETY: `rect` is written by the calls and lives through them; a stale handle makes them fail.
    unsafe {
        let mut rect: RECT = zeroed();
        let size = size_of::<RECT>() as u32;
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut rect).cast(), size) == 0
            || GetWindowRect(hwnd, &mut rect) != 0
        {
            Some(rect)
        } else {
            None
        }
    }
}

/// Hidden by Windows although "visible": a suspended Store app or a window on another desktop.
fn cloaked(hwnd: HWND) -> bool {
    let mut value: u32 = 0;
    // SAFETY: `value` is written by the call, its size is passed.
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut value).cast(), 4) == 0 && value != 0 }
}

fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether another window lies over a part of `hwnd`: a shown, not minimized window above it in the
/// z-order. Always-on-top windows (the taskbar, overlays) do not count: clicking the tray icon makes
/// the taskbar the active window, while the window under it is still "in front".
pub fn is_covered(hwnd: isize) -> bool {
    let hwnd = hwnd as HWND;
    let Some(mine) = bounds(hwnd) else { return false };
    // SAFETY: only reads; every handle comes from `GetWindow`, and a window gone meanwhile makes the
    // calls fail or return 0.
    unsafe {
        let mut other = GetWindow(hwnd, GW_HWNDPREV);
        while !other.is_null() {
            let topmost = GetWindowLongPtrW(other, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            if IsWindowVisible(other) != 0
                && IsIconic(other) == 0
                && !topmost
                && !cloaked(other)
                && bounds(other).is_some_and(|r| overlap(&mine, &r))
            {
                return true;
            }
            other = GetWindow(other, GW_HWNDPREV);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0x12, 0x34, 0x56]), 0x0056_3412);
    }

    #[test]
    fn rectangles_overlap_only_with_a_common_area() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert!(overlap(&r(0, 0, 100, 100), &r(50, 50, 150, 150)));
        assert!(!overlap(&r(0, 0, 100, 100), &r(100, 0, 200, 100)), "edges touch only");
        assert!(!overlap(&r(0, 0, 100, 100), &r(0, 200, 100, 300)));
    }
}
