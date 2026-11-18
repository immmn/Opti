//! Сторож з'єднання: фоновий потік `opti-netwatch`, що живе весь час роботи Opti (у вікні й у треї).
//!
//! Раз на 2 с: маршрут за замовчуванням → адаптер → пінг шлюзу й інтернету → [`Watch::step`].
//! Події WLAN (підключено / відключено) приходять із системного потоку через канал і йдуть у
//! [`Watch::wifi`]. Завершені обриви пишуться в `<тека даних>/net-journal.json`.
//! Вимкнене стеження (`settings.net.watch`) — потоку немає, пінгів немає.

use crate::state;
use opti_core::net::journal::Journal;
use opti_core::net::watch::{Action, Kind, Outage, Probe, Tick, Watch, WifiEvent, STEP_MS};
use opti_core::settings::NetSettings;
use opti_win::netinfo::{self, Adapter, AdapterKind};
use opti_win::wlan::{self, Wifi};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Тайм-аут пінгу й з'єднання TCP.
const TIMEOUT_MS: u32 = 1000;
/// Цілі інтернету: обрив, лише коли не відповідає жодна.
const TARGETS: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)];
/// Порт для перевірки через TCP, коли ICMP до цілей заблоковано.
const TCP_PORT: u16 = 443;
/// Історія за 5 хв — 150 кроків по 2 с.
const HISTORY: usize = 150;
/// Список адаптерів читає реєстр — не частіше, ніж раз на стільки, поки маршрут той самий.
const ADAPTERS_EVERY: Duration = Duration::from_secs(30);
/// Скільки чекати зупинки потоку.
const STOP_WAIT: Duration = Duration::from_secs(3);
/// Стек потоку пінгу шлюзу (резерв, а не виділена пам'ять).
const PING_STACK: usize = 256 * 1024;
const JOURNAL_FILE: &str = "net-journal.json";

/// Крок історії: (unix-секунди, пінг шлюзу, пінг інтернету) у мілісекундах.
pub type Sample = (i64, Option<u32>, Option<u32>);

/// Що показує вкладка «Мережа».
#[derive(Debug, Clone, Default)]
#[allow(dead_code)] // вкладка «Мережа» (задача 6) ще не підключена
pub struct Live {
    /// SSID або назва адаптера; порожньо — підключення немає.
    pub connection: String,
    pub wifi: Option<Wifi>,
    pub gateway: Option<u32>,
    pub internet: Option<u32>,
    /// Обрив, що триває: тип і початок (unix-секунди).
    pub current: Option<(Kind, i64)>,
    /// Останні 5 хв, старші першими.
    pub history: Vec<Sample>,
    /// Шлюз не відповідає на пінг (так налаштовано роутер) і не перевіряється.
    pub gateway_skipped: bool,
}

/// Спільний стан: потік сторожа пише, вкладка читає.
#[derive(Default)]
struct Shared {
    /// Останній крок; `history` тут порожня — історія живе в `history`.
    live: Live,
    history: VecDeque<Sample>,
    /// Автомат сторожа й момент старту потоку (від нього рахується `Tick::at`); `None` — не працює.
    watch: Option<(Watch, Instant)>,
    /// Журнал у пам'яті; `None` — ще не прочитано з диска.
    journal: Option<Journal>,
}

/// Працюючий потік.
struct Runner {
    thread: JoinHandle<()>,
    tx: Sender<Msg>,
    stop: Arc<AtomicBool>,
    /// Закривається, коли потік завершився (його `Sender` зникає разом із потоком).
    done: Receiver<()>,
}

enum Msg {
    Wifi(wlan::Event),
    Stop,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static RUNNER: Mutex<Option<Runner>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Спільний стан (створюється при першому зверненні).
fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    f(lock(&SHARED).get_or_insert_with(Shared::default))
}

/// Запускає сторож, якщо стеження ввімкнене. Повторний виклик нічого не робить.
pub fn start() {
    let net = state::app().settings().net.clone();
    start_with(&net);
}

