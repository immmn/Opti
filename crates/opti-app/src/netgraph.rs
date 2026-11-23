//! Картка «Зв'язки» на вкладці «Мережа»: які програми з'єднані з якими серверами.
//!
//! Дані збирає потік `opti-net-graph` (таблиця TCP + назви процесів) раз на крок таймера вкладки
//! — не частіше одного потоку одночасно. Імена серверів (зворотний DNS) розв'язує потік
//! `opti-net-names`: він живе, лише поки в черзі є адреси. Усе інше (граф, кеш, моделі) — у потоці
//! інтерфейсу, тож замків майже немає.

use crate::{GraphGeo, GraphLink, GraphNode, Net};
use opti_core::i18n;
use opti_core::net::graph::{self, short_domain, Conn, Graph, ServerKey};
use opti_core::settings::{effective_motion, GraphLines, Motion};
use opti_core::system::format::plural_form;
use opti_core::system::tier::Tier;
use opti_win::{procs, tcptable};
use slint::{Model, ModelRc, VecModel};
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
/// Скільки потоків імен працює одночасно: зворотний DNS довгий, а адрес у черзі багато.
const NAME_WORKERS: usize = 4;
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
    /// Ключі рядків моделей Slint (за номером рядка): за ними вузли й лінії впізнаються між оновленнями.
    rows: Rows,
    /// Перше опитування вже було.
    ready: bool,
    /// Останній ненульовий пульс і його мить (див. `held_pulse`).
    traffic: Option<(f32, Instant)>,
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
/// Черга адрес для імен і кількість живих потоків імен — під одним замком, щоб потік не вийшов,
/// поки хтось щойно поставив адресу.
static QUEUE: Mutex<(VecDeque<IpAddr>, usize)> = Mutex::new((VecDeque::new(), 0));
/// Розв'язані адреси: `None` — імені немає.
type Names = Vec<(IpAddr, Option<String>)>;
/// Знайдені імена, ще не віддані вікну, й момент останньої віддачі: спільні для всіх потоків імен,
/// щоб вікно оновлювалось не частіше раз на секунду.
static DONE: Mutex<Option<(Names, Instant)>> = Mutex::new(None);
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
            crate::netpage::refresh_soon();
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

/// Скільки нових потоків імен треба, щоб обслужити `queued` адрес, коли вже працює `workers`.
fn workers_to_spawn(queued: usize, workers: usize) -> usize {
    queued.min(NAME_WORKERS).saturating_sub(workers)
}

/// Ставить адреси в чергу й будить потоки імен: стільки, скільки треба (до `NAME_WORKERS`).
fn enqueue(ips: Vec<IpAddr>) {
    if ips.is_empty() {
        return;
    }
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    q.0.extend(ips);
    for _ in 0..workers_to_spawn(q.0.len(), q.1) {
        q.1 += 1;
        if std::thread::Builder::new().name("opti-net-names".into()).spawn(resolve_queue).is_err() {
            q.1 -= 1;
            if q.1 == 0 {
                q.0.clear();
                drop(q);
                with_state(|s| s.asked.clear());
            }
            return;
        }
    }
}

/// Потік імен: розв'язує адреси з черги й виходить, коли вона порожня; останній, що вийшов,
/// віддає вікну все знайдене.
fn resolve_queue() {
    loop {
        let ip = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            match q.0.pop_front() {
                Some(ip) => ip,
                None => {
                    q.1 -= 1;
                    let last = q.1 == 0;
                    drop(q);
                    if last {
                        flush(take_done(true));
                    }
                    return;
                }
            }
        };
        let name = tcptable::reverse_name(ip).map(|n| short_domain(&n));
        // Одне оновлення на пачку: не частіше раз на секунду.
        let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
        done.get_or_insert_with(|| (Vec::new(), Instant::now())).0.push((ip, name));
        drop(done);
        flush(take_done(false));
    }
}

