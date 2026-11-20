//! Зміна DNS адаптера. `SetInterfaceDnsSettings` (Windows 10 2004+) і `DnsFlushResolverCache`
//! беруться через `GetProcAddress`: статичний імпорт не дав би exe запуститися на старій Windows.

use crate::wide;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;
use windows_sys::core::GUID;
use windows_sys::Win32::NetworkManagement::IpHelper::{DNS_INTERFACE_SETTINGS, DNS_SETTING_IPV6, DNS_SETTING_NAMESERVER};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_NOT_SUPPORTED: u32 = 50;

type SetFn = unsafe extern "system" fn(GUID, *const DNS_INTERFACE_SETTINGS) -> u32;
type FlushFn = unsafe extern "system" fn() -> i32;

type Proc = Option<unsafe extern "system" fn() -> isize>;

/// Адреса функції з бібліотеки. Модуль — уже завантажений, інакше лише з System32: у процесі з
/// правами голе ім'я шукалося б спершу в теці програми, і підкладена там DLL виконалась би з правами.
fn proc(dll: &str, name: &[u8]) -> Proc {
    debug_assert_eq!(name.last(), Some(&0));
    let dll = wide(dll);
    // SAFETY: назви завершені нулем; бібліотека системна й лишається завантаженою.
    unsafe {
        let mut module = GetModuleHandleW(dll.as_ptr());
        if module.is_null() {
            module = LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        }
        if module.is_null() {
            return None;
        }
        GetProcAddress(module, name.as_ptr())
    }
}

fn set_proc() -> Proc {
    static CACHE: OnceLock<Proc> = OnceLock::new();
    *CACHE.get_or_init(|| proc("iphlpapi.dll", b"SetInterfaceDnsSettings\0"))
}

fn flush_proc() -> Proc {
    static CACHE: OnceLock<Proc> = OnceLock::new();
    *CACHE.get_or_init(|| proc("dnsapi.dll", b"DnsFlushResolverCache\0"))
}

