//! Картка «Зв'язки» на вкладці «Мережа»: які програми з'єднані з якими серверами.
//!
//! Дані збирає потік `opti-net-graph` (таблиця TCP + назви процесів) раз на крок таймера вкладки
//! — не частіше одного потоку одночасно. Імена серверів (зворотний DNS) розв'язує потік
//! `opti-net-names`: він живе, лише поки в черзі є адреси. Усе інше (граф, кеш, моделі) — у потоці
//! інтерфейсу, тож замків майже немає.

use crate::models::bind;
use crate::{GraphLink, GraphNode, Net};
use opti_core::i18n;
use opti_core::net::graph::{self, canonical, is_local, short_domain, Conn, Graph, ServerKey};
use opti_core::settings::{effective_motion, Motion};
use opti_core::system::tier::Tier;
use opti_win::{procs, tcptable};
use slint::VecModel;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Скільки імен тримає кеш.
const NAME_CACHE: usize = 512;
/// Як часто потік імен віддає знайдене вікну, поки черга ще не порожня.
const FLUSH_EVERY: Duration = Duration::from_secs(1);

/// Кеш імен серверів із витісненням найстарших: `None` — імені немає (теж відповідь).
#[derive(Default)]
struct NameCache {
    map: HashMap<IpAddr, Option<String>>,
    order: VecDeque<IpAddr>,
}

impl NameCache {
    fn insert(&mut self, ip: IpAddr, name: Option<String>) {
        if self.map.insert(ip, name).is_none() {
            self.order.push_back(ip);
        }
        while self.map.len() > NAME_CACHE {
            match self.order.pop_front() {
                Some(old) => {
                    self.map.remove(&old);
                }
                None => break,
            }
        }
    }

    /// `None` — адресу ще не питали; `Some(None)` — питали, імені немає.
    fn get(&self, ip: &IpAddr) -> Option<&Option<String>> {
        self.map.get(ip)
    }
}

#[derive(Default)]
struct State {
    /// З'єднання останнього опитування (щоб перебудувати граф, коли прийшли імена).
    conns: Vec<Conn>,
    graph: Graph,
    /// Перше опитування вже було.
    ready: bool,
    /// Знімок: справжнього опитування немає.
    sample: bool,
    names: NameCache,
    /// Адреси, що вже в черзі чи в роботі, — щоб питати один раз.
    asked: HashSet<IpAddr>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static APPS: Rc<VecModel<GraphNode>> = Rc::new(VecModel::default());
    static SERVERS: Rc<VecModel<GraphNode>> = Rc::new(VecModel::default());
    static LINKS: Rc<VecModel<GraphLink>> = Rc::new(VecModel::default());
}

/// Потік збору працює (не більше одного).
static COLLECTING: AtomicBool = AtomicBool::new(false);
/// Черга адрес для імен і прапор «потік імен живий» — під одним замком, щоб потік не вийшов,
/// поки хтось щойно поставив адресу.
static QUEUE: Mutex<(VecDeque<IpAddr>, bool)> = Mutex::new((VecDeque::new(), false));
/// Назви програм за шляхом файлу: опис читається з диска один раз.
static APP_NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

// ---------------------------------------------------------------- опитування

/// Раз на крок таймера вкладки: зібрати з'єднання у фоні й показати граф.
pub fn poll() {
    if with_state(|s| s.sample) || COLLECTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("opti-net-graph".into()).spawn(|| {
        let conns = collect();
        let _ = slint::invoke_from_event_loop(move || {
            COLLECTING.store(false, Ordering::Release);
            with_state(|s| {
                s.conns = conns;
                s.ready = true;
            });
            rebuild();
            crate::ui::refresh_net();
        });
    });
    if spawned.is_err() {
        COLLECTING.store(false, Ordering::Release);
    }
}

/// Встановлені з'єднання з назвами програм. Невідомий процес — порожній ключ і назва.
fn collect() -> Vec<Conn> {
    let exes: HashMap<u32, String> = procs::list().into_iter().collect();
    let mut by_pid: HashMap<u32, (String, String)> = HashMap::new();
    tcptable::established()
        .into_iter()
        .map(|(pid, remote)| {
            let (app_key, app_name) = by_pid.entry(pid).or_insert_with(|| app_of(pid, &exes)).clone();
            Conn { app_key, app_name, remote }
        })
        .collect()
}

