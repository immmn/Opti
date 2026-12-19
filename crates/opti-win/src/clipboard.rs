//! The clipboard: text only.

use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

/// Puts `text` on the clipboard as Unicode text. `false` — another program holds the clipboard.
pub fn set_text(hwnd: isize, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    if hwnd == 0 {
        return false;
    }
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // Another program may hold the clipboard for a moment: a few tries.
    let opened = (0..10).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: передаємо дескриптор вікна, буфер закриваємо нижче.
        unsafe { OpenClipboard(hwnd as _) != 0 }
    });
    if !opened {
        return false;
    }
    // SAFETY: the memory is written only while locked and within its size; once set, the clipboard
    // owns it, otherwise it is freed here; the clipboard is closed in any case.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>());
        let target = if memory.is_null() { null_mut() } else { GlobalLock(memory) as *mut u16 };
        let set = if target.is_null() {
            false
        } else {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            GlobalUnlock(memory);
            EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, memory).is_null()
        };
        if !set && !memory.is_null() {
            GlobalFree(memory);
        }
        CloseClipboard();
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    /// The text on the clipboard now, if any.
    fn text() -> Option<String> {
        const CF_UNICODETEXT: u32 = 13;
        // SAFETY: the clipboard is closed again; the memory is read only while locked, up to its 0.
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let memory = GetClipboardData(CF_UNICODETEXT);
            let mut out = None;
            let start = if memory.is_null() { std::ptr::null() } else { GlobalLock(memory) as *const u16 };
            if !start.is_null() {
                let len = (0..).take_while(|&i| *start.add(i) != 0).count();
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(start, len)));
                GlobalUnlock(memory);
            }
            CloseClipboard();
            out
        }
    }

    /// Changes the user's real clipboard (and puts their text back): run by hand,
    /// `cargo test -p opti-win clipboard -- --ignored`.
    #[test]
    #[ignore]
    fn text_goes_to_the_clipboard_as_is() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};
        // SAFETY: невидиме вікно належить цьому потоку до DestroyWindow.
        let owner = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null_mut(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!owner.is_null());
        let before = text();
        let path = r"C:\Program Files\Шлях з пробілами\app.exe";
        let set = set_text(owner as isize, path);
        let read = text();
        if let Some(before) = before {
            set_text(owner as isize, &before);
        }
        // SAFETY: вікно створили вище.
        unsafe { DestroyWindow(owner) };
        assert!(set, "the clipboard was not taken");
        assert_eq!(read.as_deref(), Some(path));
    }
}
