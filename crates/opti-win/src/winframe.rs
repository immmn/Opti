//! Title bar and border colours of a window (Windows 11, build 22000+, honours them; older Windows
//! ignores the attributes and keeps its own frame), bringing it to the front, and whether a saved
//! place is still on a monitor.

use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAK, DWMWA_COLOR_NONE, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindowVisible, IsZoomed, SetForegroundWindow,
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

/// Makes `hwnd` the active window in front; returns whether it is. Call it only when the user asked for the
/// window. Windows gives the front only to a program the user has just used, and takes that right back
/// at the next key or click, which a window takes long enough to open for. An empty mouse event of
/// our own gives it again (PowerToys does the same); it moves and presses nothing.
pub fn to_front(hwnd: isize) -> bool {
    let window = hwnd as HWND;
    // SAFETY: a stale or foreign handle only makes the calls fail; the event is a whole structure.
    unsafe {
        SetForegroundWindow(window);
        if GetForegroundWindow() != window {
            let nothing = INPUT { r#type: INPUT_MOUSE, ..zeroed() };
            SendInput(1, &nothing, size_of::<INPUT>() as i32);
            SetForegroundWindow(window);
        }
        GetForegroundWindow() == window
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
    // SAFETY: a plain call on a value.
    !unsafe { MonitorFromPoint(grip(x, y), MONITOR_DEFAULTTONULL) }.is_null()
}

/// A point of the title strip of a window whose frame starts at `(x, y)`.
fn grip(x: i32, y: i32) -> POINT {
    POINT { x: x.saturating_add(120), y: y.saturating_add(16) }
}

/// The work area of a monitor (without the taskbar) in physical pixels, and its DPI.
pub(crate) fn work_area(monitor: HMONITOR) -> (RECT, u32) {
    // SAFETY: the structure has its size set; both calls only fill local variables.
    unsafe {
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut same) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        (info.rcWork, dpi)
    }
}

/// The size of a window (logical pixels, as asked of winit) no bigger than its monitor's work area,
/// and the corner (physical pixels) that puts it in the middle there. The monitor is the one of the
/// corner `near`, without it the main one.
pub fn fit(size: (f32, f32), near: Option<(i32, i32)>) -> ((f32, f32), (i32, i32)) {
    let point = near.map_or(POINT { x: 0, y: 0 }, |(x, y)| grip(x, y));
    // SAFETY: a plain call on a value.
    let (work, dpi) = work_area(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY) });
    fit_in(size, &work, dpi, crate::caption::taken_at(dpi), crate::caption::frame_at(dpi))
}

/// `fit` on a given work area. `taken` — the system caption and the top border over the size winit
/// is asked for; `frame` — the side and bottom borders, which cannot be seen and may lie past the area.
fn fit_in((width, height): (f32, f32), work: &RECT, dpi: u32, taken: i32, frame: i32) -> ((f32, f32), (i32, i32)) {
    let scale = dpi as f32 / 96.0;
    let (free_w, free_h) = ((work.right - work.left) as f32, (work.bottom - work.top - taken) as f32);
    let size = (width.min(free_w / scale), height.min(free_h / scale));
    let x = work.left + ((free_w - size.0 * scale) / 2.0) as i32 - frame;
    let y = work.top + ((free_h - size.1 * scale) / 2.0) as i32;
    (size, (x, y))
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
    fn a_window_is_no_bigger_than_the_work_area() {
        // 1920x1080 at 150 %, taskbar 72 px: 641 logical pixels are left under the caption.
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1008 };
        let (size, corner) = fit_in((1120.0, 720.0), &work, 144, 46, 12);
        assert_eq!((size.0, size.1.floor()), (1120.0, 641.0));
        assert_eq!(corner, (108, 0));
        // At 100 % it keeps its size, in the middle; a monitor to the left has negative corners.
        let work = RECT { left: -1920, top: 0, right: 0, bottom: 1032 };
        assert_eq!(fit_in((1120.0, 720.0), &work, 96, 31, 8), ((1120.0, 720.0), (-1528, 140)));
    }

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0x12, 0x34, 0x56]), 0x0056_3412);
    }
}
