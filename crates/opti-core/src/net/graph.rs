//! Граф зв'язків: програми ліворуч, сервери праворуч, лінії між ними.
//!
//! Чиста логіка без WinAPI й UI: групування з'єднань у пари (програма, сервер), ліміти з вузлом
//! «+N інших», стабільний порядок між оновленнями, скорочення доменів і розпізнавання локальних адрес.

use std::collections::HashMap;
use std::net::IpAddr;

pub const MAX_APPS: usize = 8;
pub const MAX_SERVERS: usize = 10;

/// Назва програми без імені (невідомий процес); UI перекладає її, коли `key` порожній.
const SYSTEM_NAME: &str = "System";

/// Одне з'єднання: ключ програми (exe в нижньому регістрі), її назва для показу, віддалена адреса.
pub struct Conn {
    pub app_key: String,
    pub app_name: String,
    pub remote: IpAddr,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ServerKey {
    /// Сервер без відомого імені: окремий вузол, поки адреса не розв'язалась.
    Ip(IpAddr),
    /// Сервер з відомим коротким іменем (нижній регістр): усі його адреси — один вузол.
    Name(String),
    Local,
    Others,
}

pub struct AppNode {
    pub key: String,
    pub name: String,
    pub conns: usize,
}

/// `label` для `Local` і `Others` порожній: підпис ставить UI.
pub struct ServerNode {
    pub key: ServerKey,
    pub label: String,
    pub conns: usize,
    /// Адреси вузла (для підказки), за зростанням; для `Local` і `Others` порожні.
    pub ips: Vec<IpAddr>,
}

pub struct Link {
    pub app: usize,
    pub server: usize,
    pub conns: usize,
}

#[derive(Default)]
pub struct Graph {
    pub apps: Vec<AppNode>,
    pub servers: Vec<ServerNode>,
    pub links: Vec<Link>,
    /// Скільки різних серверів сховано у вузлі «+N інших» (Локальна мережа теж рахується).
    pub hidden: usize,
}

/// IPv4-mapped IPv6 (`::ffff:a.b.c.d`) → IPv4; решта без змін.
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// Приватні, link-local, CGNAT (`100.64.0.0/10`) і петля; IPv6 `fe80::/10`, `fc00::/7`.
pub fn is_local(ip: IpAddr) -> bool {
    match canonical(ip) {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_private() || a.is_link_local() || a.is_loopback() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            a.is_loopback() || s & 0xffc0 == 0xfe80 || s & 0xfe00 == 0xfc00
        }
    }
}

/// Другорівневі зони, де зареєстровану частину домену становлять три мітки.
const SECOND_LEVEL: [&str; 17] = [
    "com.ua", "org.ua", "net.ua", "gov.ua", "edu.ua", "co.uk", "org.uk", "ac.uk", "com.au", "net.au", "co.jp", "ne.jp",
    "com.br", "com.tr", "co.kr", "com.cn", "com.pl",
];

/// Лишає зареєстровану частину домену: `lb-1.iad.github.com.` → `github.com`.
pub fn short_domain(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    if n <= 2 {
        return host;
    }
    let last_two = format!("{}.{}", labels[n - 2], labels[n - 1]);
    let take = if SECOND_LEVEL.contains(&last_two.as_str()) { 3 } else { 2 };
    labels[n - take..].join(".")
}

/// Лишає перші `limit` елементів (вони вже в порядку рангу) і ставить їх у порядку `prev_pos`
/// (попереднє місце елемента, якщо було); нові йдуть після наявних, у порядку рангу.
fn pick_ordered<T>(mut items: Vec<T>, limit: usize, prev_pos: impl Fn(&T) -> Option<usize>) -> Vec<T> {
    items.truncate(limit);
    // sort_by_key стабільний: нові (usize::MAX) лишаються в порядку рангу.
    items.sort_by_key(|i| prev_pos(i).unwrap_or(usize::MAX));
    items
}

