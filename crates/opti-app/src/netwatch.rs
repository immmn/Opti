//! Сторож з'єднання: фоновий потік `opti-netwatch`, що живе весь час роботи Opti (у вікні й у треї).
//!
//! Раз на 2 с: маршрут за замовчуванням → адаптер → пінг шлюзу й інтернету → [`Watch::step`].
//! Події WLAN (підключено / відключено) приходять із системного потоку через канал і йдуть у
//! [`Watch::wifi`]. Завершені обриви пишуться в `<тека даних>/net-journal.json`.
//! Викликів wlanapi, що потребують дозволу на розташування, тут немає (див. `wlan`): стан Wi-Fi —
//! з [`wlan::interface`], назва мережі — з подій WLAN.
//! Вимкнене стеження (`settings.net.watch`) — потоку немає, пінгів немає.

use crate::state;
use opti_core::net::journal::Journal;
use opti_core::net::watch::{Action, Kind, Outage, Probe, Retry, Tick, Watch, WifiEvent, STEP_MS};
use opti_core::settings::NetSettings;
use opti_win::netinfo::{self, Adapter, AdapterKind};
use opti_win::wlan;
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Тайм-аут пінгу й з'єднання TCP.
const TIMEOUT_MS: u32 = 1000;
/// Цілі інтернету: обрив, лише коли не відповідає жодна.
const TARGETS: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)];
/// Порт для перевірки через TCP, коли ICMP до цілей заблоковано.
const TCP_PORT: u16 = 443;
/// Історія за 5 хв — 150 кроків по 2 с.
pub const HISTORY: usize = 150;
/// Список адаптерів читає реєстр — не частіше, ніж раз на стільки, поки маршрут той самий.
const ADAPTERS_EVERY: Duration = Duration::from_secs(30);
/// Скільки чекати зупинки потоку.
const STOP_WAIT: Duration = Duration::from_secs(3);
/// Стек потоку пінгу шлюзу (резерв, а не виділена пам'ять).
const PING_STACK: usize = 256 * 1024;
const JOURNAL_FILE: &str = "net-journal.json";

/// Крок історії: (unix-секунди, пінг шлюзу, пінг інтернету в мілісекундах). Шлюз — разом із тим,
/// чи його перевіряли: пропущений шлюз — не втрата.
pub type Sample = (i64, Probe, Option<u32>);

/// Що показує вкладка «Мережа».
#[derive(Debug, Clone, Default)]
pub struct Live {
    /// SSID (з подій WLAN) або назва адаптера; порожньо — підключення немає.
    pub connection: String,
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
/// До якого моменту сторож не рахує втрат (іде тест швидкості, що забиває канал).
static QUIET_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Спроби перепідключення в поточному обриві.
static RETRY: Mutex<Option<Retry>> = Mutex::new(None);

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
pub fn expect_restart(for_: Duration) {
    with(|s| {
        if let Some((watch, started)) = s.watch.as_mut() {
            watch.expect_restart(ms(started.elapsed().saturating_add(for_)));
        }
    });
}

/// Тиша: протягом `for_` втрати (шлюзу й інтернету) не рахуються, а стають пропусками — під
/// навантаженням тесту швидкості пінг може не вкластися в тайм-аут. `Duration::ZERO` знімає тишу.
pub fn quiet(for_: Duration) {
    *lock(&QUIET_UNTIL) = Instant::now().checked_add(for_).filter(|_| !for_.is_zero());
}

/// Результат перевірки з урахуванням тиші: втрата стає пропуском.
pub(crate) fn quieted(probe: Probe) -> Probe {
    let quiet = lock(&QUIET_UNTIL).is_some_and(|until| Instant::now() < until);
    match probe {
        Probe::Lost if quiet => Probe::Skipped,
        other => other,
    }
}

/// Тести, що чіпають тишу, — по одному; після кожного тиша знімається.
#[cfg(test)]
pub(crate) struct QuietGuard(#[allow(dead_code)] MutexGuard<'static, ()>);

#[cfg(test)]
static QUIET_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn test_quiet_guard() -> QuietGuard {
    let guard = QuietGuard(lock(&QUIET_TEST));
    quiet(Duration::ZERO);
    guard
}

#[cfg(test)]
impl Drop for QuietGuard {
    fn drop(&mut self) {
        quiet(Duration::ZERO);
    }
}

/// Стан для вкладки; без сторожа — порожній.
pub fn live() -> Live {
    with(|s| Live { history: s.history.iter().copied().collect(), ..s.live.clone() })
}

/// Журнал обривів, новіші першими.
pub fn journal() -> Vec<Outage> {
    with(|s| loaded(&mut s.journal).entries().to_vec())
}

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
    /// Мережа Wi-Fi з останньої події WLAN (SSID, а без нього — профіль): без дозволу на
    /// розташування Windows інакше її не назве.
    known: Option<String>,
    /// `known` уже шукали в журналі WLAN за цей час підключення (див. [`Net::seed`]).
    seeded: bool,
}

/// Підключення, яким його видно без читання списку адаптерів.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    /// Інтерфейс маршруту за замовчуванням.
    route: u32,
    wifi_connected: Option<bool>,
    /// Мережа підключеного Wi-Fi (з подій WLAN); порожньо — не підключений чи невідома.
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