fn start_with(net: &NetSettings) {
    if !net.watch {
        return;
    }
    let mut runner = lock(&RUNNER);
    if runner.is_some() {
        return;
    }
    let mut watch = Watch::new();
    watch.set_reconnect(net.reconnect);
    with(|s| s.watch = Some((watch, Instant::now())));
    let (tx, rx) = mpsc::channel();
    let (done_tx, done) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (events, flag) = (tx.clone(), Arc::clone(&stop));
    let spawned =
        std::thread::Builder::new().name("opti-netwatch".into()).spawn(move || run(done_tx, events, rx, &flag));
    match spawned {
        Ok(thread) => *runner = Some(Runner { thread, tx, stop, done }),
        Err(_) => {
            with(|s| s.watch = None);
            state::log("netwatch: thread could not be started");
        }
    }
}

/// Зупиняє сторож і чекає до 3 с, поки потік завершиться.
pub fn stop() {
    halt(STOP_WAIT);
}

/// Зупиняє потік, чекаючи щонайбільше `wait`, і забуває все, що він знав. Потік, якого не
/// дочекалися (триває пінг), завершиться сам і нічого вже не запише.
fn halt(wait: Duration) {
    let runner = lock(&RUNNER).take();
    if let Some(runner) = runner {
        runner.stop.store(true, Ordering::SeqCst);
        let _ = runner.tx.send(Msg::Stop);
        if !matches!(runner.done.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
            let _ = runner.thread.join();
        }
    }
    *lock(&SHARED) = None;
}

/// Вмикає чи вимикає стеження й запам'ятовує це в налаштуваннях.
#[allow(dead_code)] // перемикач вкладки «Мережа» (задача 6) ще не підключений
pub fn set_enabled(on: bool) {
    state::app().update_settings(|s| s.net.watch = on);
    if on {
        start();
    } else {
        // Не чекаємо (у потоці інтерфейсу): недопінгований крок нічого не запише.
        halt(Duration::ZERO);
    }
}

/// Opti зараз перезапустить адаптер: обрив, що почнеться протягом `for_`, — власний.
#[allow(dead_code)] // кнопки вкладки «Мережа» (задача 6) ще не підключені
pub fn expect_restart(for_: Duration) {
    with(|s| {
        if let Some((watch, started)) = s.watch.as_mut() {
            watch.expect_restart(ms(started.elapsed().saturating_add(for_)));
        }
    });
}

/// Стан для вкладки; без сторожа — порожній.
#[allow(dead_code)] // вкладка «Мережа» (задача 6) ще не підключена
pub fn live() -> Live {
    with(|s| Live { history: s.history.iter().copied().collect(), ..s.live.clone() })
}

/// Журнал обривів, новіші першими.
#[allow(dead_code)] // вкладка «Мережа» (задача 6) ще не підключена
pub fn journal() -> Vec<Outage> {
    with(|s| loaded(&mut s.journal).entries().to_vec())
}

#[allow(dead_code)] // кнопка вкладки «Мережа» (задача 6) ще не підключена
pub fn clear_journal() {
    with(|s| save(s.journal.insert(Journal::default())));
}

/// Записує завершений обрив у журнал.
fn record(outage: Outage) {
    with(|s| {
        let journal = loaded(&mut s.journal);
        journal.push(outage, now_wall());
        save(journal);
    });
}

fn journal_path() -> PathBuf {
    state::data_dir().join(JOURNAL_FILE)
}

fn loaded(journal: &mut Option<Journal>) -> &mut Journal {
    journal.get_or_insert_with(|| Journal::load(&journal_path()))
}

fn save(journal: &Journal) {
    if journal.save(&journal_path()).is_err() {
        state::log("netwatch: net-journal.json could not be saved");
    }
}

/// Додає крок в історію, тримаючи лише останні 150.
fn push_history(history: &mut VecDeque<Sample>, sample: Sample) {
    if history.len() >= HISTORY {
        history.pop_front();
    }
    history.push_back(sample);
}

fn now_wall() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
fn running() -> bool {
    lock(&RUNNER).is_some()
}