/// Забирає знайдені імена: `all` — усі (потік виходить), інакше лише якщо від останньої віддачі
/// минула секунда.
fn take_done(all: bool) -> Names {
    let mut guard = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((items, last)) = guard.as_mut() else { return Vec::new() };
    if !all && last.elapsed() < FLUSH_EVERY {
        return Vec::new();
    }
    *last = Instant::now();
    std::mem::take(items)
}

/// Кладе знайдені імена в кеш і перебудовує граф один раз.
fn flush(done: Names) {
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
        crate::netpage::refresh_soon();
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

/// Ключі рядків трьох моделей, у порядку рядків: програми, сервери, лінії (пара «програма → сервер»).
#[derive(Default, Debug, PartialEq)]
struct Rows {
    apps: Vec<String>,
    servers: Vec<ServerKey>,
    links: Vec<(String, ServerKey)>,
}

/// Рядок моделі для кожного вузла й лінії графа (за номером у графі).
#[derive(Debug, PartialEq)]
struct Placement {
    apps: Vec<usize>,
    servers: Vec<usize>,
    links: Vec<usize>,
}

impl Placement {
    /// Кожен у рядку з власним номером (без пам'яті попереднього показу).
    #[cfg(test)]
    fn identity(g: &Graph) -> Placement {
        Placement {
            apps: (0..g.apps.len()).collect(),
            servers: (0..g.servers.len()).collect(),
            links: (0..g.links.len()).collect(),
        }
    }
}

/// Позиції рядків моделей, що зникли (за спаданням, щоб знімати з кінця).
#[derive(Default, Debug, PartialEq)]
struct Gone {
    apps: Vec<usize>,
    servers: Vec<usize>,
    links: Vec<usize>,
}

/// Зіставляє ключі нового показу з рядками попереднього. `gone` — позиції в `prev`, яких у `now` немає
/// (за спаданням); `row_of[i]` — рядок для `now[i]`: ті, що були, лишаються у своєму відносному порядку
/// (рядки `0..вижилі`), нові йдуть за ними в порядку `now`. Так рядок моделі не стрибає між парами,
/// коли змінюється порядок вузлів, і Slint не знищує вузли, що нікуди не зникли.
fn arrange<K: PartialEq>(prev: &[K], now: &[K]) -> (Vec<usize>, Vec<usize>) {
    let mut at_prev: Vec<Option<usize>> = vec![None; now.len()];
    let mut taken = vec![false; prev.len()];
    for (i, key) in now.iter().enumerate() {
        if let Some(p) = (0..prev.len()).find(|&p| !taken[p] && prev[p] == *key) {
            taken[p] = true;
            at_prev[i] = Some(p);
        }
    }
    let gone: Vec<usize> = (0..prev.len()).rev().filter(|&p| !taken[p]).collect();
    // Рядок вижилого = кількість вижилих перед ним у `prev`.
    let mut row_in_prev = vec![0; prev.len()];
    let mut next = 0;
    for (p, &alive) in taken.iter().enumerate() {
        if alive {
            row_in_prev[p] = next;
            next += 1;
        }
    }
    let mut fresh = next;
    let row_of = at_prev
        .iter()
        .map(|p| match p {
            Some(p) => row_in_prev[*p],
            None => {
                fresh += 1;
                fresh - 1
            }
        })
        .collect();
    (gone, row_of)
}

/// Ставить елементи на свої рядки: `row_of[i]` — рядок для `items[i]`.
fn by_row<T>(items: Vec<T>, row_of: &[usize]) -> Vec<T> {
    let mut out: Vec<Option<T>> = items.iter().map(|_| None).collect();
    for (item, &row) in items.into_iter().zip(row_of) {
        out[row] = Some(item);
    }
    out.into_iter().flatten().collect()
}

/// Розкладає граф по рядках моделей відносно `rows` (попередній показ) і запам'ятовує нові ключі.
fn place(rows: &mut Rows, g: &Graph) -> (Placement, Gone) {
    let apps: Vec<String> = g.apps.iter().map(|a| a.key.clone()).collect();
    let servers: Vec<ServerKey> = g.servers.iter().map(|s| s.key.clone()).collect();
    let links: Vec<(String, ServerKey)> =
        g.links.iter().map(|l| (g.apps[l.app].key.clone(), g.servers[l.server].key.clone())).collect();
    let (gone_apps, apps_at) = arrange(&rows.apps, &apps);
    let (gone_servers, servers_at) = arrange(&rows.servers, &servers);
    let (gone_links, links_at) = arrange(&rows.links, &links);
    *rows = Rows {
        apps: by_row(apps, &apps_at),
        servers: by_row(servers, &servers_at),
        links: by_row(links, &links_at),
    };
    (
        Placement { apps: apps_at, servers: servers_at, links: links_at },
        Gone { apps: gone_apps, servers: gone_servers, links: gone_links },
    )
}

/// Центри вузлів колонки як частка висоти схеми: рівні проміжки, один вузол — посередині.
fn centers(n: usize) -> Vec<f32> {
    (0..n).map(|i| (i as f32 + 0.5) / n as f32).collect()
}

/// Адреси сервера для підказки: перші три й «+N» для решти.
fn ips_text(ips: &[IpAddr]) -> String {
    let shown: Vec<String> = ips.iter().take(3).map(IpAddr::to_string).collect();
    match ips.len().saturating_sub(3) {
        0 => shown.join(", "),
        more => format!("{} +{more}", shown.join(", ")),
    }
}

/// Біти зв'язків вузла: біт j — є лінія до вузла j іншої колонки (вузлів не більше 10).
fn peers(others: impl Iterator<Item = usize>) -> i32 {
    others.fold(0, |bits, j| bits | 1 << j)
}

/// Ключ слова «з'єднання» за українськими правилами множини.
fn conns_key(n: usize) -> &'static str {
    ["net.graph.tip.conns_one", "net.graph.tip.conns_few", "net.graph.tip.conns_many"][plural_form(n)]
}

