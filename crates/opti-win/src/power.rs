//! Схеми живлення через API `powrprof` — без запуску `powercfg.exe` і без прав
//! адміністратора (перемикати схему може будь-який користувач).

use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme, ACCESS_SCHEME,
};

/// GUID у вигляді `8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`.
pub fn format_guid(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

pub fn parse_guid(text: &str) -> Option<GUID> {
    let hex: String = text.trim().trim_matches(|c| c == '{' || c == '}').chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)
}

/// Активна схема.
pub fn active() -> Option<String> {
    let mut ptr: *mut GUID = null_mut();
    // SAFETY: система виділяє GUID і повертає вказівник; звільняємо LocalFree, як вимагає документація.
    unsafe {
        if PowerGetActiveScheme(null_mut(), &mut ptr) != 0 || ptr.is_null() {
            return None;
        }
        let text = format_guid(&*ptr);
        LocalFree(ptr.cast());
        Some(text)
    }
}

pub fn set_active(guid: &str) -> bool {
    let Some(g) = parse_guid(guid) else { return false };
    // SAFETY: вказівник на локальний GUID чинний на час виклику.
    unsafe { PowerSetActiveScheme(null_mut(), &g) == 0 }
}

/// Схеми, що є в системі: (GUID, назва).
pub fn schemes() -> Vec<(String, String)> {
    let mut list = Vec::new();
    for index in 0..64u32 {
        let mut g = GUID::from_u128(0);
        let mut size = std::mem::size_of::<GUID>() as u32;
        // SAFETY: буфер — локальний GUID, розмір переданий точно.
        let code = unsafe {
            PowerEnumerate(null_mut(), null(), null(), ACCESS_SCHEME, index, (&mut g as *mut GUID).cast(), &mut size)
        };
        if code != 0 {
            break; // ERROR_NO_MORE_ITEMS або помилка — схем більше немає
        }
        list.push((format_guid(&g), friendly_name(&g).unwrap_or_default()));
    }
    list
}

fn friendly_name(g: &GUID) -> Option<String> {
    let mut size = 0u32;
    // SAFETY: перший виклик лише дізнається розмір (буфер null), другий пише в буфер цього розміру.
    unsafe {
        PowerReadFriendlyName(null_mut(), g, null(), null(), null_mut(), &mut size);
        if size < 2 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2];
        if PowerReadFriendlyName(null_mut(), g, null(), null(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_text_roundtrip() {
        let text = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
        let g = parse_guid(text).expect("розбір");
        assert_eq!(format_guid(&g), text);
        assert_eq!(
            parse_guid("{8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C}").map(|g| format_guid(&g)).as_deref(),
            Some(text)
        );
        assert!(parse_guid("nope").is_none());
    }

    #[test]
    fn active_scheme_is_listed() {
        let active = active().expect("активна схема є завжди");
        let all = schemes();
        assert!(all.iter().any(|(g, _)| *g == active), "{active} у {all:?}");
    }
}