    /// Wi-Fi підключений, а мережа ще невідома (Opti запустилась уже підключеною): узяти її з
    /// останньої події 8001 журналу (`read`) — раз за час підключення.
    fn seed(&mut self, connected: bool, read: impl FnOnce() -> Option<String>) {
        if !connected {
            self.seeded = false;
        } else if self.known.is_none() && !self.seeded {
            self.seeded = true;
            self.known = read();
        }
    }
}

/// Мережа події WLAN: SSID, а якщо його в події немає — профіль.
fn network_of(event: &wlan::Event) -> String {
    let (wlan::Event::Connected { profile, ssid } | wlan::Event::Disconnected { profile, ssid, .. }) = event;
    if ssid.is_empty() {
        profile.clone()
    } else {
        ssid.clone()
    }
}

/// Назва поточного підключення: для Wi-Fi — мережа з подій WLAN, поки вона невідома (Opti
/// запустили вже підключеною) — назва адаптера; для решти — назва адаптера.
fn connection_name(adapter: Option<&Adapter>, via_wifi: bool, known: Option<&str>) -> String {
    match adapter {
        None => String::new(),
        Some(a) if via_wifi => known.map_or_else(|| a.name.clone(), String::from),
        Some(a) => a.name.clone(),
    }
}

fn run(_done: Sender<()>, events: Sender<Msg>, rx: Receiver<Msg>, stop: &AtomicBool) {
    // Зворотний виклик іде в системному потоці: лише неблокуюче надсилання, без жодної паніки.
    // Підписка закривається тут, коли потік завершується, а не у зворотному виклику.
    let subscription = wlan::subscribe(move |event| {
        let _ = events.send(Msg::Wifi(event));
    });
    if subscription.is_none() {
        // Без подій обрив Wi-Fi видно лише з пінгів, і причини Windows не буде.
        state::log("netwatch: WLAN events unavailable, Wi-Fi drops are seen only by pings");
    }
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
                // Розклад рівний; крок, що затягнувся, не наздоганяємо.
                next = (next + step_every).max(Instant::now());
            }
        }
    }
}

/// Подія WLAN; `false` — сторож зупинено.
fn wifi_event(net: &mut Net, event: wlan::Event, stop: &AtomicBool) -> bool {
    net.forget_route();
    net.known = Some(network_of(&event));
    let event = match event {
        wlan::Event::Connected { profile, .. } => WifiEvent::Connected { profile },
        wlan::Event::Disconnected { profile, code, reason, .. } => WifiEvent::Disconnected { profile, code, reason },
    };
    let actions = {
        let mut guard = lock(&SHARED);
        let Some(s) = guard.as_mut().filter(|_| !stop.load(Ordering::SeqCst)) else { return false };
        let Some((watch, started)) = s.watch.as_mut() else { return false };
        let actions = watch.wifi(ms(started.elapsed()), event);
        s.live.current = watch.current();
        actions
    };
    perform(actions);
    true
}