/// Ключ слова «сервер» за українськими правилами множини.
fn servers_key(n: usize) -> &'static str {
    ["net.graph.tip.servers_one", "net.graph.tip.servers_few", "net.graph.tip.servers_many"][plural_form(n)]
}

fn conns_text(n: usize) -> String {
    i18n::tv(conns_key(n), &[("n", &n.to_string())])
}

fn servers_text(n: usize) -> String {
    i18n::tv(servers_key(n), &[("n", &n.to_string())])
}

fn view(g: &Graph, at: &Placement) -> View {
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
            rank: i as i32,
            kind: "app".into(),
            peers: peers(g.links.iter().filter(|l| l.app == i).map(|l| l.server)),
            tip: if a.key.is_empty() { i18n::t("net.graph.system") } else { a.name.clone() }.into(),
            tip_detail: format!(
                "{}\n{}",
                conns_text(a.conns),
                servers_text(g.links.iter().filter(|l| l.app == i).count())
            )
            .into(),
        })
        .collect();
    let servers = g
        .servers
        .iter()
        .zip(&sy)
        .enumerate()
        .map(|(i, (s, &y))| {
            let (label, kind, count) = match s.key {
                ServerKey::Ip(_) | ServerKey::Name(_) => (s.label.clone(), "server", s.conns),
                ServerKey::Local => (i18n::t("net.graph.local"), "local", s.conns),
                ServerKey::Others => {
                    let n = g.hidden.max(1);
                    (i18n::tv("net.graph.others", &[("n", &n.to_string())]), "others", n)
                }
            };
            let peers = peers(g.links.iter().filter(|l| l.server == i).map(|l| l.app));
            // Підказка: ім'я (або адреса), адреси, якщо є ім'я, і кількість з'єднань.
            let detail = match s.key {
                ServerKey::Name(_) => format!("{}\n{}", ips_text(&s.ips), conns_text(s.conns)),
                _ => conns_text(s.conns),
            };
            GraphNode {
                tip: label.clone().into(),
                tip_detail: detail.into(),
                label: label.into(),
                count: count as i32,
                y,
                rank: i as i32,
                kind: kind.into(),
                peers,
            }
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
    View {
        apps: by_row(apps, &at.apps),
        servers: by_row(servers, &at.servers),
        links: by_row(links, &at.links),
    }
}

/// Переносить рядки в модель, не перестворюючи її: спільний початок оновлюється на місці (лише
/// відмінні рядки), зайвий хвіст знімається, новий дописується. `models::sync` при зміні кількості
/// підставляє весь вектор, а Slint тоді знищує всі елементи: вузли не їздили б, поява й фаза крапок
/// починалися б заново.
fn sync_rows<T: Clone + PartialEq + 'static>(model: &Rc<VecModel<T>>, rows: Vec<T>) {
    let have = model.row_count();
    for (i, row) in rows.iter().enumerate().take(have) {
        if model.row_data(i).as_ref() != Some(row) {
            model.set_row_data(i, row.clone());
        }
    }
    for i in (rows.len()..have).rev() {
        model.remove(i);
    }
    for row in rows.into_iter().skip(have) {
        model.push(row);
    }
}

