//! Тест DNS: пакет запиту, розбір відповіді, один запит по UDP, медіана й сортування серверів.
//!
//! Усі звернення до мережі — лише в `query_ms`; решта — чиста логіка.

use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Провайдери: назва й дві адреси (тестується перша).
pub const PROVIDERS: [(&str, [Ipv4Addr; 2]); 5] = [
    ("Cloudflare", [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(1, 0, 0, 1)]),
    ("Google", [Ipv4Addr::new(8, 8, 8, 8), Ipv4Addr::new(8, 8, 4, 4)]),
    ("Quad9", [Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(149, 112, 112, 112)]),
    ("AdGuard", [Ipv4Addr::new(94, 140, 14, 14), Ipv4Addr::new(94, 140, 15, 15)]),
    ("OpenDNS", [Ipv4Addr::new(208, 67, 222, 222), Ipv4Addr::new(208, 67, 220, 220)]),
];
pub const TEST_DOMAINS: [&str; 6] =
    ["google.com", "youtube.com", "wikipedia.org", "github.com", "microsoft.com", "steampowered.com"];
/// Кругів по всіх доменах.
pub const QUERIES: usize = 5;
pub const TIMEOUT_MS: u32 = 1500;
/// Стільки тайм-аутів поспіль — і сервер вважається таким, що не відповідає.
pub const GIVE_UP_AFTER: usize = 5;
/// Найбільше адрес у списку для відкату.
const MAX_RESTORE: usize = 8;

/// Стандартний рекурсивний запит типу A, класу IN.
pub fn build_query(domain: &str, id: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(18 + domain.len());
    for word in [id, 0x0100, 1, 0, 0, 0] {
        p.extend_from_slice(&word.to_be_bytes());
    }
    for label in domain.trim_matches('.').split('.') {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&[0, 1, 0, 1]);
    p
}

/// Код відповіді (rcode) або `None`, якщо це не відповідь на наш запит.
pub fn parse_response(data: &[u8], id: u16) -> Option<u8> {
    if data.len() < 12 {
        return None;
    }
    let rid = u16::from_be_bytes([data[0], data[1]]);
    let flags = u16::from_be_bytes([data[2], data[3]]);
    if rid != id || flags & 0x8000 == 0 {
        return None;
    }
    Some((flags & 0x000F) as u8)
}

/// Ідентифікатор запиту: лічильник, змішаний із часом (крейта rand немає).
fn next_id() -> u16 {
    static COUNTER: AtomicU16 = AtomicU16::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    (nanos as u16) ^ COUNTER.fetch_add(0x9E37, Ordering::Relaxed)
}

/// Час відповіді сервера в мс. `Some` лише при rcode 0; чужі пакети пропускаються,
/// але загальний час не перевищує `timeout_ms`.
pub fn query_ms(server: SocketAddrV4, domain: &str, timeout_ms: u32) -> Option<u32> {
    let id = next_id();
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    let total = Duration::from_millis(u64::from(timeout_ms));
    let start = Instant::now();
    sock.send_to(&build_query(domain, id), server).ok()?;
    let mut buf = [0u8; 1024];
    loop {
        let left = total.checked_sub(start.elapsed()).filter(|d| !d.is_zero())?;
        sock.set_read_timeout(Some(left)).ok()?;
        let (n, _) = sock.recv_from(&mut buf).ok()?;
        if let Some(rcode) = parse_response(&buf[..n], id) {
            return (rcode == 0).then(|| start.elapsed().as_millis() as u32);
        }
    }
}

/// Заміри одного сервера: `QUERIES` кругів по `TEST_DOMAINS`. Медіана — якщо відповіла
/// щонайменше половина всіх запланованих запитів; `None` — «не відповідає» чи зупинено.
pub fn measure(
    server: SocketAddrV4,
    stop: &AtomicBool,
    mut query: impl FnMut(SocketAddrV4, &str) -> Option<u32>,
) -> Option<u32> {
    let planned = QUERIES * TEST_DOMAINS.len();
    let mut times = Vec::with_capacity(planned);
    let mut streak = 0;
    for _ in 0..QUERIES {
        for domain in TEST_DOMAINS {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            match query(server, domain) {
                Some(ms) => {
                    times.push(ms);
                    streak = 0;
                }
                None => {
                    streak += 1;
                    if streak >= GIVE_UP_AFTER {
                        return None;
                    }
                }
            }
        }
    }
    if times.len() * 2 < planned {
        return None;
    }
    times.sort_unstable();
    let n = times.len();
    Some(if n % 2 == 1 { times[n / 2] } else { (times[n / 2 - 1] + times[n / 2]).div_ceil(2) })
}

/// Назва провайдера, якому належить адреса.
pub fn provider_of(addr: Ipv4Addr) -> Option<&'static str> {
    PROVIDERS.iter().find(|(_, a)| a.contains(&addr)).map(|(n, _)| *n)
}

