//! Значок програми за темою Opti і його нанесення на вікна інтерфейсу.

use crate::bg::icon_from_ico;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumThreadWindows, GetSystemMetrics, GetWindowTextLengthW, SendMessageW, ICON_BIG, ICON_SMALL,
    SM_CXICON, SM_CXSMICON, WM_SETICON,
};

/// Значки, які ми самі поставили на вікна (`HICON` як число) — їх треба звільнити при заміні.
static OWN: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Обирає значок за темою Opti: `icons[0]` — світла плитка (світла тема), `icons[1]` — темна.
pub fn for_theme(light: bool, icons: [&'static [u8]; 2]) -> &'static [u8] {
    icons[usize::from(!light)]
}

unsafe extern "system" fn set_on_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: lparam — вказівник на [isize; 2], який живе, поки триває EnumThreadWindows.
    unsafe {
        // Лише вікна із заголовком (і сховані — щоб не лишилося знищених значків): службові вікна winit без заголовка значка не мають отримати.
        if GetWindowTextLengthW(hwnd) > 0 {
            let icons = &*(lparam as *const [isize; 2]);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icons[0]);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icons[1]);
        }
    }
    1
}

/// Ставить значок на вікна верхнього рівня поточного потоку, що мають заголовок (і сховані): малий і великий — з `.ico`
/// точного розміру. Раніше поставлені нами значки звільняються.
pub fn apply_to_ui_windows(ico: &[u8]) {
    // SAFETY: значки створюються тут; старі знищуються лише після заміни на вікнах.
    unsafe {
        let small = icon_from_ico(ico, GetSystemMetrics(SM_CXSMICON));
        let big = icon_from_ico(ico, GetSystemMetrics(SM_CXICON));
        let pair = [small as isize, big as isize];
        EnumThreadWindows(GetCurrentThreadId(), Some(set_on_window), &pair as *const [isize; 2] as LPARAM);
        let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
        for old in own.drain(..) {
            DestroyIcon(old as _);
        }
        own.extend(pair);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_theme_takes_light_tile() {
        let icons: [&'static [u8]; 2] = [b"light", b"dark"];
        assert_eq!(for_theme(true, icons), b"light");
        assert_eq!(for_theme(false, icons), b"dark");
    }
}