/// `sync_rows` після зняття рядків, що зникли (`gone` — за спаданням): решта рядків лишається на місці.
fn sync_keyed<T: Clone + PartialEq + 'static>(model: &Rc<VecModel<T>>, gone: &[usize], rows: Vec<T>) {
    for &row in gone {
        if row < model.row_count() {
            model.remove(row);
        }
    }
    sync_rows(model, rows);
}

/// Як `models::bind`, але з `sync_keyed`.
fn bind<T: Clone + PartialEq + 'static>(
    model: &Rc<VecModel<T>>,
    gone: &[usize],
    rows: Vec<T>,
    get: impl Fn() -> ModelRc<T>,
    set: impl Fn(ModelRc<T>),
) {
    sync_keyed(model, gone, rows);
    let wanted = ModelRc::from(model.clone());
    if get() != wanted {
        set(wanted);
    }
}

/// Показує граф у вікні (кличе `netpage::fill`).
pub fn fill(g: &Net, down: f64) {
    let (view, gone, ready, held) = with_state(|s| {
        let (at, gone) = place(&mut s.rows, &s.graph);
        let held = held_pulse(&mut s.traffic, pulse(down), Instant::now());
        (view(&s.graph, &at), gone, s.ready, held)
    });
    let motion = state_motion();
    g.set_graph_ready(ready);
    g.set_graph_motion(motion);
    g.set_graph_pulse(held);
    let lines = crate::state::app().settings().graph_lines;
    g.set_graph_dots(lines == GraphLines::Dots);
    APPS.with(|m| bind(m, &gone.apps, view.apps, || g.get_graph_apps(), |v| g.set_graph_apps(v)));
    SERVERS.with(|m| bind(m, &gone.servers, view.servers, || g.get_graph_servers(), |v| g.set_graph_servers(v)));
    LINKS.with(|m| bind(m, &gone.links, view.links, || g.get_graph_links(), |v| g.set_graph_links(v)));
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

/// Скільки крапки ще біжать після останнього трафіку: трафік іде сплесками з паузами в кілька
/// секунд, і без утримання крапки щоразу зникали б і з'являлись знову.
const HOLD: Duration = Duration::from_secs(8);

/// Пульс для вікна: поки від останнього трафіку (`last` — його пульс і мить) минуло не більше
/// `HOLD`, тримає той пульс.
fn held_pulse(last: &mut Option<(f32, Instant)>, pulse: f32, now: Instant) -> f32 {
    if pulse > 0.0 {
        *last = Some((pulse, now));
        return pulse;
    }
    match *last {
        Some((held, at)) if now.duration_since(at) <= HOLD => held,
        _ => {
            *last = None;
            0.0
        }
    }
}

// ---------------------------------------------------------------- точки

/// Крок між центрами точок уздовж лінії, px.
const DOT_STEP: f32 = 7.0;

/// Діаметр точки за кількістю з'єднань пари: 1 — 2 px, 2–3 — 3 px, від 4 — 4 px.
fn dot_diameter(conns: i32) -> f32 {
    match conns {
        ..=1 => 2.0,
        2..=3 => 3.0,
        _ => 4.0,
    }
}

/// Центри точок уздовж кубічної кривої лінії (ручки посередині за x, на висотах кінців) із рівним
/// кроком по ДОВЖИНІ кривої, а не за параметром t. Перша й остання точки відступають від країв
/// на радіус, щоб не впиратися в пігулки.
fn dot_points(x0: f32, xm: f32, x3: f32, y1: f32, y2: f32, d: f32) -> Vec<(f32, f32)> {
    const SAMPLES: usize = 96;
    let at = |t: f32| {
        let u = 1.0 - t;
        let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (a * x0 + (b + c) * xm + e * x3, (a + b) * y1 + (c + e) * y2)
    };
    // Накопичена довжина у вибраних точках кривої.
    let mut table = Vec::with_capacity(SAMPLES + 1);
    let mut prev = at(0.0);
    let mut len = 0.0;
    table.push((0.0, 0.0));
    for i in 1..=SAMPLES {
        let t = i as f32 / SAMPLES as f32;
        let p = at(t);
        len += (p.0 - prev.0).hypot(p.1 - prev.1);
        table.push((len, t));
        prev = p;
    }
    let span = len - d;
    if span <= 0.0 {
        return Vec::new();
    }
    // Ціла кількість проміжків: крок трохи відхиляється від DOT_STEP, зате кінці рівно на місці.
    let n = (span / DOT_STEP).round().max(1.0) as usize;
    let mut j = 0;
    (0..=n)
        .map(|i| {
            let s = d / 2.0 + span * i as f32 / n as f32;
            while j + 2 < table.len() && table[j + 1].0 < s {
                j += 1;
            }
            let (s0, t0) = table[j];
            let (s1, t1) = table[j + 1];
            let t = if s1 > s0 { t0 + (t1 - t0) * (s - s0) / (s1 - s0) } else { t0 };
            at(t)
        })
        .collect()
}

/// Команди контуру: кожна точка — суцільне коло радіуса `r` (дві дуги), що Slint заливає.
fn dots_commands(points: &[(f32, f32)], r: f32) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(points.len() * 48);
    for (x, y) in points {
        let _ = write!(out, "M{:.2} {y:.2}a{r} {r} 0 1 0 {:.1} 0a{r} {r} 0 1 0 {:.1} 0z ", x - r, 2.0 * r, -2.0 * r);
    }
    out
}

