//! "Always on top": the `WS_EX_TOPMOST` style of another program's top-level window.
//!
//! Windows are passed as `isize` (the `HWND` value): the pinned list lives on the tray
//! service thread, and a raw pointer cannot cross threads.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, SetWindowPos, GA_ROOT, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
};

/// Shell window classes: the desktop and taskbars are never pinned.
const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

fn is_shell_class(class: &str) -> bool {
    SHELL_CLASSES.iter().any(|shell| shell.eq_ignore_ascii_case(class))
}

fn hwnd(window: isize) -> HWND {
    window as HWND
}

/// The active top-level window; `None` when there is none or it is the desktop or a taskbar.
pub fn foreground() -> Option<isize> {
    // SAFETY: plain calls; the class buffer is on the stack and passed with its length.
    unsafe {
        let active = GetForegroundWindow();
        if active.is_null() {
            return None;
        }
        let root = GetAncestor(active, GA_ROOT);
        let window = if root.is_null() { active } else { root };
        let mut class = [0u16; 64];
        let len = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        (!is_shell_class(&class)).then_some(window as isize)
    }
}

/// The window title; empty when it has none.
pub fn title(window: isize) -> String {
    // SAFETY: the buffer is one slot longer than the text, for the terminating zero.
    unsafe {
        let len = GetWindowTextLengthW(hwnd(window));
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd(window), buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

/// The process that owns the window; 0 when the window is gone.
pub fn pid(window: isize) -> u32 {
    let mut pid = 0u32;
    // SAFETY: `pid` is a local; an invalid window yields 0.
    unsafe { GetWindowThreadProcessId(hwnd(window), &mut pid) };
    pid
}

/// Whether the window still exists.
pub fn exists(window: isize) -> bool {
    // SAFETY: checks the handle without touching memory.
    unsafe { IsWindow(hwnd(window)) != 0 }
}

/// Whether the window is on top of all others right now.
pub fn is_topmost(window: isize) -> bool {
    // SAFETY: reads the style; an invalid window yields 0.
    let style = unsafe { GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST != 0
}

/// Sets or clears "always on top" without moving or activating the window. `true` means
/// the window is now in the wanted state. Windows will not let a non-elevated Opti change
/// an elevated program's window (UIPI) — then `false`.
pub fn set_topmost(window: isize, on: bool) -> bool {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: position and size stay as they are (`SWP_NOMOVE | SWP_NOSIZE`), the zeros are ignored.
    unsafe { SetWindowPos(hwnd(window), after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    is_topmost(window) == on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_and_taskbars_are_not_pinnable() {
        for class in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "shell_traywnd"] {
            assert!(is_shell_class(class), "{class}");
        }
        for class in ["Notepad", "Chrome_WidgetWin_1", "CabinetWClass", ""] {
            assert!(!is_shell_class(class), "{class}");
        }
    }

    #[test]
    fn missing_window_is_neither_alive_nor_topmost() {
        // A handle that cannot exist: Windows never hands out odd window handles.
        let gone = 0x7FFF_FFF1;
        assert!(!exists(gone));
        assert!(!is_topmost(gone));
        assert_eq!(pid(gone), 0);
        assert_eq!(title(gone), "");
        assert!(!set_topmost(gone, true));
    }
}