/// (ключ, назва) процесу: ключ — exe у нижньому регістрі, назва — як на сторінці «Процеси»
/// (опис файлу, інакше ім'я файлу без розширення, інакше ключ без `.exe`).
fn app_of(pid: u32, exes: &HashMap<u32, String>) -> (String, String) {
    let Some(key) = exes.get(&pid).filter(|k| !k.is_empty()) else {
        return (String::new(), String::new());
    };
    let path = procs::path(pid);
    let name = path
        .as_deref()
        .and_then(described)
        .or_else(|| path.as_deref().and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| key.strip_suffix(".exe").unwrap_or(key).to_string());
    (key.clone(), name)
}

/// Опис файлу з кешу за шляхом; `None` — опису немає.
fn described(path: &str) -> Option<String> {
    if let Some(hit) = APP_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(path)) {
        return Some(hit.clone()).filter(|n| !n.is_empty());
    }
    let name = procs::file_description(path).unwrap_or_default();
    let mut guard = APP_NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() >= NAME_CACHE {
        map.clear();
    }
    map.insert(path.to_string(), name.clone());
    Some(name).filter(|n| !n.is_empty())
}

// ---------------------------------------------------------------- імена

/// Перебудувати граф зі збережених з'єднань і кешу імен; невідомі адреси — у чергу імен.
fn rebuild() {
    let unknown = with_state(|s| {
        let prev = std::mem::take(&mut s.graph);
        let names = &s.names;
        let lookup = |ip: IpAddr| names.get(&ip).cloned().flatten();
        s.graph = graph::build(&s.conns, &lookup, &prev);
        let mut unknown = Vec::new();
        for server in &s.graph.servers {
            if let ServerKey::Ip(ip) = server.key {
                if s.names.get(&ip).is_none() && s.asked.insert(ip) {
                    unknown.push(ip);
                }
            }
        }
        unknown
    });
    enqueue(unknown);
}

/// Ставить адреси в чергу й будить потік імен, якщо він не працює.
fn enqueue(ips: Vec<IpAddr>) {
    if ips.is_empty() {
        return;
    }
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    q.0.extend(ips);
    if q.1 {
        return;
    }
    q.1 = true;
    let spawned = std::thread::Builder::new().name("opti-net-names".into()).spawn(resolve_queue);
    if spawned.is_err() {
        q.1 = false;
        q.0.clear();
        drop(q);
        with_state(|s| s.asked.clear());
    }
}

/// Потік імен: розв'язує адреси з черги й виходить, коли вона порожня.
fn resolve_queue() {
    let mut done: Vec<(IpAddr, Option<String>)> = Vec::new();
    let mut last = Instant::now();
    loop {
        let ip = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            match q.0.pop_front() {
                Some(ip) => ip,
                None => {
                    q.1 = false;
                    drop(q);
                    flush(done);
                    return;
                }
            }
        };
        let name = tcptable::reverse_name(ip).map(|n| short_domain(&n));
        done.push((ip, name));
        // Одне оновлення на пачку: не частіше раз на секунду, а останнє — коли черга спорожніла.
        if last.elapsed() >= FLUSH_EVERY {
            flush(std::mem::take(&mut done));
            last = Instant::now();
        }
    }
}

/// Кладе знайдені імена в кеш і перебудовує граф один раз.
fn flush(done: Vec<(IpAddr, Option<String>)>) {
    if done.is_empty() {
        return;
    }
    let _ = slint::invoke_from_event_loop(move || {
        with_state(|s| {
            for (ip, name) in done {
                s.names.insert(ip, name);
                s.asked.remove(&ip);
            }
        });
        rebuild();
        crate::ui::refresh_net();
    });
}

// ---------------------------------------------------------------- показ

/// Вузли й лінії для Slint: уже з перекладеними підписами.
#[derive(Default, Debug, PartialEq)]
struct View {
    apps: Vec<GraphNode>,
    servers: Vec<GraphNode>,
    links: Vec<GraphLink>,
}

/// Центри вузлів колонки як частка висоти схеми: рівні проміжки, один вузол — посередині.
fn centers(n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f32 + 0.5) / n as f32).collect()
}