/// Адреси провайдера за назвою.
pub fn servers_of(name: &str) -> Option<[Ipv4Addr; 2]> {
    PROVIDERS.iter().find(|(n, _)| *n == name).map(|(_, a)| *a)
}

/// Чи можна відкотити DNS до цього списку: до 8 адрес, кожна — звичайна IPv4 чи IPv6;
/// порожній список означає «автоматично».
pub fn restore_ok(servers: &[String]) -> bool {
    servers.len() <= MAX_RESTORE
        && servers.iter().all(|s| match s.parse::<IpAddr>() {
            Ok(IpAddr::V4(a)) => !a.is_unspecified() && !a.is_broadcast() && !a.is_multicast(),
            Ok(IpAddr::V6(a)) => !a.is_unspecified() && !a.is_multicast(),
            Err(_) => false,
        })
}

/// Рядок результату: провайдер або окрема адреса.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    /// Назва провайдера або адреса.
    pub name: String,
    pub addr: Ipv4Addr,
    pub ms: Option<u32>,
    pub current: bool,
    pub provider: bool,
}

/// Сортування за часом; без відповіді — внизу; порядок рівних зберігається.
pub fn rank(mut list: Vec<Measured>) -> Vec<Measured> {
    list.sort_by_key(|m| (m.ms.is_none(), m.ms));
    list
}

