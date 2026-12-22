//! Opti's own title bar: the system caption is taken into the client area, so the window draws its
//! backdrop up to the top and its own minimize, maximize and close buttons there (the user's wish,
//! 25.11.2026, "like the Claude app"). The frame stays a normal one: Windows still moves the window
//! by the empty part of the strip (snapping, double click to maximize, the system menu), resizes it
//! by the edges and draws its shadow and rounded corners.
//!
//! Done by replacing the window procedure of the window winit made: `WM_NCCALCSIZE` gives the
//! caption to the client area and `WM_NCHITTEST` tells Windows which part of it is the caption.

use std::cell::RefCell;
use std::mem::{transmute, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GetClientRect, IsZoomed, SetWindowLongPtrW, SetWindowPos, GWLP_WNDPROC, HTCAPTION,
    HTCLIENT, HTTOP, HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CYCAPTION, SM_CYSIZEFRAME,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, WM_NCCALCSIZE,
    WM_NCDESTROY, WM_NCHITTEST, WNDPROC,
};

/// A window with its own title bar. Sizes are logical pixels (96 DPI).
#[derive(Clone, Copy)]
struct Strip {
    hwnd: isize,
    /// The window procedure it had (winit's).
    old: isize,
    /// Height of the title strip.
    height: u32,
    /// Width of the buttons at the right end of the strip: they get the clicks, not the caption.
    buttons: u32,
    /// Width of a button at the left end of the strip (0 — none), see `set_left`.
    left: u32,
}

thread_local! {
    /// Windows of this thread with their own title bar: the UI thread's, whose messages come here.
    static STRIPS: RefCell<Vec<Strip>> = const { RefCell::new(Vec::new()) };
}