/// Один крок сторожа; `false` — сторож зупинено.
fn step(net: &mut Net, stop: &AtomicBool) -> bool {
    // Лише стан інтерфейсу: запити подробиць кожні 2 с у треї потребували б дозволу на розташування.
    let wifi = wlan::interface();
    if let Some(w) = &wifi {
        net.seed(w.connected, || wlan::last_connected(&w.guid).map(|event| network_of(&event)));
    }
    let seen = netinfo::default_route().map(|route| Seen {
        route,
        wifi_connected: wifi.as_ref().map(|w| w.connected),
        ssid: net.known.clone().filter(|_| wifi.as_ref().is_some_and(|w| w.connected)).unwrap_or_default(),
    });
    let adapter = net.adapter(seen);
    let via_wifi = adapter.as_ref().is_some_and(|a| match &wifi {
        Some(w) => w.guid.eq_ignore_ascii_case(&a.guid),
        None => a.kind == AdapterKind::Wifi,
    });
    // Маршрут ще є, а Wi-Fi уже ні: та сама мережа, а не «нове підключення».
    let connection = connection_name(adapter.as_ref(), via_wifi, net.known.as_deref());
    // Названо адаптером, бо мережа невідома: перша справжня назва — не нове підключення.
    let provisional = via_wifi && net.known.is_none();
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
            gateway: quieted(match gateway_addr {
                None => Probe::Skipped,
                Some(_) => gateway.map_or(Probe::Lost, Probe::Reply),
            }),
            internet: quieted(internet.map_or(Probe::Lost, Probe::Reply)),
            connection: connection.clone(),
            via_wifi,
            provisional,
        };
        let gateway_probe = tick.gateway;
        // З'єднання повернулося — наступний обрив рахує спроби з нуля.
        if tick.wifi_connected == Some(true) {
            lock(&RETRY).get_or_insert_with(Retry::default).reset();
        }
        let actions = watch.step(tick);
        s.live = Live {
            connection,
            gateway,
            internet,
            current: watch.current(),
            history: Vec::new(),
            gateway_skipped: watch.gateway_skipped(),
        };
        push_history(&mut s.history, (wall, gateway_probe, internet));
        actions
    };
    perform(actions);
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

fn perform(actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::Record(outage) => record(outage),
            Action::Reconnect { profile } => reconnect(&profile),
        }
    }
}