/// Що перевіряти: усі провайдери та, якщо перша поточна адреса не належить жодному, — вона окремим першим рядком.
pub fn targets(current: &[Ipv4Addr]) -> Vec<Measured> {
    let first = current.first().copied();
    let mut list = Vec::with_capacity(PROVIDERS.len() + 1);
    if let Some(addr) = first.filter(|a| provider_of(*a).is_none()) {
        list.push(Measured { name: addr.to_string(), addr, ms: None, current: true, provider: false });
    }
    for (name, addrs) in PROVIDERS {
        let current = first.is_some_and(|a| addrs.contains(&a));
        list.push(Measured { name: name.to_string(), addr: addrs[0], ms: None, current, provider: true });
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{SocketAddr, UdpSocket};
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[test]
    fn query_packet_matches_old_format() {
        let mut want = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        want.extend_from_slice(b"\x06google\x03com\x00");
        want.extend_from_slice(&[0, 1, 0, 1]);
        assert_eq!(build_query("google.com", 0x1234), want);
    }

    #[test]
    fn response_needs_our_id_and_answer_bit() {
        let pkt = |id: u16, flags: u16| {
            let mut v = id.to_be_bytes().to_vec();
            v.extend_from_slice(&flags.to_be_bytes());
            v.extend_from_slice(&[0; 8]);
            v
        };
        assert_eq!(parse_response(&pkt(7, 0x8180), 7), Some(0));
        assert_eq!(parse_response(&pkt(8, 0x8180), 7), None);
        assert_eq!(parse_response(&pkt(7, 0x0100), 7), None);
        assert_eq!(parse_response(&pkt(7, 0x8183), 7), Some(3));
        assert_eq!(parse_response(&[0; 5], 0), None);
    }

    /// Підставний сервер: на один запит шле (за потреби) чужий пакет, потім правильну відповідь.
    fn fake_server(foreign_first: bool, rcode: u16) -> SocketAddrV4 {
        let sock = UdpSocket::bind("127.0.0.1:0").expect("порт");
        let SocketAddr::V4(addr) = sock.local_addr().expect("адреса") else { panic!("не v4") };
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let Ok((n, from)) = sock.recv_from(&mut buf) else { return };
            let mut reply = buf[..n].to_vec();
            if foreign_first {
                let mut other = reply.clone();
                other[0] ^= 0xFF;
                other[2] |= 0x81;
                let _ = sock.send_to(&other, from);
            }
            let flags = 0x8180 | rcode;
            reply[2..4].copy_from_slice(&flags.to_be_bytes());
            let _ = sock.send_to(&reply, from);
        });
        addr
    }

    #[test]
    fn query_to_local_fake_server_answers() {
        assert!(query_ms(fake_server(false, 0), "google.com", 1000).is_some());
    }

    #[test]
    fn foreign_id_is_ignored() {
        assert!(query_ms(fake_server(true, 0), "google.com", 1000).is_some());
    }

    #[test]
    fn error_rcode_is_not_an_answer() {
        assert_eq!(query_ms(fake_server(false, 3), "google.com", 1000), None);
    }

    #[test]
    fn silent_server_times_out() {
        let sock = UdpSocket::bind("127.0.0.1:0").expect("порт");
        let SocketAddr::V4(addr) = sock.local_addr().expect("адреса") else { panic!("не v4") };
        let start = std::time::Instant::now();
        assert_eq!(query_ms(addr, "google.com", 200), None);
        assert!(start.elapsed() < Duration::from_millis(1500));
    }

    const ADDR: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, 1), 53);

    #[test]
    fn silent_server_is_none_after_five_timeouts() {
        let mut calls = 0;
        let r = measure(ADDR, &AtomicBool::new(false), |_, _| {
            calls += 1;
            None
        });
        assert_eq!((r, calls), (None, 5));
    }

    #[test]
    fn median_needs_half_answers() {
        // З 30 запитів відповідають парні (15); для 14 остання парна мовчить.
        let run = |skip_last: bool| {
            let mut i = 0u32;
            measure(ADDR, &AtomicBool::new(false), |_, _| {
                i += 1;
                (i % 2 == 0 && !(skip_last && i == 30)).then_some(i)
            })
        };
        assert!(run(false).is_some());
        assert_eq!(run(true), None);
    }

    #[test]
    fn median_of_even_count_rounds_up() {
        let mut i = 0;
        let r = measure(ADDR, &AtomicBool::new(false), |_, _| {
            i += 1;
            Some(if i % 2 == 0 { 11 } else { 20 })
        });
        assert_eq!(r, Some(16)); // 15 по 11 і 15 по 20: (11 + 20) / 2 вгору
    }

    #[test]
    fn stop_flag_cancels() {
        let mut calls = 0;
        let r = measure(ADDR, &AtomicBool::new(true), |_, _| {
            calls += 1;
            Some(1)
        });
        assert_eq!((r, calls), (None, 0));
    }

    #[test]
    fn answer_resets_timeout_streak() {
        let mut i = 0;
        let r = measure(ADDR, &AtomicBool::new(false), |_, _| {
            i += 1;
            (i % 5 != 0).then_some(10) // серія тайм-аутів ніколи не сягає 5
        });
        assert_eq!(r, Some(10));
    }

    fn row(name: &str, ms: Option<u32>) -> Measured {
        Measured { name: name.into(), addr: Ipv4Addr::UNSPECIFIED, ms, current: false, provider: true }
    }

    #[test]
    fn rank_puts_silent_last() {
        let ranked = rank(vec![row("a", None), row("b", Some(30)), row("c", Some(12))]);
        let names: Vec<_> = ranked.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["c", "b", "a"]);
    }

    #[test]
    fn rank_is_stable_for_equal() {
        let ranked = rank(vec![row("a", Some(5)), row("b", Some(5)), row("c", None), row("d", None)]);
        let names: Vec<_> = ranked.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d"]);
    }

    #[test]
    fn current_provider_is_marked_not_duplicated() {
        let t = targets(&[Ipv4Addr::new(1, 1, 1, 1)]);
        assert_eq!(t.len(), 5);
        let cur: Vec<_> = t.iter().filter(|m| m.current).collect();
        assert_eq!(cur.len(), 1);
        assert_eq!(cur[0].name, "Cloudflare");
        assert!(cur[0].provider);
        assert!(t.iter().all(|m| m.ms.is_none()));
    }

    #[test]
    fn current_router_is_its_own_row() {
        let t = targets(&[Ipv4Addr::new(192, 168, 1, 1)]);
        assert_eq!(t.len(), 6);
        assert!(t[0].current && !t[0].provider);
        assert_eq!(t[0].addr, Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(t[0].name, "192.168.1.1");
        assert_eq!(t.iter().filter(|m| m.current).count(), 1);
    }

    #[test]
    fn no_current_dns_gives_only_providers() {
        let t = targets(&[]);
        assert_eq!(t.len(), 5);
        assert!(t.iter().all(|m| !m.current));
    }

    #[test]
    fn provider_lookups() {
        assert_eq!(provider_of(Ipv4Addr::new(8, 8, 4, 4)), Some("Google"));
        assert_eq!(provider_of(Ipv4Addr::new(1, 2, 3, 4)), None);
        assert_eq!(servers_of("Quad9"), Some([Ipv4Addr::new(9, 9, 9, 9), Ipv4Addr::new(149, 112, 112, 112)]));
        assert_eq!(servers_of("Nope"), None);
    }

    #[test]
    fn restore_ok_rules() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(restore_ok(&[]));
        assert!(restore_ok(&s(&["1.2.3.4"])));
        assert!(restore_ok(&s(&[
            "1.2.3.4", "5.6.7.8", "1.1.1.1", "2.2.2.2", "3.3.3.3", "4.4.4.4", "5.5.5.5", "6.6.6.6"
        ])));
        assert!(!restore_ok(&s(&["0.0.0.0"])));
        assert!(!restore_ok(&s(&["255.255.255.255"])));
        assert!(!restore_ok(&s(&["224.0.0.1"])));
        assert!(restore_ok(&s(&["9.9.9.9", "2620:fe::fe"])));
        assert!(!restore_ok(&s(&["::"])));
        assert!(!restore_ok(&s(&["ff02::1"])));
        assert!(!restore_ok(&s(&["x"])));
        assert!(!restore_ok(&s(&["1.1.1.1"; 9])));
    }
}
