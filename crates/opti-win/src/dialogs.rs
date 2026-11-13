//! Стандартні діалоги Windows «Відкрити» і «Зберегти як».
//!
//! Діалог модальний і має власний цикл повідомлень, тому викликати його слід не з
//! потоку інтерфейсу Slint, а з окремого: так вікно програми не застрягає.

use crate::wide;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Рядок фільтра типів: пари (назва, маска), наприклад
/// `[("Equalizer APO", "*.txt"), ("Opti", "*.json")]`.
fn filter_string(filters: &[(&str, &str)]) -> Vec<u16> {
    let mut out = Vec::new();
    for (name, mask) in filters {
        out.extend(name.encode_utf16());
        out.push(0);
        out.extend(mask.encode_utf16());
        out.push(0);
    }
    out.push(0);
    out
}

fn run(filters: &[(&str, &str)], default_name: &str, default_ext: &str, save: bool) -> Option<PathBuf> {
    // Діалог у стилі Провідника працює лише в потоці з ініціалізованим COM.
    // SAFETY: пара CoInitializeEx/CoUninitialize в одному потоці.
    let com = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    let result = show(filters, default_name, default_ext, save);
    if com {
        // SAFETY: COM ініціалізовано вище в цьому ж потоці.
        unsafe { CoUninitialize() };
    }
    result
}

fn show(filters: &[(&str, &str)], default_name: &str, default_ext: &str, save: bool) -> Option<PathBuf> {
    let filter = filter_string(filters);
    let ext = wide(default_ext);
    let mut buffer = vec![0u16; 4096];
    let name: Vec<u16> = default_name.encode_utf16().take(buffer.len() - 1).collect();
    buffer[..name.len()].copy_from_slice(&name);
    // SAFETY: усі буфери живі до кінця виклику; розмір буфера імені передано точно.
    unsafe {
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        // Власник — вікно, з якого натиснули кнопку: діалог стає над ним, а не позаду.
        ofn.hwndOwner = GetForegroundWindow();
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buffer.as_mut_ptr();
        ofn.nMaxFile = buffer.len() as u32;
        ofn.lpstrDefExt = if default_ext.is_empty() { null_mut::<u16>() } else { ext.as_ptr().cast_mut() };
        ofn.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST;
        let ok = if save {
            ofn.Flags |= OFN_OVERWRITEPROMPT;
            GetSaveFileNameW(&mut ofn)
        } else {
            ofn.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut ofn)
        };
        if ok == 0 {
            return None; // скасовано
        }
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

/// Діалог «Відкрити». `None` — користувач скасував.
pub fn open_file(filters: &[(&str, &str)]) -> Option<PathBuf> {
    run(filters, "", "", false)
}

/// Діалог «Зберегти як». `default_ext` без крапки додається, якщо користувач не вказав свого.
pub fn save_file(filters: &[(&str, &str)], default_name: &str, default_ext: &str) -> Option<PathBuf> {
    run(filters, default_name, default_ext, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_string_is_double_null_terminated_pairs() {
        let text = String::from_utf16_lossy(&filter_string(&[("A", "*.a"), ("B", "*.b")]));
        assert_eq!(text, "A\0*.a\0B\0*.b\0\0");
    }
}