/// Скільки різних зовнішніх серверів сховано у вузлі «+N інших»: усі різні адреси з'єднань показаних
/// програм мінус показані сервери-адреси.
fn hidden_servers(g: &Graph, conns: &[Conn]) -> usize {
    let shown_apps: HashSet<&str> = g.apps.iter().map(|a| a.key.as_str()).collect();
    let all: HashSet<IpAddr> = conns
        .iter()
        .filter(|c| shown_apps.contains(c.app_key.as_str()))
        .map(|c| canonical(c.remote))
        .filter(|ip| !is_local(*ip))
        .collect();
    let shown = g.servers.iter().filter(|s| matches!(s.key, ServerKey::Ip(_))).count();
    // Локальна мережа теж могла потрапити під «інших».
    let local_hidden = !g.servers.iter().any(|s| s.key == ServerKey::Local)
        && conns.iter().any(|c| shown_apps.contains(c.app_key.as_str()) && is_local(c.remote));
    all.len().saturating_sub(shown) + usize::from(local_hidden)
}

/// Біти зв'язків вузла: біт j — є лінія до вузла j іншої колонки (вузлів не більше 10).
fn peers(others: impl Iterator<Item = usize>) -> i32 {
    others.fold(0, |bits, j| bits | 1 << j)
}

fn view(g: &Graph, conns: &[Conn]) -> View {
    let ay = centers(g.apps.len());
    let sy = centers(g.servers.len());
    let apps = g
        .apps
        .iter()
        .zip(&ay)
        .enumerate()
        .map(|(i, (a, &y))| GraphNode {
            // Невідомий процес (порожній ключ) показується як «Система».
            label: if a.key.is_empty() { i18n::t("net.graph.system") } else { a.name.clone() }.into(),
            count: a.conns as i32,
            y,
            kind: "app".into(),
            peers: peers(g.links.iter().filter(|l| l.app == i).map(|l| l.server)),
        })
        .collect();
    let servers = g
        .servers
        .iter()
        .zip(&sy)
        .enumerate()
        .map(|(i, (s, &y))| {
            let (label, kind, count) = match s.key {
                ServerKey::Ip(_) => (s.label.clone(), "server", s.conns),
                ServerKey::Local => (i18n::t("net.graph.local"), "local", s.conns),
                ServerKey::Others => {
                    let n = hidden_servers(g, conns).max(1);
                    (i18n::tv("net.graph.others", &[("n", &n.to_string())]), "others", n)
                }
            };
            let peers = peers(g.links.iter().filter(|l| l.server == i).map(|l| l.app));
            GraphNode { label: label.into(), count: count as i32, y, kind: kind.into(), peers }
        })
        .collect();
    let links = g
        .links
        .iter()
        .map(|l| GraphLink {
            app: l.app as i32,
            server: l.server as i32,
            conns: l.conns as i32,
            y1: ay[l.app],
            y2: sy[l.server],
        })
        .collect();
    View { apps, servers, links }
}

/// Показує граф у вікні (кличе `netpage::fill`).
pub fn fill(g: &Net, down: f64) {
    let (view, ready) = with_state(|s| (view(&s.graph, &s.conns), s.ready));
    let motion = state_motion();
    g.set_graph_ready(ready);
    g.set_graph_motion(motion);
    g.set_graph_pulse(pulse(down));
    APPS.with(|m| bind(m, view.apps, || g.get_graph_apps(), |v| g.set_graph_apps(v)));
    SERVERS.with(|m| bind(m, view.servers, || g.get_graph_servers(), |v| g.set_graph_servers(v)));
    LINKS.with(|m| bind(m, view.links, || g.get_graph_links(), |v| g.set_graph_links(v)));
}

/// Рівень анімацій для Slint: 0 — вимкнено, 1 — переходи, 2 — жива.
fn state_motion() -> i32 {
    let setting = crate::state::app().settings().motion;
    motion_level(setting, crate::home::tier())
}

fn motion_level(setting: Option<Motion>, tier: Tier) -> i32 {
    match effective_motion(setting, tier) {
        Motion::Off => 0,
        Motion::Transitions => 1,
        Motion::Live => 2,
    }
}

/// Пульс крапок 0..1 за швидкістю прийому: нижче 2 КБ/с — 0 (крапок немає), далі логарифмічно
/// до 1 при 12,5 МБ/с (≈ 100 Мбіт/с).
pub fn pulse(down_bytes_per_sec: f64) -> f32 {
    const LOW: f64 = 2_000.0;
    const HIGH: f64 = 12_500_000.0;
    if down_bytes_per_sec.is_nan() || down_bytes_per_sec <= LOW {
        return 0.0;
    }
    ((down_bytes_per_sec / LOW).ln() / (HIGH / LOW).ln()).clamp(0.0, 1.0) as f32
}

