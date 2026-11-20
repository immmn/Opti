//! Мережа тільки для читання: адаптери, маршрут за замовчуванням, ICMP-пінг і перевірка TCP.
//! Усе викликається зі сторожового потоку кожні 2 с, тому ніщо не блокує довше за свій тайм-аут.

use crate::reg::{self, Hive};
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpStream};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIpForwardTable2, GetIpInterfaceEntry, IcmpCloseHandle, IcmpCreateFile,
    IcmpSendEcho2, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, ICMP_ECHO_REPLY,
    IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DNS_SERVER_ADDRESS_XP, IP_ADAPTER_GATEWAY_ADDRESS_LH,
    IP_ADAPTER_UNICAST_ADDRESS_LH, MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

const ERROR_BUFFER_OVERFLOW: u32 = 111;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_LOOPBACK: u32 = 24;
const IF_TYPE_WIFI: u32 = 71;
const IF_OPER_STATUS_UP: i32 = 1;
const IP_SUCCESS: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Wifi,
    Ethernet,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub index: u32,
    pub guid: String,
    pub name: String,
    pub description: String,
    pub kind: AdapterKind,
    pub up: bool,
    pub link_mbps: Option<u64>,
    pub ipv4: Vec<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    /// У реєстрі інтерфейсу задано власні DNS (`NameServer` непорожній).
    pub dns_manual: bool,
}

/// Рядок із нуль-термінованого UTF-16.
///
/// # Safety
/// `p` — null або вказівник на живий рядок із нулем.
unsafe fn wide_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: за умовою функції рядок живий і закінчується нулем.
    unsafe {
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

/// IPv4 з адреси сокета; `None`, якщо це не IPv4.
///
/// # Safety
/// `sa.lpSockaddr` — null або вказівник на живу структуру адреси.
unsafe fn ipv4_of(sa: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    // SAFETY: за умовою функції вказівник живий; для AF_INET за ним лежить SOCKADDR_IN.
    unsafe {
        if sa.lpSockaddr.is_null() || (*sa.lpSockaddr).sa_family != AF_INET {
            return None;
        }
        let v4 = &*sa.lpSockaddr.cast::<SOCKADDR_IN>();
        Some(Ipv4Addr::from(v4.sin_addr.S_un.S_addr.to_ne_bytes()))
    }
}

fn dns_manual(guid: &str) -> bool {
    let path = format!(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{guid}");
    reg::open(Hive::LocalMachine, &path, false)
        .and_then(|k| k.string("NameServer"))
        .is_some_and(|s| !s.trim().is_empty())
}

/// Свої DNS адаптера (GUID) обох родин: спершу IPv4 з `Tcpip`, далі IPv6 з `Tcpip6`.
/// Порожньо — адреси автоматичні. `adapters()` бачить лише IPv4, тому тут читається реєстр.
pub fn manual_dns(guid: &str) -> Vec<IpAddr> {
    let read = |family: &str| {
        let path = format!(r"SYSTEM\CurrentControlSet\Services\{family}\Parameters\Interfaces\{guid}");
        reg::open(Hive::LocalMachine, &path, false)
            .and_then(|k| k.string("NameServer"))
            .map(|s| crate::dnsset::parse_name_servers(&s))
            .unwrap_or_default()
    };
    let mut list = read("Tcpip");
    list.extend(read("Tcpip6"));
    list
}

pub fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    // u64 — щоб буфер був вирівняний під структури.
    let mut buf: Vec<u64> = vec![0; 16 * 1024 / 8];
    let mut size = (buf.len() * 8) as u32;
    let mut status = 0;
    for _ in 0..3 {
        // SAFETY: буфер живий і має розмір `size` байтів; система заповнює його списком структур.
        status = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                flags,
                null(),
                buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        if status != ERROR_BUFFER_OVERFLOW {
            break;
        }
        buf = vec![0; (size as usize).div_ceil(8)];
    }
    if status != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    // SAFETY: список лежить у `buf`, що живе до кінця функції; вказівники Next і рядків — усередині нього.
    unsafe {
        let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !cur.is_null() {
            let a = &*cur;
            cur = a.Next;
            if a.IfType == IF_TYPE_LOOPBACK {
                continue;
            }
            let guid = if a.AdapterName.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(a.AdapterName.cast()).to_string_lossy().into_owned()
            };
            let mut ipv4 = Vec::new();
            let mut u: *const IP_ADAPTER_UNICAST_ADDRESS_LH = a.FirstUnicastAddress;
            while !u.is_null() {
                ipv4.extend(ipv4_of(&(*u).Address));
                u = (*u).Next;
            }
            let mut gateway = None;
            let mut g: *const IP_ADAPTER_GATEWAY_ADDRESS_LH = a.FirstGatewayAddress;
            while !g.is_null() {
                gateway = gateway.or(ipv4_of(&(*g).Address));
                g = (*g).Next;
            }
            let mut dns = Vec::new();
            let mut d: *const IP_ADAPTER_DNS_SERVER_ADDRESS_XP = a.FirstDnsServerAddress;
            while !d.is_null() {
                dns.extend(ipv4_of(&(*d).Address));
                d = (*d).Next;
            }
            let speed = a.ReceiveLinkSpeed.min(a.TransmitLinkSpeed);
            let link_mbps = (speed != 0 && speed != u64::MAX).then_some(speed / 1_000_000);
            out.push(Adapter {
                index: a.Anonymous1.Anonymous.IfIndex,
                dns_manual: dns_manual(&guid),
                guid,
                name: wide_to_string(a.FriendlyName),
                description: wide_to_string(a.Description),
                kind: match a.IfType {
                    IF_TYPE_WIFI => AdapterKind::Wifi,
                    IF_TYPE_ETHERNET => AdapterKind::Ethernet,
                    _ => AdapterKind::Other,
                },
                up: a.OperStatus == IF_OPER_STATUS_UP,
                link_mbps,
                ipv4,
                gateway,
                dns,
            });
        }
    }
    out
}