// ---------------------------------------------------------------- потік

/// Те, що потік пам'ятає між кроками.
#[derive(Default)]
struct Net {
    /// Адаптер маршруту за замовчуванням: (за яким підключенням, адаптер, коли прочитано список).
    route: Option<(Seen, Option<Adapter>, Instant)>,
    /// Останнє підключення Wi-Fi: (профіль, SSID) — щоб шукати мережу профілю серед видимих.
    known: Option<(String, String)>,
}

/// Підключення, яким його видно без читання списку адаптерів.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    /// Інтерфейс маршруту за замовчуванням.
    route: u32,
    wifi_connected: Option<bool>,
    /// SSID підключеного Wi-Fi; порожньо — не підключений.
    ssid: String,
}

/// Чи перечитати адаптер: змінилося підключення (той самий інтерфейс може вже мати інший шлюз —
/// інша мережа Wi-Fi, перепідключений кабель) або минуло 30 с.
fn should_refresh(cached: Option<&Seen>, age: Duration, now: &Seen) -> bool {
    cached != Some(now) || age >= ADAPTERS_EVERY
}

impl Net {
    /// Адаптер маршруту за замовчуванням (`seen` — `None`, коли маршруту немає). Список адаптерів
    /// читає реєстр, тому перечитується лише за [`should_refresh`].
    fn adapter(&mut self, seen: Option<Seen>) -> Option<Adapter> {
        let Some(seen) = seen else {
            self.route = None;
            return None;
        };
        if self.stale(&seen) {
            let adapter = netinfo::adapters().into_iter().find(|a| a.index == seen.route);
            self.route = Some((seen, adapter, Instant::now()));
        }
        self.route.as_ref().and_then(|(_, adapter, _)| adapter.clone())
    }

    fn stale(&self, now: &Seen) -> bool {
        match &self.route {
            Some((seen, _, at)) => should_refresh(Some(seen), at.elapsed(), now),
            None => true,
        }
    }

    /// Подія WLAN: шлюз міг змінитися, хоч крок цього й не побачив.
    fn forget_route(&mut self) {
        self.route = None;
    }

    /// SSID мережі профілю: відомий з останнього підключення або (зазвичай так і є) сама назва.
    fn ssid_of<'a>(&'a self, profile: &'a str) -> &'a str {
        match &self.known {
            Some((p, ssid)) if p == profile => ssid,
            _ => profile,
        }
    }
}

fn run(_done: Sender<()>, events: Sender<Msg>, rx: Receiver<Msg>, stop: &AtomicBool) {
    // Зворотний виклик іде в системному потоці: лише неблокуюче надсилання, без жодної паніки.
    // Підписка закривається тут, коли потік завершується, а не у зворотному виклику.
    let _subscription = wlan::subscribe(move |event| {
        let _ = events.send(Msg::Wifi(event));
    });
    let step_every = Duration::from_millis(STEP_MS);
    let mut net = Net::default();
    let mut next = Instant::now();
    loop {
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Msg::Wifi(event)) => {
                if !wifi_event(&mut net, event, stop) {
                    return;
                }
            }
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                // Події, що встигли прийти, — раніше за стан Wi-Fi цього кроку.
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        Msg::Wifi(event) => {
                            if !wifi_event(&mut net, event, stop) {
                                return;
                            }
                        }
                        Msg::Stop => return,
                    }
                }
                if !step(&mut net, stop) {
                    return;
                }
                let _ = slint::invoke_from_event_loop(crate::ui::refresh_net);
                // Розклад рівний; крок, що затягнувся, не наздоганяємо.
                next = (next + step_every).max(Instant::now());
            }
        }
    }
}