/// Підключає геометрію точок до Slint: лінія з параметрів у px дає рядок команд контуру.
pub fn install_geometry(geo: &GraphGeo<'_>) {
    geo.on_dots(|x0, xm, x3, y1, y2, conns| {
        let d = dot_diameter(conns);
        dots_commands(&dot_points(x0, xm, x3, y1, y2, d), d / 2.0).into()
    });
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
        let v = view(&g);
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
        let v = view(&g);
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
    fn pulse_holds_through_short_pauses() {
        let t0 = Instant::now();
        let mut last = None;
        assert_eq!(held_pulse(&mut last, 0.0, t0), 0.0);
        assert_eq!(held_pulse(&mut last, 0.4, t0), 0.4);
        // Пауза коротша за HOLD — крапки біжать далі з останнім пульсом.
        assert_eq!(held_pulse(&mut last, 0.0, t0 + Duration::from_secs(2)), 0.4);
        assert_eq!(held_pulse(&mut last, 0.0, t0 + HOLD), 0.4);
        // Новий сплеск подовжує утримання від себе.
        assert_eq!(held_pulse(&mut last, 0.2, t0 + Duration::from_secs(6)), 0.2);
        assert_eq!(held_pulse(&mut last, 0.0, t0 + Duration::from_secs(6) + HOLD), 0.2);
        // Довша пауза — крапки гаснуть.
        assert_eq!(held_pulse(&mut last, 0.0, t0 + Duration::from_secs(7) + HOLD), 0.0);
        assert_eq!(last, None);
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
        let v = view(&g);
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
        let v = view(&g);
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
    fn conns_key_follows_ukrainian_plurals() {
        let keys: Vec<_> = [1, 2, 5, 11, 21].iter().map(|&n| conns_key(n)).collect();
        assert_eq!(
            keys,
            [
                "net.graph.tip.conns_one",
                "net.graph.tip.conns_few",
                "net.graph.tip.conns_many",
                "net.graph.tip.conns_many",
                "net.graph.tip.conns_one"
            ]
        );
        assert_eq!(servers_key(1), "net.graph.tip.servers_one");
        assert_eq!(servers_key(3), "net.graph.tip.servers_few");
        assert_eq!(servers_key(11), "net.graph.tip.servers_many");
    }

    #[test]
    fn app_tip_has_name_connections_and_servers() {
        let json = sample();
        let conns = sample_conns(&json);
        let names: HashMap<IpAddr, String> = sample_hosts(&json).into_iter().collect();
        let g = graph::build(&conns, &|ip| names.get(&ip).cloned(), &Graph::default());
        let v = view(&g);
        let chrome = v.apps.iter().find(|n| n.label.as_str() == "Google Chrome").expect("Chrome");
        assert_eq!(chrome.tip.as_str(), "Google Chrome");
        assert!(chrome.tip_detail.contains(&conns_text(5)), "{}", chrome.tip_detail);
        assert!(chrome.tip_detail.contains(&servers_text(2)), "{}", chrome.tip_detail);
        let system = v.apps.iter().find(|n| n.label.as_str() == i18n::t("net.graph.system")).expect("Система");
        assert_eq!(system.tip, system.label);
    }

    #[test]
    fn server_tip_shows_name_and_address_or_just_address() {
        let conns: Vec<Conn> = (0..3).map(|_| conn("1.2.3.4")).chain([conn("5.6.7.8")]).collect();
        let named_ip: IpAddr = "1.2.3.4".parse().expect("ip");
        let g = graph::build(&conns, &|ip| (ip == named_ip).then(|| "example.com".to_string()), &Graph::default());
        let v = view(&g);
        let named = v.servers.iter().find(|n| n.tip.as_str() == "example.com").expect("з іменем");
        assert!(
            named.tip_detail.contains("1.2.3.4") && named.tip_detail.contains(&conns_text(3)),
            "{}",
            named.tip_detail
        );
        let bare = v.servers.iter().find(|n| n.tip.as_str() == "5.6.7.8").expect("без імені");
        assert_eq!(bare.tip_detail.as_str(), conns_text(1));
    }

    #[test]
    fn server_tip_lists_first_three_addresses_and_rest_count() {
        let ips: Vec<IpAddr> = (1..=5).map(|i| format!("8.8.8.{i}").parse().expect("ip")).collect();
        assert_eq!(ips_text(&ips[..2]), "8.8.8.1, 8.8.8.2");
        assert_eq!(ips_text(&ips), "8.8.8.1, 8.8.8.2, 8.8.8.3 +2");
    }

    #[test]
    fn local_and_others_tips_have_connection_count() {
        let mut conns: Vec<Conn> = (1..=11).map(|i| conn(&format!("1.1.1.{i}"))).collect();
        conns.extend((0..5).map(|_| conn("192.168.1.5")));
        let g = graph::build(&conns, &|_| None, &Graph::default());
        let v = view(&g);
        let local = v.servers.iter().find(|n| n.kind.as_str() == "local").expect("локальна");
        assert_eq!(local.tip.as_str(), i18n::t("net.graph.local"));
        assert_eq!(local.tip_detail.as_str(), conns_text(5));
        let others = v.servers.iter().find(|n| n.kind.as_str() == "others").expect("інші");
        assert_eq!(others.tip, others.label);
        assert_eq!(others.tip_detail.as_str(), conns_text(3));
    }

    fn gaps(p: &[(f32, f32)]) -> Vec<f32> {
        p.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).collect()
    }

    #[test]
    fn dots_are_evenly_spaced_along_the_curve_and_reach_both_ends() {
        // Крута крива: рівність за довжиною, а не за t (за t точки на крутому місці збивалися б).
        let p = dot_points(100.0, 300.0, 500.0, 20.0, 240.0, 3.0);
        let (first, last) = (p[0], p[p.len() - 1]);
        assert!((first.0 - 101.5).abs() < 0.2 && (first.1 - 20.0).abs() < 1.5, "{first:?}");
        assert!((last.0 - 498.5).abs() < 0.2 && (last.1 - 240.0).abs() < 1.5, "{last:?}");
        // Хорди між сусідніми точками майже однакові (хорда трохи коротша за дугу на вигині).
        let g = gaps(&p);
        let (min, max) = g.iter().fold((f32::MAX, 0.0f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(max - min < 0.8, "кроки {min}..{max}");
        assert!(min > 5.5 && max < 7.5, "кроки {min}..{max}");
    }

    #[test]
    fn dots_work_for_level_lines_and_all_diameters() {
        // Рівні y (баг тісної рамки): пряма вздовж x, точки на тій самій висоті.
        for d in [2.0, 3.0, 4.0] {
            let p = dot_points(50.0, 200.0, 350.0, 80.0, 80.0, d);
            assert!(p.iter().all(|q| (q.1 - 80.0).abs() < 0.001));
            assert!((p[0].0 - (50.0 + d / 2.0)).abs() < 0.05);
            assert!((p[p.len() - 1].0 - (350.0 - d / 2.0)).abs() < 0.05);
            let g = gaps(&p);
            assert!(g.iter().all(|x| (x - g[0]).abs() < 0.05));
        }
        assert!(dot_points(10.0, 11.0, 12.0, 5.0, 5.0, 4.0).is_empty());
        assert_eq!([1, 2, 3, 4, 9].map(dot_diameter), [2.0, 3.0, 3.0, 4.0, 4.0]);
    }

    #[test]
    fn dots_commands_have_one_closed_circle_per_point() {
        let c = dots_commands(&[(3.0, 2.0), (8.0, 2.5)], 1.5);
        assert_eq!(c.matches('M').count(), 2);
        assert_eq!(c.matches('z').count(), 2);
        assert!(c.starts_with("M1.50 2.00a1.5 1.5 0 1 0 3.0 0a1.5 1.5 0 1 0 -3.0 0z"), "{c}");
    }

    /// Показ без перестановки рядків: кожен вузол у своєму місці за порядком у графі.
    fn view(g: &Graph) -> View {
        super::view(g, &Placement::identity(g))
    }

    #[test]
    fn arrange_keeps_survivors_and_appends_new() {
        let (gone, row_of) = arrange(&["a", "b", "c"], &["c", "d", "a"]);
        assert_eq!(gone, vec![1]);
        assert_eq!(row_of, vec![1, 2, 0]); // c → рядок 1, d → новий рядок 2, a → рядок 0
    }

    #[test]
    fn arrange_drops_gone_rows_in_place() {
        let (gone, row_of) = arrange(&["a", "b", "c", "d"], &["a", "c", "d"]);
        assert_eq!(gone, vec![1]);
        assert_eq!(row_of, vec![0, 1, 2]);
    }

    fn app(key: &str) -> graph::AppNode {
        graph::AppNode { key: key.into(), name: key.into(), conns: 1 }
    }

    fn server(name: &str) -> graph::ServerNode {
        graph::ServerNode { key: ServerKey::Name(name.into()), label: name.into(), conns: 1, ips: vec![] }
    }

    fn link(app: usize, server: usize) -> graph::Link {
        graph::Link { app, server, conns: 1 }
    }

    #[test]
    fn links_follow_their_pair_after_resort() {
        // A: програми [x, y], сервери [s, t], лінії x→s, y→t. B: ті самі, але програми впали в порядок [y, x].
        let a = Graph {
            apps: vec![app("x"), app("y")],
            servers: vec![server("s"), server("t")],
            links: vec![link(0, 0), link(1, 1)],
            hidden: 0,
        };
        let b = Graph {
            apps: vec![app("y"), app("x")],
            servers: vec![server("s"), server("t")],
            links: vec![link(0, 1), link(1, 0)],
            hidden: 0,
        };
        let mut rows = Rows::default();
        let (at, gone) = place(&mut rows, &a);
        assert!(gone.apps.is_empty() && gone.servers.is_empty() && gone.links.is_empty());
        assert_eq!(view(&a).apps[0].label.as_str(), "x");
        let _ = at;

        let (at, gone) = place(&mut rows, &b);
        assert!(gone.apps.is_empty() && gone.links.is_empty());
        let v = super::view(&b, &at);
        let c = centers(2);
        assert_eq!(v.apps[0].label.as_str(), "x", "x лишається в рядку 0");
        // Номери в лініях, `peers` і `rank` — за порядком у графі (за ними рахується наведення), рядок — лише для впізнавання.
        assert_eq!(v.apps[0].rank, 1, "x тепер другий за порядком");
        assert_eq!(v.links[0].app, 1, "рядок лінії 0 досі з'єднує x (його номер 1)…");
        assert_eq!(v.links[0].server, 0, "…із s");
        assert_eq!(v.links[0].y1, c[1], "лінія йде туди, куди переїхав x");
        assert_eq!(v.links[0].y2, c[0]);
        assert_eq!(v.apps[0].peers, 0b01, "x пов'язаний із s (номер 0)");
        assert_eq!(v.apps[0].y, c[1], "вузол їде на нове місце");
        assert_eq!(v.apps[1].label.as_str(), "y");
        assert_eq!(v.apps[1].rank, 0);
    }

    #[test]
    fn single_node_is_centered() {
        assert_eq!(centers(1), [0.5]);
        assert!(centers(0).is_empty());
    }

    #[test]
    fn sync_rows_grows_and_shrinks_at_the_tail() {
        let model = Rc::new(VecModel::from(vec![1, 2, 3]));
        sync_rows(&model, vec![1, 5, 3, 4]);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5, 3, 4]);
        sync_rows(&model, vec![1, 5]);
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5]);
        sync_rows(&model, vec![]);
        assert_eq!(model.row_count(), 0);
    }

    #[test]
    fn sync_keyed_removes_gone_rows_before_updating() {
        // Рядки [a, b, c, d]: b зник, e з'явився. c і d лишаються у своїх рядках (їдуть на місце b і c).
        let model = Rc::new(VecModel::from(vec!["a", "b", "c", "d"]));
        let (gone, row_of) = arrange(&["a", "b", "c", "d"], &["a", "c", "d", "e"]);
        sync_keyed(&model, &gone, by_row(vec!["a", "c", "d", "e"], &row_of));
        assert_eq!(model.iter().collect::<Vec<_>>(), ["a", "c", "d", "e"]);
    }

    #[test]
    fn name_workers_are_capped_and_only_as_needed() {
        assert_eq!(workers_to_spawn(0, 0), 0);
        assert_eq!(workers_to_spawn(1, 0), 1);
        assert_eq!(workers_to_spawn(3, 1), 2);
        assert_eq!(workers_to_spawn(50, 0), NAME_WORKERS);
        assert_eq!(workers_to_spawn(50, NAME_WORKERS), 0);
        assert_eq!(workers_to_spawn(2, 3), 0);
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