/// `names`: ім'я сервера за IP (вже скорочене), якщо відоме; `prev`: граф попереднього оновлення (для порядку).
pub fn build(conns: &[Conn], names: &dyn Fn(IpAddr) -> Option<String>, prev: &Graph) -> Graph {
    // Програми: назва для показу й кількість з'єднань.
    let mut app_stats: HashMap<&str, (&str, usize)> = HashMap::new();
    for c in conns {
        app_stats.entry(c.app_key.as_str()).or_insert((c.app_name.as_str(), 0)).1 += 1;
    }
    let mut ranked: Vec<(&str, &str, usize)> = app_stats.into_iter().map(|(k, (n, c))| (k, n, c)).collect();
    ranked.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
    let prev_apps: HashMap<&str, usize> = prev.apps.iter().enumerate().map(|(i, a)| (a.key.as_str(), i)).collect();
    let apps: Vec<AppNode> = pick_ordered(ranked, MAX_APPS, |a| prev_apps.get(a.0).copied())
        .into_iter()
        .map(|(key, name, conns)| AppNode {
            key: key.to_string(),
            name: if name.is_empty() { SYSTEM_NAME.to_string() } else { name.to_string() },
            conns,
        })
        .collect();
    let app_index: HashMap<&str, usize> = apps.iter().enumerate().map(|(i, a)| (a.key.as_str(), i)).collect();

    // Сервери: рахуємо лише з'єднання показаних програм. Відоме ім'я об'єднує адреси в один вузол.
    let mut pair_counts: HashMap<(usize, ServerKey), usize> = HashMap::new();
    let mut server_counts: HashMap<ServerKey, (usize, Vec<IpAddr>)> = HashMap::new();
    for c in conns {
        let Some(&a) = app_index.get(c.app_key.as_str()) else { continue };
        let ip = canonical(c.remote);
        let (k, member) = if is_local(ip) {
            (ServerKey::Local, None)
        } else {
            let k = names(ip).map_or(ServerKey::Ip(ip), |n| ServerKey::Name(n.to_lowercase()));
            (k, Some(ip))
        };
        *pair_counts.entry((a, k.clone())).or_default() += 1;
        let entry = server_counts.entry(k).or_default();
        entry.0 += 1;
        if let Some(ip) = member {
            if !entry.1.contains(&ip) {
                entry.1.push(ip);
            }
        }
    }
    let mut ranked: Vec<(ServerKey, usize, Vec<IpAddr>)> =
        server_counts.into_iter().map(|(k, (n, mut ips))| (k, n, { ips.sort(); ips })).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let overflow = ranked.len() > MAX_SERVERS;
    let normal = if overflow { MAX_SERVERS - 1 } else { MAX_SERVERS };
    let dropped: usize = ranked.iter().skip(normal).map(|s| s.1).sum();
    let hidden = if overflow { ranked.len() - normal } else { 0 };
    // Місце вузла — найраніше з місць його ключа й адрес у попередньому графі: злитий вузол не стрибає.
    let mut prev_key: HashMap<&ServerKey, usize> = HashMap::new();
    let mut prev_ip: HashMap<IpAddr, usize> = HashMap::new();
    for (i, s) in prev.servers.iter().enumerate() {
        prev_key.insert(&s.key, i);
        for ip in &s.ips {
            prev_ip.entry(*ip).or_insert(i);
        }
    }
    let mut servers: Vec<ServerNode> = pick_ordered(ranked, normal, |(key, _, ips)| {
        prev_key.get(key).copied().into_iter().chain(ips.iter().filter_map(|ip| prev_ip.get(ip).copied())).min()
    })
    .into_iter()
    .map(|(key, conns, ips)| {
        let label = match &key {
            ServerKey::Name(n) => n.clone(),
            ServerKey::Ip(ip) => ip.to_string(),
            _ => String::new(),
        };
        ServerNode { key, label, conns, ips }
    })
    .collect();
    if overflow {
        servers.push(ServerNode { key: ServerKey::Others, label: String::new(), conns: dropped, ips: Vec::new() });
    }
    let server_index: HashMap<&ServerKey, usize> = servers.iter().enumerate().map(|(i, s)| (&s.key, i)).collect();

    // Лінії: пари з відкинутими серверами зливаються в лінію до «інших» (вона остання).
    let mut link_counts: HashMap<(usize, usize), usize> = HashMap::new();
    for ((app, key), n) in pair_counts {
        let server = server_index.get(&key).copied().unwrap_or(servers.len() - 1);
        *link_counts.entry((app, server)).or_default() += n;
    }
    let mut links: Vec<Link> =
        link_counts.into_iter().map(|((app, server), conns)| Link { app, server, conns }).collect();
    links.sort_by_key(|l| (l.app, l.server));
    Graph { apps, servers, links, hidden }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("адреса")
    }
    fn conn(app: &str, remote: &str) -> Conn {
        Conn { app_key: app.into(), app_name: app.into(), remote: ip(remote) }
    }
    fn no_names(_: IpAddr) -> Option<String> {
        None
    }

    #[test]
    fn short_domain_keeps_registrable_part() {
        assert_eq!(short_domain("lb-140-82-112-21-iad.github.com"), "github.com");
        assert_eq!(short_domain("r3---sn-abc.googlevideo.com."), "googlevideo.com");
        assert_eq!(short_domain("www.privatbank.com.ua"), "privatbank.com.ua");
        assert_eq!(short_domain("bbc.co.uk"), "bbc.co.uk");
        assert_eq!(short_domain("localhost"), "localhost");
    }

    #[test]
    fn mapped_and_local_v6() {
        assert_eq!(canonical(ip("::ffff:1.2.3.4")), ip("1.2.3.4"));
        for s in ["fe80::1", "fd00::1", "192.168.1.10", "10.0.0.1", "172.16.0.1", "169.254.1.1"] {
            assert!(is_local(ip(s)), "{s}");
        }
        for s in ["1.1.1.1", "2606:4700::1111"] {
            assert!(!is_local(ip(s)), "{s}");
        }
        let conns = [conn("a", "::ffff:1.2.3.4"), conn("a", "1.2.3.4")];
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.servers.len(), 1);
        assert_eq!(g.servers[0].conns, 2);
    }

    #[test]
    fn build_groups_pairs_and_counts() {
        let conns =
            [conn("chrome", "1.1.1.1"), conn("chrome", "1.1.1.1"), conn("chrome", "8.8.8.8"), conn("code", "1.1.1.1")];
        let g = build(&conns, &no_names, &Graph::default());
        let apps: Vec<_> = g.apps.iter().map(|a| (a.key.as_str(), a.conns)).collect();
        assert_eq!(apps, [("chrome", 3), ("code", 1)]);
        let servers: Vec<_> = g.servers.iter().map(|s| (s.key.clone(), s.conns)).collect();
        assert_eq!(servers, [(ServerKey::Ip(ip("1.1.1.1")), 3), (ServerKey::Ip(ip("8.8.8.8")), 1)]);
        assert_eq!(g.links.len(), 3);
        let l = g.links.iter().find(|l| l.app == 0 && l.server == 0).expect("лінія");
        assert_eq!(l.conns, 2);
    }

    #[test]
    fn local_addresses_merge_into_one_node() {
        let conns = [conn("a", "192.168.1.5"), conn("a", "10.0.0.7")];
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.servers.len(), 1);
        assert_eq!(g.servers[0].key, ServerKey::Local);
        assert_eq!(g.servers[0].conns, 2);
        assert_eq!(g.servers[0].label, "");
    }

    #[test]
    fn build_caps_apps_and_servers() {
        // 20 програм × 15 серверів = 300 з'єднань; перші 8 програм мають по 2 з'єднання на сервер.
        let mut conns = Vec::new();
        for a in 0..20 {
            for s in 0..15 {
                for _ in 0..if a < 8 { 2 } else { 1 } {
                    conns.push(conn(&format!("app{a:02}"), &format!("1.1.{a}.{}", s + 1)));
                }
            }
        }
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.apps.len(), MAX_APPS);
        assert!(g.apps.iter().all(|a| a.key.as_str() < "app08"));
        assert_eq!(g.servers.len(), MAX_SERVERS);
        let last = g.servers.last().expect("сервери");
        assert_eq!(last.key, ServerKey::Others);
        let shown_total: usize = g.apps.iter().map(|a| a.conns).sum();
        let normal: usize = g.servers[..MAX_SERVERS - 1].iter().map(|s| s.conns).sum();
        assert_eq!(last.conns, shown_total - normal);
        assert!(g.links.iter().all(|l| l.app < g.apps.len() && l.server < g.servers.len()));
        // З'єднання відкинутих програм у лінії не потрапляють.
        let linked: usize = g.links.iter().map(|l| l.conns).sum();
        assert_eq!(linked, shown_total);
    }

    #[test]
    fn others_link_goes_to_apps_with_dropped_servers() {
        // 12 серверів: 9 показаних + «інші» (3 відкинуті).
        let conns: Vec<Conn> = (1..=12).map(|s| conn("a", &format!("8.8.8.{s}"))).collect();
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.servers.len(), MAX_SERVERS);
        assert_eq!(g.servers[9].key, ServerKey::Others);
        assert_eq!(g.servers[9].conns, 3);
        let l = g.links.iter().find(|l| l.server == 9).expect("лінія");
        assert_eq!((l.app, l.conns), (0, 3));
        // Рівно 10 серверів — без «інших».
        let g = build(&conns[..10], &no_names, &Graph::default());
        assert_eq!(g.servers.len(), 10);
        assert!(g.servers.iter().all(|s| s.key != ServerKey::Others));
    }

    #[test]
    fn order_is_stable_between_updates() {
        let first = [conn("a", "1.1.1.1"), conn("a", "1.1.1.1"), conn("b", "1.1.1.1")];
        let prev = build(&first, &no_names, &Graph::default());
        let keys: Vec<_> = prev.apps.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(keys, ["a", "b"]);
        let now = [
            conn("a", "1.1.1.1"),
            conn("b", "1.1.1.1"),
            conn("b", "1.1.1.1"),
            conn("b", "1.1.1.1"),
            conn("c", "1.1.1.1"),
            conn("c", "1.1.1.1"),
        ];
        let g = build(&now, &no_names, &prev);
        let keys: Vec<_> = g.apps.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "c"]);
    }

    #[test]
    fn server_keeps_place_when_name_arrives() {
        let conns = [conn("a", "9.9.9.9"), conn("a", "9.9.9.9"), conn("a", "1.2.3.4")];
        let prev = build(&conns, &no_names, &Graph::default());
        let i = prev.servers.iter().position(|s| s.key == ServerKey::Ip(ip("1.2.3.4"))).expect("сервер");
        assert_eq!(prev.servers[i].label, "1.2.3.4");
        let names = |x: IpAddr| (x == ip("1.2.3.4")).then(|| "example.com".to_string());
        let g = build(&conns, &names, &prev);
        assert_eq!(g.servers[i].key, ServerKey::Name("example.com".into()));
        assert_eq!(g.servers[i].label, "example.com");
        assert_eq!(g.servers[i].ips, [ip("1.2.3.4")]);
    }

    fn named<'a>(pairs: &'a [(&str, &str)]) -> impl Fn(IpAddr) -> Option<String> + 'a {
        move |x| pairs.iter().find(|p| ip(p.0) == x).map(|p| p.1.to_string())
    }

    #[test]
    fn same_name_ips_make_one_node_and_one_link() {
        let conns = [conn("a", "140.82.1.1"), conn("a", "140.82.1.2"), conn("b", "140.82.1.2"), conn("a", "9.9.9.9")];
        let names = named(&[("140.82.1.1", "github.com"), ("140.82.1.2", "github.com")]);
        let g = build(&conns, &names, &Graph::default());
        assert_eq!(g.servers.len(), 2);
        let gh = g.servers.iter().position(|s| s.key == ServerKey::Name("github.com".into())).expect("вузол");
        assert_eq!(g.servers[gh].conns, 3);
        assert_eq!(g.servers[gh].ips, [ip("140.82.1.1"), ip("140.82.1.2")]);
        let from_a: Vec<_> = g.links.iter().filter(|l| l.app == 0 && l.server == gh).collect();
        assert_eq!(from_a.len(), 1);
        assert_eq!(from_a[0].conns, 2);
    }

    #[test]
    fn grouping_ignores_name_case() {
        let conns = [conn("a", "1.1.1.1"), conn("a", "2.2.2.2")];
        let names = named(&[("1.1.1.1", "GitHub.com"), ("2.2.2.2", "github.COM")]);
        let g = build(&conns, &names, &Graph::default());
        assert_eq!(g.servers.len(), 1);
        assert_eq!(g.servers[0].label, "github.com");
        assert_eq!(short_domain("LB-1.IAD.GitHub.com."), "github.com");
        assert_eq!(short_domain("WWW.Bbc.CO.uk"), "bbc.co.uk");
    }

    #[test]
    fn merged_node_keeps_earliest_place() {
        // Три різні адреси: 3.3.3.3 (найбільше з'єднань) — перша, далі 1.1.1.1 і 2.2.2.2.
        let conns: Vec<Conn> = ["3.3.3.3", "3.3.3.3", "3.3.3.3", "1.1.1.1", "1.1.1.1", "2.2.2.2"]
            .iter()
            .map(|r| conn("a", r))
            .collect();
        let prev = build(&conns, &no_names, &Graph::default());
        let order: Vec<_> = prev.servers.iter().map(|s| s.key.clone()).collect();
        assert_eq!(order, [3, 1, 2].map(|n| ServerKey::Ip(ip(&format!("{n}.{n}.{n}.{n}")))));
        // 3.3.3.3 і 2.2.2.2 дістали одне ім'я: вузол стає на місце 3.3.3.3, 1.1.1.1 лишається другим.
        let names = named(&[("3.3.3.3", "x.com"), ("2.2.2.2", "x.com")]);
        let g = build(&conns, &names, &prev);
        let keys: Vec<_> = g.servers.iter().map(|s| s.key.clone()).collect();
        assert_eq!(keys, [ServerKey::Name("x.com".into()), ServerKey::Ip(ip("1.1.1.1"))]);
        assert_eq!(g.servers[0].conns, 4);
    }

    #[test]
    fn hidden_counts_distinct_nodes_after_merge() {
        // 12 адрес; пара з однаковим іменем зливається: вузлів 11 → 9 показаних і «інші» з двох.
        let conns: Vec<Conn> = (1..=12).map(|i| conn("a", &format!("8.8.8.{i}"))).collect();
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.hidden, 3);
        let names = named(&[("8.8.8.1", "x.com"), ("8.8.8.2", "x.com")]);
        let g = build(&conns, &names, &Graph::default());
        assert_eq!(g.servers.len(), MAX_SERVERS);
        assert_eq!(g.hidden, 2);
        // Усе вміщується — нічого не сховано.
        let g = build(&conns[..9], &names, &Graph::default());
        assert_eq!(g.hidden, 0);
    }

    #[test]
    fn unknown_pid_is_named_system() {
        let conns = [Conn { app_key: String::new(), app_name: String::new(), remote: ip("1.1.1.1") }];
        let g = build(&conns, &no_names, &Graph::default());
        assert_eq!(g.apps[0].key, "");
        assert_eq!(g.apps[0].name, "System");
    }
}