/// Подія WLAN; `false` — сторож зупинено.
fn wifi_event(net: &mut Net, event: wlan::Event, stop: &AtomicBool) -> bool {
    net.forget_route();
    let event = match event {
        wlan::Event::Connected { profile } => WifiEvent::Connected { profile },
        wlan::Event::Disconnected { profile, code, reason } => WifiEvent::Disconnected { profile, code, reason },
    };
    let actions = {
        let mut guard = lock(&SHARED);
        let Some(s) = guard.as_mut().filter(|_| !stop.load(Ordering::SeqCst)) else { return false };
        let Some((watch, started)) = s.watch.as_mut() else { return false };
        let actions = watch.wifi(ms(started.elapsed()), event);
        s.live.current = watch.current();
        actions
    };
    perform(net, actions);
    true
}

/// Один крок сторожа; `false` — сторож зупинено.
fn step(net: &mut Net, stop: &AtomicBool) -> bool {
    let wifi = wlan::current();
    let seen = netinfo::default_route().map(|route| Seen {
        route,
        wifi_connected: wifi.as_ref().map(|w| w.connected),
        ssid: wifi.as_ref().filter(|w| w.connected).map(|w| w.ssid.clone()).unwrap_or_default(),
    });
    let adapter = net.adapter(seen);
    if let Some(w) = wifi.as_ref().filter(|w| w.connected && !w.ssid.is_empty()) {
        net.known = Some((w.profile.clone(), w.ssid.clone()));
    }
    let via_wifi = adapter.as_ref().is_some_and(|a| match &wifi {
        Some(w) => w.guid.eq_ignore_ascii_case(&a.guid),
        None => a.kind == AdapterKind::Wifi,
    });
    let connection = match &adapter {
        None => String::new(),
        Some(a) if via_wifi => match (&wifi, &net.known) {
            (Some(w), _) if w.connected && !w.ssid.is_empty() => w.ssid.clone(),
            // Маршрут ще є, а Wi-Fi уже ні: та сама мережа, а не «нове підключення».
            (_, Some((_, ssid))) => ssid.clone(),
            _ => a.name.clone(),
        },
        Some(a) => a.name.clone(),
    };
    let Some((skip_gateway, via_tcp)) =
        with(|s| s.watch.as_ref().map(|(w, _)| (w.gateway_skipped(), w.internet_via_tcp())))
    else {
        return false;
    };
    let gateway_addr = adapter.as_ref().and_then(|a| a.gateway).filter(|_| !skip_gateway);
    let (gateway, internet) = probe(gateway_addr, via_tcp);
    let reconnect = state::app().settings().net.reconnect;
    let actions = {
        let mut guard = lock(&SHARED);
        let Some(s) = guard.as_mut().filter(|_| !stop.load(Ordering::SeqCst)) else { return false };
        let Some((watch, started)) = s.watch.as_mut() else { return false };
        watch.set_reconnect(reconnect);
        let wall = now_wall();
        let tick = Tick {
            at: ms(started.elapsed()),
            wall,
            wifi_connected: wifi.as_ref().map(|w| w.connected),
            gateway: match gateway_addr {
                None => Probe::Skipped,
                Some(_) => gateway.map_or(Probe::Lost, Probe::Reply),
            },
            internet: internet.map_or(Probe::Lost, Probe::Reply),
            connection: connection.clone(),
            via_wifi,
        };
        let actions = watch.step(tick);
        s.live = Live {
            connection,
            wifi,
            gateway,
            internet,
            current: watch.current(),
            history: Vec::new(),
            gateway_skipped: watch.gateway_skipped(),
        };
        push_history(&mut s.history, (wall, gateway, internet));
        actions
    };
    perform(net, actions);
    true
}