/// Gives `hwnd` its own title strip `height` high with `buttons` wide of buttons at its right end
/// (both logical pixels). Once per window: a second call does nothing. Call it on the window's
/// thread, outside its message handling (the frame is recalculated at once).
pub fn install(hwnd: isize, height: u32, buttons: u32) {
    if STRIPS.with(|s| s.borrow().iter().any(|x| x.hwnd == hwnd)) {
        return;
    }
    let window = hwnd as HWND;
    // SAFETY: `strip_proc` is a window procedure that lives as long as the program; the old one is
    // kept and every message it does not handle goes on to it.
    unsafe {
        // On x86 `SetWindowLongPtrW` is `SetWindowLongW`, which takes and returns an i32.
        #[allow(clippy::unnecessary_cast)]
        let old = SetWindowLongPtrW(window, GWLP_WNDPROC, strip_proc as *const () as _) as isize;
        if old == 0 {
            return;
        }
        STRIPS.with(|s| s.borrow_mut().push(Strip { hwnd, old, height, buttons, left: 0 }));
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Gives the strip of `hwnd` a button `left` wide (logical pixels) at its left end, or none with 0.
/// A window without its own title strip is left as it is.
pub fn set_left(hwnd: isize, left: u32) {
    STRIPS.with(|s| {
        if let Some(strip) = s.borrow_mut().iter_mut().find(|x| x.hwnd == hwnd) {
            strip.left = left;
        }
    });
}

/// Height of the resize border at this DPI, and how far a maximized window reaches past the screen.
/// How much higher the client area of a normal window `hwnd` is with its own strip (`install`)
/// than with the system caption, in physical pixels: the caption and the top border. A window
/// asked to be `h` high inside (winit counts the system caption) is `h + taken_height` high once
/// it has its strip.
pub fn taken_height(hwnd: isize) -> i32 {
    // SAFETY: a plain query; a stale handle gives 0.
    taken_at(unsafe { GetDpiForWindow(hwnd as HWND) })
}

/// `taken_height` for a window not made yet, by the DPI of its monitor.
pub(crate) fn taken_at(dpi: u32) -> i32 {
    // SAFETY: a plain query.
    unsafe { GetSystemMetricsForDpi(SM_CYCAPTION, dpi) + frame_at(dpi) }
}

fn frame(hwnd: HWND) -> i32 {
    // SAFETY: a plain query; a stale handle gives 0.
    frame_at(unsafe { GetDpiForWindow(hwnd) })
}

pub(crate) fn frame_at(dpi: u32) -> i32 {
    // SAFETY: plain queries.
    unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
}

/// Sizes of a strip in physical pixels, for `hit`.
#[derive(Clone, Copy)]
struct Sizes {
    width: i32,
    border: i32,
    strip: i32,
    left: i32,
    buttons: i32,
}

/// What a point of the client area is, in physical pixels from the client's top left: the top
/// resize border (not when maximized), the caption, or the client (the buttons at both ends and
/// below the strip).
fn hit(x: i32, y: i32, size: &Sizes, maximized: bool) -> u32 {
    let Sizes { width, border, strip, left, buttons } = *size;
    if y >= strip {
        HTCLIENT
    } else if !maximized && y < border {
        if x < border {
            HTTOPLEFT
        } else if x >= width - border {
            HTTOPRIGHT
        } else {
            HTTOP
        }
    } else if x >= width - buttons || x < left {
        HTCLIENT
    } else {
        HTCAPTION
    }
}

unsafe extern "system" fn strip_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(strip) = STRIPS.with(|s| s.borrow().iter().find(|x| x.hwnd == hwnd as isize).copied()) else {
        // SAFETY: Windows calls this with valid parameters.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    // SAFETY: `old` is the window procedure `SetWindowLongPtrW` returned for this window.
    let old: WNDPROC = unsafe { transmute::<isize, WNDPROC>(strip.old) };
    // SAFETY: Windows calls this on the window's thread with valid parameters; `lparam` of
    // `WM_NCCALCSIZE` with a nonzero `wparam` points to `NCCALCSIZE_PARAMS`.
    unsafe {
        match msg {
            WM_NCCALCSIZE if wparam != 0 => {
                let params = lparam as *mut NCCALCSIZE_PARAMS;
                let top = (*params).rgrc[0].top;
                let result = CallWindowProcW(old, hwnd, msg, wparam, lparam);
                if result != 0 {
                    return result;
                }
                // The caption becomes client area. The side and bottom borders stay; a maximized
                // window reaches past the screen by its border, which must not hide the strip.
                (*params).rgrc[0].top = top + if IsZoomed(hwnd) != 0 { frame(hwnd) } else { 0 };
                0
            }
            WM_NCHITTEST => {
                let result = CallWindowProcW(old, hwnd, msg, wparam, lparam);
                if result != HTCLIENT as LRESULT {
                    return result;
                }
                let mut point =
                    POINT { x: i32::from(lparam as u16 as i16), y: i32::from((lparam >> 16) as u16 as i16) };
                let mut client: RECT = zeroed();
                if ScreenToClient(hwnd, &mut point) == 0 || GetClientRect(hwnd, &mut client) == 0 {
                    return result;
                }
                let dpi = GetDpiForWindow(hwnd) as i32;
                let px = |logical: u32| (logical as i32 * dpi + 48) / 96;
                let maximized = IsZoomed(hwnd) != 0;
                let size = Sizes {
                    width: client.right,
                    border: frame(hwnd),
                    strip: px(strip.height),
                    left: px(strip.left),
                    buttons: px(strip.buttons),
                };
                hit(point.x, point.y, &size, maximized) as LRESULT
            }
            WM_NCDESTROY => {
                STRIPS.with(|s| s.borrow_mut().retain(|x| x.hwnd != strip.hwnd));
                CallWindowProcW(old, hwnd, msg, wparam, lparam)
            }
            _ => CallWindowProcW(old, hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_is_caption_except_its_buttons_and_top_border() {
        // 1000 px wide, border 8, strip 32, buttons 138, no left button.
        let size = Sizes { width: 1000, border: 8, strip: 32, left: 0, buttons: 138 };
        let at = |x, y, maximized| hit(x, y, &size, maximized);
        assert_eq!(at(500, 20, false), HTCAPTION);
        assert_eq!(at(900, 20, false), HTCLIENT, "a button");
        assert_eq!(at(500, 32, false), HTCLIENT, "below the strip");
        assert_eq!(at(500, 3, false), HTTOP);
        assert_eq!(at(3, 3, false), HTTOPLEFT);
        assert_eq!(at(998, 3, false), HTTOPRIGHT);
        assert_eq!(at(500, 3, true), HTCAPTION, "a maximized window is not resized");
        assert_eq!(at(990, 3, true), HTCLIENT);
        assert_eq!(at(20, 20, false), HTCAPTION, "no left button");
        let size = Sizes { left: 46, ..size };
        let at = |x, y, maximized| hit(x, y, &size, maximized);
        assert_eq!(at(20, 20, false), HTCLIENT, "the left button");
        assert_eq!(at(46, 20, false), HTCAPTION);
        assert_eq!(at(3, 3, false), HTTOPLEFT, "the corner still resizes");
        assert_eq!(at(20, 3, true), HTCLIENT);
    }
}
