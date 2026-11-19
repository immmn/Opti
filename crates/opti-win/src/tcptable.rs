//! Встановлені TCP-з'єднання з PID власника (без прав адміністратора) і зворотний DNS.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr::null_mut;
use std::sync::Once;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows_sys::Win32::Networking::WinSock::{
    GetNameInfoW, WSAStartup, AF_INET, AF_INET6, IN6_ADDR, IN6_ADDR_0, IN_ADDR, IN_ADDR_0, NI_NAMEREQD, SOCKADDR_IN,
    SOCKADDR_IN6, WSADATA,
};

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const NO_ERROR: u32 = 0;
const MIB_TCP_STATE_ESTAB: u32 = 5;
const NI_MAXHOST: usize = 1025;

/// Віддалена адреса годиться для графа: не loopback і не невизначена.
fn usable(ip: &IpAddr) -> bool {
    // IPv4-mapped (`::ffff:a.b.c.d`) перевіряємо за IPv4-виглядом; повертається все одно сира адреса.
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(*ip, IpAddr::V4),
        v4 => *v4,
    };
    !ip.is_loopback() && !ip.is_unspecified()
}

/// Таблиця TCP одного сімейства (`AF_INET`/`AF_INET6`) як сирі байти; порожня при помилці.
fn table_bytes(family: u32) -> Vec<u32> {
    let mut size = 0u32;
    // `Vec<u32>`, а не `Vec<u8>`: заголовок і рядки таблиці вимагають вирівнювання 4.
    let mut buf: Vec<u32> = Vec::new();
    // Перший виклик дає потрібний розмір; далі до 3 повторів, якщо таблиця встигла вирости.
    for _ in 0..4 {
        let ptr = if buf.is_empty() { null_mut() } else { buf.as_mut_ptr().cast::<c_void>() };
        // SAFETY: `ptr` — null із нульовим `size` або буфер довжиною не менше `size` байтів (`size.div_ceil(4)` слів).
        let rc = unsafe { GetExtendedTcpTable(ptr, &mut size, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
        match rc {
            NO_ERROR => return buf,
            ERROR_INSUFFICIENT_BUFFER => buf = vec![0u32; (size as usize).div_ceil(4)],
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

/// Встановлені TCP-з'єднання (IPv4 і IPv6) без loopback і невизначених адрес: (pid, віддалена адреса).
/// IPv6-рядок лишається IPv6, зокрема IPv4-mapped: канонізує ядро.
pub fn established() -> Vec<(u32, IpAddr)> {
    let mut out = Vec::new();

    let buf = table_bytes(u32::from(AF_INET));
    let bytes = buf.len() * size_of::<u32>();
    if bytes >= size_of::<MIB_TCPTABLE_OWNER_PID>() {
        // SAFETY: буфер — `Vec<u32>` (вирівнювання 4, як у структур таблиці), заповнений `GetExtendedTcpTable`
        // для AF_INET; довжина не менша за заголовок. Рядки лежать підряд після заголовка, їхнє число
        // обмежено `fit` (довжиною буфера), тож читання не виходить за межі.
        unsafe {
            let table = buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
            let n = (*table).dwNumEntries as usize;
            let first = std::ptr::addr_of!((*table).table).cast::<MIB_TCPROW_OWNER_PID>();
            let fit = (bytes - (first as usize - buf.as_ptr() as usize)) / size_of::<MIB_TCPROW_OWNER_PID>();
            for i in 0..n.min(fit) {
                let row = first.add(i).read_unaligned();
                if row.dwState != MIB_TCP_STATE_ESTAB {
                    continue;
                }
                // Адреса лежить у мережевому порядку: байти в пам'яті — готовий порядок октетів.
                let ip = IpAddr::V4(Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes()));
                if usable(&ip) {
                    out.push((row.dwOwningPid, ip));
                }
            }
        }
    }

    let buf = table_bytes(u32::from(AF_INET6));
    let bytes = buf.len() * size_of::<u32>();
    if bytes >= size_of::<MIB_TCP6TABLE_OWNER_PID>() {
        // SAFETY: як вище, але для AF_INET6 і `MIB_TCP6ROW_OWNER_PID` (вирівнювання 4 теж).
        unsafe {
            let table = buf.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
            let n = (*table).dwNumEntries as usize;
            let first = std::ptr::addr_of!((*table).table).cast::<MIB_TCP6ROW_OWNER_PID>();
            let fit = (bytes - (first as usize - buf.as_ptr() as usize)) / size_of::<MIB_TCP6ROW_OWNER_PID>();
            for i in 0..n.min(fit) {
                let row = first.add(i).read_unaligned();
                if row.dwState != MIB_TCP_STATE_ESTAB {
                    continue;
                }
                let ip = IpAddr::V6(Ipv6Addr::from(row.ucRemoteAddr));
                if usable(&ip) {
                    out.push((row.dwOwningPid, ip));
                }
            }
        }
    }
    out
}

/// `WSAStartup` один раз на процес: без нього `GetNameInfoW` повертає `WSANOTINITIALISED`.
fn winsock_init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        // SAFETY: `WSADATA` — звичайна структура-приймач, нульова ініціалізація допустима.
        unsafe {
            let mut data: WSADATA = zeroed();
            WSAStartup(0x0202, &mut data);
        }
    });
}

/// Ім'я вузла за адресою (`GetNameInfoW`, `NI_NAMEREQD`); блокує — лише з фонового потоку.
/// Повертає ім'я як є, без скорочення; `None`, якщо імені немає або це лише адреса цифрами.
pub fn reverse_name(ip: IpAddr) -> Option<String> {
    winsock_init();
    let mut host = [0u16; NI_MAXHOST];
    // SAFETY: адресні структури живі на час виклику, їхні розміри передано точно; `host` має `NI_MAXHOST`
    // елементів; службове ім'я не потрібне (null, 0).
    let rc = unsafe {
        match ip {
            IpAddr::V4(v4) => {
                let sa = SOCKADDR_IN {
                    sin_family: AF_INET,
                    sin_port: 0,
                    sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(v4.octets()) } },
                    sin_zero: [0; 8],
                };
                GetNameInfoW(
                    std::ptr::from_ref(&sa).cast(),
                    size_of::<SOCKADDR_IN>() as i32,
                    host.as_mut_ptr(),
                    NI_MAXHOST as u32,
                    null_mut(),
                    0,
                    NI_NAMEREQD as i32,
                )
            }
            IpAddr::V6(v6) => {
                let mut sa: SOCKADDR_IN6 = zeroed();
                sa.sin6_family = AF_INET6;
                sa.sin6_addr = IN6_ADDR { u: IN6_ADDR_0 { Byte: v6.octets() } };
                GetNameInfoW(
                    std::ptr::from_ref(&sa).cast(),
                    size_of::<SOCKADDR_IN6>() as i32,
                    host.as_mut_ptr(),
                    NI_MAXHOST as u32,
                    null_mut(),
                    0,
                    NI_NAMEREQD as i32,
                )
            }
        }
    };
    if rc != 0 {
        return None;
    }
    let len = host.iter().position(|&c| c == 0).unwrap_or(host.len());
    let name = String::from_utf16_lossy(&host[..len]);
    let name = name.trim();
    if name.is_empty() || name.parse::<IpAddr>().is_ok() {
        return None;
    }
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn established_has_no_loopback() {
        for (_, ip) in established() {
            assert!(!ip.is_loopback() && !ip.is_unspecified());
        }
    }

    /// Димовий тест: виклик не падає, loopback відфільтровано; вміст таблиці залежить від ПК.
    #[test]
    fn established_reads_a_live_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("тест");
        let addr = listener.local_addr().expect("тест");
        let _client = std::net::TcpStream::connect(addr).expect("тест");
        let (_server, _) = listener.accept().expect("тест");
        let rows = established();
        assert!(rows.iter().all(|(_, ip)| !ip.is_loopback()));
    }

    #[test]
    fn reverse_name_of_loopback_does_not_hang() {
        let t = std::time::Instant::now();
        let _ = reverse_name("127.0.0.1".parse().expect("тест"));
        assert!(t.elapsed() < std::time::Duration::from_secs(5));
    }
    #[test]
    fn mapped_loopback_filtered() {
        assert!(!usable(&"::ffff:127.0.0.1".parse().expect("ip")));
        assert!(!usable(&"::ffff:0.0.0.0".parse().expect("ip")));
        assert!(usable(&"::ffff:8.8.8.8".parse().expect("ip")));
    }
}