/// Інтерфейс маршруту `0.0.0.0/0` з найменшою сумою метрик (маршруту й інтерфейсу).
/// Маршрути без шлюзу (тунелі, віртуальні) не беруться.
pub fn default_route() -> Option<u32> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
    // SAFETY: таблицю виділяє система й звільняє FreeMibTable; рядки читаються в її межах.
    unsafe {
        if GetIpForwardTable2(AF_INET, &mut table) != 0 || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut best: Option<(u64, u32)> = None;
        for row in rows {
            if row.DestinationPrefix.PrefixLength != 0
                || row.DestinationPrefix.Prefix.Ipv4.sin_addr.S_un.S_addr != 0
                || row.NextHop.Ipv4.sin_addr.S_un.S_addr == 0
            {
                continue;
            }
            let mut itf: MIB_IPINTERFACE_ROW = zeroed();
            itf.Family = AF_INET;
            itf.InterfaceIndex = row.InterfaceIndex;
            if GetIpInterfaceEntry(&mut itf) != 0 {
                continue;
            }
            let sum = u64::from(row.Metric) + u64::from(itf.Metric);
            if best.is_none_or(|(m, _)| sum < m) {
                best = Some((sum, row.InterfaceIndex));
            }
        }
        FreeMibTable(table.cast());
        best.map(|(_, i)| i)
    }
}

/// Ехо-запит ICMP; `Some(мс)` — відповідь прийшла. Дескриптор відкривається й закривається в кожному виклику.
pub fn ping(addr: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
    // SAFETY: дескриптор створено тут і закрито перед виходом; буфери живі весь виклик.
    unsafe {
        let handle = IcmpCreateFile();
        if handle.is_null() || handle as isize == -1 {
            return None;
        }
        let payload = [0x61u8; 32];
        // З запасом для ICMP_ECHO_REPLY + даних + ICMP_ERROR_INFO; u64 — для вирівнювання.
        let mut reply = [0u64; 64];
        let replies = IcmpSendEcho2(
            handle,
            null_mut(),
            None,
            null(),
            u32::from_ne_bytes(addr.octets()),
            payload.as_ptr().cast(),
            payload.len() as u16,
            null(),
            reply.as_mut_ptr().cast(),
            size_of::<[u64; 64]>() as u32,
            timeout_ms,
        );
        let result = if replies > 0 {
            let r = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
            (r.Status == IP_SUCCESS).then_some(r.RoundTripTime)
        } else {
            None
        };
        IcmpCloseHandle(handle);
        result
    }
}

/// З'єднання TCP; `Some(мс)` — порт прийняв з'єднання.
pub fn tcp_reachable(addr: SocketAddrV4, timeout_ms: u32) -> Option<u32> {
    let start = Instant::now();
    TcpStream::connect_timeout(&addr.into(), Duration::from_millis(u64::from(timeout_ms.max(1)))).ok()?;
    Some(start.elapsed().as_millis() as u32)
}

/// Швидка картка, що працює на 100 Мбіт/с: майже завжди поганий кабель чи порт.
pub fn link_warning(adapter: &Adapter) -> bool {
    const FAST: [&str; 6] = ["gbe", "gigabit", "2.5g", "2.5 g", "10g", "killer"];
    let d = adapter.description.to_lowercase();
    adapter.link_mbps == Some(100) && FAST.iter().any(|f| d.contains(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn fake(description: &str, mbps: u64) -> Adapter {
        Adapter {
            index: 1,
            guid: String::new(),
            name: "x".into(),
            description: description.into(),
            kind: AdapterKind::Ethernet,
            up: true,
            link_mbps: Some(mbps),
            ipv4: vec![],
            gateway: None,
            dns: vec![],
            dns_manual: false,
        }
    }

    #[test]
    fn adapters_have_names_and_unique_indexes() {
        let list = adapters();
        let mut seen = std::collections::HashSet::new();
        for a in &list {
            assert!(!a.name.is_empty());
            assert!(seen.insert(a.index), "повторний індекс {}", a.index);
        }
    }

    #[test]
    fn default_route_points_to_a_listed_adapter() {
        if let Some(i) = default_route() {
            assert!(adapters().iter().any(|a| a.index == i));
        }
    }

    #[test]
    fn loopback_ping_answers() {
        assert!(ping(Ipv4Addr::LOCALHOST, 1000).is_some());
    }

    #[test]
    fn unroutable_ping_times_out_quickly() {
        let t = Instant::now();
        assert_eq!(ping(Ipv4Addr::new(192, 0, 2, 1), 300), None);
        assert!(t.elapsed().as_millis() < 1500);
    }

    #[test]
    fn link_warning_only_for_fast_card_on_100() {
        assert!(link_warning(&fake("Realtek PCIe GbE Family Controller", 100)));
        assert!(!link_warning(&fake("Realtek PCIe GbE Family Controller", 1000)));
        assert!(!link_warning(&fake("Intel Wi-Fi 6 AX201", 100)));
    }

    #[test]
    fn tcp_to_closed_local_port_is_none() {
        assert_eq!(tcp_reachable(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1), 300), None);
    }
}