/// Пінг шлюзу й інтернету. Шлюз пінгується в окремому потоці одночасно з інтернетом, а друга
/// ціль інтернету — лише якщо не відповіла перша: навіть коли не відповідає ніхто, крок триває
/// не довше за 2 с.
fn probe(gateway: Option<Ipv4Addr>, via_tcp: bool) -> (Option<u32>, Option<u32>) {
    std::thread::scope(|scope| {
        let pinging = gateway.map(|addr| {
            std::thread::Builder::new()
                .stack_size(PING_STACK)
                .spawn_scoped(scope, move || netinfo::ping(addr, TIMEOUT_MS))
                .map_err(|_| addr)
        });
        let internet = TARGETS.iter().find_map(|&target| {
            if via_tcp {
                netinfo::tcp_reachable(SocketAddrV4::new(target, TCP_PORT), TIMEOUT_MS)
            } else {
                netinfo::ping(target, TIMEOUT_MS)
            }
        });
        let gateway = match pinging {
            None => None,
            Some(Ok(thread)) => thread.join().ok().flatten(),
            // Потік не створився — пінгуємо тут.
            Some(Err(addr)) => netinfo::ping(addr, TIMEOUT_MS),
        };
        (gateway, internet)
    })
}

fn perform(net: &Net, actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::Record(outage) => record(outage),
            Action::Reconnect { profile } => reconnect(net, &profile),
        }
    }
}

/// Перепідключає Wi-Fi до профілю, лише якщо це ввімкнено, радіо ввімкнене й мережа видна.
fn reconnect(net: &Net, profile: &str) {
    if !state::app().settings().net.reconnect {
        return;
    }
    let Some(wifi) = wlan::current().filter(|w| w.radio_on && !w.connected) else { return };
    let ssid = net.ssid_of(profile);
    if wlan::visible(&wifi.guid).iter().any(|bss| bss.ssid == ssid) {
        wlan::connect(&wifi.guid, profile);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тести змінюють спільний стан сторожа — по одному.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn setup() -> MutexGuard<'static, ()> {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        crate::state::use_test_data_dir();
        serial
    }

    const OFF: NetSettings = NetSettings { watch: false, reconnect: true };

    #[test]
    fn disabled_watch_does_not_start() {
        let _serial = setup();
        start_with(&OFF);
        assert!(!running());
        assert!(live().history.is_empty());
    }

    fn seen(route: u32, connected: bool, ssid: &str) -> Seen {
        Seen { route, wifi_connected: Some(connected), ssid: ssid.into() }
    }

    #[test]
    fn cache_refreshes_on_connection_change() {
        let a = seen(7, true, "A");
        assert!(should_refresh(None, Duration::ZERO, &a));
        assert!(!should_refresh(Some(&a), ADAPTERS_EVERY - Duration::from_secs(1), &a));
        assert!(should_refresh(Some(&a), ADAPTERS_EVERY, &a));
        // Той самий інтерфейс, інша мережа Wi-Fi: шлюз уже інший.
        assert!(should_refresh(Some(&a), Duration::ZERO, &seen(7, true, "B")));
        assert!(should_refresh(Some(&a), Duration::ZERO, &seen(7, false, "")));
        assert!(should_refresh(Some(&a), Duration::ZERO, &seen(9, true, "A")));
    }

    #[test]
    fn cache_refreshes_after_wlan_event() {
        let _serial = setup();
        stop();
        let a = seen(7, true, "A");
        let mut net = Net { route: Some((a.clone(), None, Instant::now())), known: None };
        assert!(!net.stale(&a));
        let event = wlan::Event::Connected { profile: "B".into() };
        wifi_event(&mut net, event, &AtomicBool::new(false));
        assert!(net.stale(&a));
    }

    #[test]
    fn history_is_capped_at_150() {
        let mut history = VecDeque::new();
        for i in 0..200 {
            push_history(&mut history, (i, Some(1), None));
        }
        assert_eq!(history.len(), 150);
        assert_eq!(history.front().map(|s| s.0), Some(50));
        assert_eq!(history.back().map(|s| s.0), Some(199));
    }

    #[test]
    fn journal_survives_restart() {
        let _serial = setup();
        clear_journal();
        let outage = Outage {
            start: now_wall() - 60,
            secs: 12,
            kind: Kind::GatewaySilent,
            network: "Тест".into(),
            next: None,
            reason: None,
            code: None,
            reconnected: None,
        };
        record(outage.clone());
        stop();
        start_with(&OFF);
        assert!(journal().contains(&outage), "{:?}", journal());
        clear_journal();
        assert!(journal().is_empty());
    }
}