// ---------------------------------------------------------------- знімок

/// Знімок: `graph` зі зразка — масив `{"app", "host", "conns"}`. Хост `"local"` — локальна мережа,
/// адреса — сервер без імені, решта — доменне ім'я. Порожня назва програми — невідомий процес.
pub fn load_sample(json: &serde_json::Value) {
    let conns = sample_conns(json);
    // Назви доменів — у кеші під вигаданими адресами з діапазону для документації.
    let mut names = NameCache::default();
    for (ip, host) in sample_hosts(json) {
        names.insert(ip, Some(host));
    }
    // Сервер зі зразка без імені: адреса лишається як є, зворотного DNS не питаємо.
    for item in json.as_array().into_iter().flatten() {
        if let Some(ip) = item["host"].as_str().and_then(|h| h.parse::<IpAddr>().ok()) {
            names.insert(ip, None);
        }
    }
    with_state(|s| {
        s.sample = true;
        s.ready = true;
        s.conns = conns;
        s.names = names;
    });
    rebuild();
}

/// Вигадана адреса для імені хоста зі зразка: `203.0.113.N` (TEST-NET-3, не локальна).
fn sample_hosts(json: &serde_json::Value) -> Vec<(IpAddr, String)> {
    let mut hosts: Vec<String> = Vec::new();
    for item in json.as_array().into_iter().flatten() {
        let host = item["host"].as_str().unwrap_or_default();
        if host != "local" && host.parse::<IpAddr>().is_err() && !hosts.iter().any(|h| h == host) {
            hosts.push(host.to_string());
        }
    }
    hosts.into_iter().enumerate().map(|(i, h)| (IpAddr::from([203, 0, 113, (i + 1) as u8]), short_domain(&h))).collect()
}