/// Перепідключає Wi-Fi до профілю, лише якщо це ввімкнено й радіо ввімкнене. Мережу поза зоною
/// пропускаємо й спроб за обрив не більше шести (`Retry`). Порожній список видимих мереж —
/// «невідомо» (без дозволу на розташування його немає): тоді пробуємо.
fn reconnect(profile: &str) {
    if !state::app().settings().net.reconnect {
        return;
    }
    let Some(wifi) = wlan::interface().filter(|w| w.radio_on && !w.connected) else { return };
    // Назва профілю не завжди збігається з SSID («Home 2»), а прихована мережа в списку не буває:
    // без справжнього SSID видимість вважаємо невідомою й пробуємо.
    let ssid = wlan::profile_ssid(&wifi.guid, profile);
    let visible: Vec<String> = wlan::visible(&wifi.guid).into_iter().map(|b| b.ssid).collect();
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let at = ms(EPOCH.get_or_init(Instant::now).elapsed());
    if lock(&RETRY).get_or_insert_with(Retry::default).allow(at, &visible, ssid.as_deref()) {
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
        let mut net = Net { route: Some((a.clone(), None, Instant::now())), known: None, seeded: false };
        assert!(!net.stale(&a));
        let event = wlan::Event::Connected { profile: "B".into(), ssid: "B".into() };
        wifi_event(&mut net, event, &AtomicBool::new(false));
        assert!(net.stale(&a));
    }

    #[test]
    fn known_is_seeded_from_the_event_log_once() {
        let mut net = Net::default();
        let mut reads = 0;
        // Не підключено — журнал не читаємо.
        net.seed(false, || {
            reads += 1;
            Some("Home".into())
        });
        assert_eq!((reads, net.known.as_deref()), (0, None));
        // Підключено, мережа невідома — читаємо раз, навіть якщо нічого не знайшли.
        net.seed(true, || {
            reads += 1;
            None
        });
        net.seed(true, || {
            reads += 1;
            Some("Home".into())
        });
        assert_eq!((reads, net.known.as_deref()), (1, None));
        // Відключилось і знову підключилось — ще одна спроба.
        net.seed(false, || None);
        net.seed(true, || {
            reads += 1;
            Some("Home".into())
        });
        assert_eq!((reads, net.known.as_deref()), (2, Some("Home")));
        // Мережу вже знаємо (з подій) — журнал не потрібен.
        let mut net = Net { known: Some("Office".into()), ..Net::default() };
        net.seed(true, || {
            reads += 1;
            Some("Home".into())
        });
        assert_eq!((reads, net.known.as_deref()), (2, Some("Office")));
    }

    #[test]
    fn wifi_connection_is_named_from_wlan_events() {
        let _serial = setup();
        stop();
        let mut net = Net::default();
        let wifi = Adapter { name: "Wi-Fi".into(), ..test_adapter() };
        // Opti запустили вже підключеною: подій ще не було — назва адаптера.
        assert_eq!(connection_name(Some(&wifi), true, net.known.as_deref()), "Wi-Fi");
        let event = wlan::Event::Connected { profile: "Home profile".into(), ssid: "Home".into() };
        wifi_event(&mut net, event, &AtomicBool::new(false));
        assert_eq!(connection_name(Some(&wifi), true, net.known.as_deref()), "Home");
        // Без SSID у події — профіль.
        let event =
            wlan::Event::Disconnected { profile: "Office".into(), ssid: String::new(), code: 0, reason: String::new() };
        wifi_event(&mut net, event, &AtomicBool::new(false));
        assert_eq!(connection_name(Some(&wifi), true, net.known.as_deref()), "Office");
        // Кабель і «немає маршруту» — як і раніше.
        assert_eq!(connection_name(Some(&wifi), false, net.known.as_deref()), "Wi-Fi");
        assert_eq!(connection_name(None, true, net.known.as_deref()), "");
    }

    fn test_adapter() -> Adapter {
        Adapter {
            index: 7,
            guid: "{00000000-0000-0000-0000-000000000007}".into(),
            name: "Adapter".into(),
            description: "Test".into(),
            kind: AdapterKind::Wifi,
            up: true,
            link_mbps: None,
            ipv4: Vec::new(),
            gateway: None,
            dns: Vec::new(),
            dns_manual: false,
        }
    }

    #[test]
    fn quiet_turns_losses_into_skips() {
        let _quiet = test_quiet_guard();
        quiet(Duration::from_secs(40));
        assert_eq!(quieted(Probe::Lost), Probe::Skipped);
        assert_eq!(quieted(Probe::Reply(5)), Probe::Reply(5));
        quiet(Duration::ZERO);
        assert_eq!(quieted(Probe::Lost), Probe::Lost);
    }

    #[test]
    fn history_is_capped_at_150() {
        let mut history = VecDeque::new();
        for i in 0..200 {
            push_history(&mut history, (i, Probe::Reply(1), None));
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
            wifi: Some(false),
        };
        record(outage.clone());
        stop();
        start_with(&OFF);
        assert!(journal().contains(&outage), "{:?}", journal());
        clear_journal();
        assert!(journal().is_empty());
    }
}
