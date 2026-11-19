//! Значок програми за темою панелі завдань і його нанесення на вікна інтерфейсу.

use crate::bg::icon_from_ico;
use crate::reg::{self, Hive};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumThreadWindows, GetSystemMetrics, GetWindowTextLengthW, IsWindowVisible, SendMessageW, ICON_BIG,
    ICON_SMALL, SM_CXICON, SM_CXSMICON, WM_SETICON,
};

/// Значки, які ми самі поставили на вікна (`HICON` як число) — їх треба звільнити при заміні.
static OWN: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Чи світла панель завдань (`SystemUsesLightTheme == 1`). Немає значення — темна.
pub fn taskbar_light() -> bool {
    let path = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    reg::read_raw(Hive::CurrentUser, path, "SystemUsesLightTheme")
        .is_some_and(|(_, data)| data.get(..4).is_some_and(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 1))
}

/// Обирає значок: `icons[0]` — світла плитка (для темної панелі), `icons[1]` — темна (для світлої).
pub fn pick(light: bool, icons: [&'static [u8]; 2]) -> &'static [u8] {
    icons[usize::from(light)]
}

unsafe extern "system" fn set_on_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: lparam — вказівник на [isize; 2], який живе, поки триває EnumThreadWindows.
    unsafe {
        // Лише головні вікна із заголовком: службові вікна winit без заголовка значка не мають отримати.
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let icons = &*(lparam as *const [isize; 2]);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icons[0]);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icons[1]);
        }
    }
    1
}

/// Ставить значок на видимі вікна верхнього рівня поточного потоку, що мають заголовок: малий і великий — з `.ico`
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
    fn pick_takes_light_tile_for_dark_taskbar() {
        let icons: [&'static [u8]; 2] = [b"light", b"dark"];
        assert_eq!(pick(false, icons), b"light");
        assert_eq!(pick(true, icons), b"dark");
    }

    #[test]
    fn taskbar_light_answers_quickly() {
        let t = std::time::Instant::now();
        let _ = taskbar_light();
        assert!(t.elapsed() < std::time::Duration::from_millis(200));
    }
}