fn sample_conns(json: &serde_json::Value) -> Vec<Conn> {
    let hosts = sample_hosts(json);
    let mut conns = Vec::new();
    for item in json.as_array().into_iter().flatten() {
        let app = item["app"].as_str().unwrap_or_default();
        let host = item["host"].as_str().unwrap_or_default();
        let remote = if host == "local" {
            IpAddr::from([192, 168, 1, 10])
        } else if let Ok(ip) = host.parse::<IpAddr>() {
            ip
        } else {
            hosts.iter().find(|(_, h)| *h == short_domain(host)).map_or(IpAddr::from([203, 0, 113, 250]), |h| h.0)
        };
        for _ in 0..item["conns"].as_u64().unwrap_or(1) {
            conns.push(Conn { app_key: app.to_lowercase(), app_name: app.to_string(), remote });
        }
    }
    conns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> serde_json::Value {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../../../docs/screenshots/net-sample.json")).expect("зразок");
        all["graph"].clone()
    }

    #[test]
    fn pending_name_shows_ip() {
        let conns = [Conn { app_key: "a.exe".into(), app_name: "A".into(), remote: "1.2.3.4".parse().expect("ip") }];
        let g = graph::build(&conns, &|_| None, &Graph::default());
        let v = view(&g, &conns);
        assert_eq!(v.servers.len(), 1);
        assert_eq!(v.servers[0].label.as_str(), "1.2.3.4");
        assert_eq!(v.servers[0].kind.as_str(), "server");
    }

    #[test]
    fn sample_graph_fills_nodes() {
        let json = sample();
        let conns = sample_conns(&json);
        let names: HashMap<IpAddr, String> = sample_hosts(&json).into_iter().collect();
        let g = graph::build(&conns, &|ip| names.get(&ip).cloned(), &Graph::default());
        let v = view(&g, &conns);
        assert_eq!(v.apps.len(), 5);
        assert_eq!(v.servers.len(), 7);
        assert_eq!(v.apps.iter().map(|n| n.count).sum::<i32>(), 16);
        assert_eq!(v.servers.iter().map(|n| n.count).sum::<i32>(), 16);
        assert_eq!(v.links.iter().map(|l| l.conns).sum::<i32>(), 16);
        for col in [&v.apps, &v.servers] {
            assert!(col.iter().all(|n| (0.0..=1.0).contains(&n.y)));
            assert!(col.windows(2).all(|w| w[0].y < w[1].y));
        }
        assert!(v.servers.iter().any(|n| n.kind.as_str() == "local"));
        assert!(v.servers.iter().any(|n| n.label.as_str() == "93.184.216.34"));
        assert!(v.servers.iter().any(|n| n.label.as_str() == "youtube.com"));
        // Невідомий процес — «Система».
        assert!(v.apps.iter().any(|n| n.label.as_str() == i18n::t("net.graph.system")));
        let l = &v.links[0];
        assert_eq!(l.y1, v.apps[l.app as usize].y);
        assert_eq!(l.y2, v.servers[l.server as usize].y);
    }

    #[test]
    fn pulse_is_zero_when_idle_and_grows_with_traffic() {
        assert_eq!(pulse(0.0), 0.0);
        assert_eq!(pulse(1_000.0), 0.0);
        assert!(pulse(100_000.0) > 0.0 && pulse(100_000.0) < pulse(5_000_000.0));
        assert_eq!(pulse(50_000_000.0), 1.0);
    }

    #[test]
    fn pulse_edges() {
        assert_eq!(pulse(12_500_000.0), 1.0);
        assert_eq!(pulse(f64::NAN), 0.0);
        assert_eq!(pulse(-5.0), 0.0);
        assert_eq!(pulse(f64::NEG_INFINITY), 0.0);
        let low = pulse(2_001.0);
        assert!(low > 0.0 && low < 0.01, "{low}");
    }

    #[test]
    fn motion_maps_to_graph_motion() {
        assert_eq!(motion_level(Some(Motion::Off), Tier::Max), 0);
        assert_eq!(motion_level(Some(Motion::Transitions), Tier::Lite), 1);
        assert_eq!(motion_level(Some(Motion::Live), Tier::Lite), 2);
        assert_eq!(motion_level(None, Tier::Lite), 0);
        assert_eq!(motion_level(None, Tier::Standard), 1);
    }

    #[test]
    fn peers_mark_linked_nodes() {
        assert_eq!(peers([0usize, 3].into_iter()), 0b1001);
        let json = sample();
        let conns = sample_conns(&json);
        let names: HashMap<IpAddr, String> = sample_hosts(&json).into_iter().collect();
        let g = graph::build(&conns, &|ip| names.get(&ip).cloned(), &Graph::default());
        let v = view(&g, &conns);
        for l in &v.links {
            assert!(v.apps[l.app as usize].peers >> l.server & 1 == 1);
            assert!(v.servers[l.server as usize].peers >> l.app & 1 == 1);
        }
    }

    fn conn(ip: &str) -> Conn {
        Conn { app_key: "a.exe".into(), app_name: "A".into(), remote: ip.parse().expect("ip") }
    }

    fn others_of(conns: &[Conn]) -> GraphNode {
        let g = graph::build(conns, &|_| None, &Graph::default());
        let v = view(&g, conns);
        v.servers.into_iter().find(|n| n.kind.as_str() == "others").expect("вузол інших")
    }

    #[test]
    fn others_counts_hidden_servers() {
        // 11 адрес по 2 з'єднання й локальна з 1: ліміт 10 — під «інших» йдуть 2 адреси й Локальна.
        let mut conns = Vec::new();
        for i in 1..=11 {
            for _ in 0..2 {
                conns.push(conn(&format!("1.1.1.{i}")));
            }
        }
        conns.push(conn("192.168.1.5"));
        let n = others_of(&conns);
        assert_eq!(n.count, 3);
        assert!(n.label.as_str().contains('3'), "{}", n.label);

        // Локальна на видноті (5 з'єднань), 11 адрес по одному: сховано 3 адреси.
        let mut conns: Vec<Conn> = (1..=11).map(|i| conn(&format!("1.1.1.{i}"))).collect();
        conns.extend((0..5).map(|_| conn("192.168.1.5")));
        let n = others_of(&conns);
        assert_eq!(n.count, 3);
        assert!(n.label.as_str().contains('3'), "{}", n.label);
    }

    #[test]
    fn single_node_is_centered() {
        assert_eq!(centers(1), [0.5]);
        assert!(centers(0).is_empty());
    }

    #[test]
    fn name_cache_is_bounded() {
        let mut cache = NameCache::default();
        for i in 0..600u32 {
            cache.insert(IpAddr::from(i.to_be_bytes()), Some(format!("h{i}")));
        }
        assert!(cache.map.len() <= NAME_CACHE);
        // Найстаріші витіснені, найновіші на місці.
        assert!(cache.get(&IpAddr::from(0u32.to_be_bytes())).is_none());
        assert!(cache.get(&IpAddr::from(599u32.to_be_bytes())).is_some());
    }
}