/// Чи є в системі `SetInterfaceDnsSettings`.
pub fn supported() -> bool {
    set_proc().is_some()
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` → GUID.
fn parse_guid(text: &str) -> Option<GUID> {
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    let parts: Vec<&str> = inner.split('-').collect();
    if parts.len() != 5 || [8, 4, 4, 4, 12].iter().zip(&parts).any(|(n, p)| p.len() != *n) {
        return None;
    }
    let tail = format!("{}{}", parts[3], parts[4]);
    let mut data4 = [0u8; 8];
    for (i, byte) in data4.iter_mut().enumerate() {
        *byte = u8::from_str_radix(tail.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(GUID {
        data1: u32::from_str_radix(parts[0], 16).ok()?,
        data2: u16::from_str_radix(parts[1], 16).ok()?,
        data3: u16::from_str_radix(parts[2], 16).ok()?,
        data4,
    })
}

/// Сервери для `NameServer`: адреси IPv4 та IPv6 через кому; порожній список — «автоматично».
pub fn name_servers(list: &[IpAddr]) -> String {
    list.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(",")
}

/// Список із `NameServer` (кома, пробіл чи крапка з комою між адресами); нерозпізнане пропускається.
pub fn parse_name_servers(text: &str) -> Vec<IpAddr> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter_map(|p| p.parse().ok()).collect()
}

/// Виклики `SetInterfaceDnsSettings`: один виклик — одна родина (без `DNS_SETTING_IPV6` Windows
/// міняє IPv4, зі змішаним списком виклик падає чи губить IPv6). IPv4 — завжди; IPv6 — лише
/// якщо `v6` є (`None` — власні IPv6 не чіпаємо). Порожній список — «автоматично». Пари: прапорці й список.
fn dns_calls(v4: &[Ipv4Addr], v6: Option<&[Ipv6Addr]>) -> Vec<(u64, String)> {
    let nameserver = u64::from(DNS_SETTING_NAMESERVER);
    let v4: Vec<IpAddr> = v4.iter().copied().map(IpAddr::V4).collect();
    let mut calls = vec![(nameserver, name_servers(&v4))];
    if let Some(v6) = v6 {
        let v6: Vec<IpAddr> = v6.iter().copied().map(IpAddr::V6).collect();
        calls.push((nameserver | u64::from(DNS_SETTING_IPV6), name_servers(&v6)));
    }
    calls
}

/// Записати DNS адаптера (GUID `{…}`): IPv4 завжди, власні IPv6 — лише з `v6`. Порожній список —
/// автоматично від DHCP. Немає стека IPv6 (немає ключа `Tcpip6`) — не помилка. Потрібні права.
pub fn set(guid: &str, v4: &[Ipv4Addr], v6: Option<&[Ipv6Addr]>) -> Result<(), u32> {
    let guid = parse_guid(guid).ok_or(ERROR_INVALID_DATA)?;
    let f = set_proc().ok_or(ERROR_NOT_SUPPORTED)?;
    for (flags, servers) in dns_calls(v4, v6) {
        let mut list = wide(&servers);
        let settings = DNS_INTERFACE_SETTINGS {
            Version: 1,
            Flags: flags,
            NameServer: list.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: адреса взята за назвою з системної бібліотеки, підпис збігається з документацією;
        // `settings` і `list` живуть до кінця виклику.
        let code = unsafe {
            let f: SetFn = std::mem::transmute(f);
            f(guid, &settings)
        };
        let v6_call = flags & u64::from(DNS_SETTING_IPV6) != 0;
        if code != 0 && !(v6_call && matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)) {
            return Err(code);
        }
    }
    Ok(())
}

/// Очистити кеш DNS. Збій ігнорується.
pub fn flush_cache() {
    if let Some(f) = flush_proc() {
        // SAFETY: функція без аргументів, підпис за документацією.
        unsafe {
            let f: FlushFn = std::mem::transmute(f);
            f();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reg::{self, Hive};

    #[test]
    fn supported_matches_the_windows_build() {
        let build: u32 = reg::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false)
            .and_then(|k| k.string("CurrentBuild"))
            .and_then(|b| b.parse().ok())
            .expect("збірка Windows");
        assert_eq!(supported(), build >= 19041);
    }

    #[test]
    fn guid_parses_and_rejects_garbage() {
        let g = parse_guid("{FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A}").expect("guid");
        assert_eq!((g.data1, g.data2, g.data3), (0xFDAE2C58, 0x6AE1, 0x4EEF));
        assert_eq!(g.data4, [0xBD, 0xE6, 0xA0, 0x92, 0xA0, 0xA9, 0xB1, 0x2A]);
        assert!(parse_guid("FDAE2C58-6AE1-4EEF-BDE6-A092A0A9B12A").is_none());
        assert!(parse_guid("{xyz}").is_none());
        assert!(parse_guid("").is_none());
    }

    #[test]
    fn name_servers_join_with_commas() {
        let list = [IpAddr::from([1, 1, 1, 1]), IpAddr::from([1, 0, 0, 1])];
        assert_eq!(name_servers(&list), "1.1.1.1,1.0.0.1");
        assert_eq!(name_servers(&[]), "");
    }

    #[test]
    fn dns_calls_split_families_and_skip_unchanged_v6() {
        let v4 = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(1, 0, 0, 1)];
        let v6: [Ipv6Addr; 1] = ["2606:4700:4700::1111".parse().expect("адреса")];
        let v4_only = u64::from(DNS_SETTING_NAMESERVER);
        let v6_flags = v4_only | u64::from(DNS_SETTING_IPV6);
        // IPv6 не змінюється — один виклик, лише IPv4 (прапорця IPv6 немає).
        assert_eq!(dns_calls(&v4, None), vec![(v4_only, "1.1.1.1,1.0.0.1".to_string())]);
        // Змінюється — другий виклик із прапорцем IPv6, без змішаного списку.
        assert_eq!(
            dns_calls(&v4, Some(&v6)),
            vec![(v4_only, "1.1.1.1,1.0.0.1".to_string()), (v6_flags, "2606:4700:4700::1111".to_string())]
        );
        // Порожні списки — «автоматично» для своєї родини.
        assert_eq!(dns_calls(&[], Some(&[])), vec![(v4_only, String::new()), (v6_flags, String::new())]);
    }

    #[test]
    fn name_servers_round_trip_both_families() {
        let list = parse_name_servers("1.1.1.1,2606:4700:4700::1111");
        assert_eq!(list.len(), 2);
        assert!(list[1].is_ipv6());
        assert_eq!(name_servers(&list), "1.1.1.1,2606:4700:4700::1111");
        assert_eq!(parse_name_servers(" 8.8.8.8 ; x, "), vec![IpAddr::from([8, 8, 8, 8])]);
        assert!(parse_name_servers("").is_empty());
    }
}
