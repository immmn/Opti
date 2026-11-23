//! Вкладка «Мережа»: хто винен в обривах і що з цим зробити.
//!
//! Живе (пінг, обрив, що триває, журнал) дає сторож ([`netwatch`]) — він оновлює вкладку після
//! кожного свого кроку. Повільне (адаптери, Wi-Fi, стан виправлень — реєстр, wlanapi, схеми
//! живлення) збирається у фоновому потоці, коли вкладку відкривають, і далі не частіше ніж раз на
//! 30 с. Поки вкладку видно, таймер раз на 2 с міряє швидкість, перечитує Wi-Fi (SSID, сигнал —
//! запити, що потребують дозволу на розташування, тож лише тут, а не в сторожі) і оновлює її
//! навіть без сторожа.
//! Виправлення Wi-Fi ідуть у фоновому потоці через процес з правами ([`netfix`]).

use crate::models::bind;
use crate::netfix::{self, Outcome};
use crate::netsample::SampleTest;
use crate::netwatch::{self, Live, HISTORY};
use crate::{chart, netgraph, nettest, speedtest, state, GraphGeo, MainWindow, Net, NetChip, NetRow};
use opti_core::i18n;
use opti_core::net::advice::{self, AdviceInput};
use opti_core::net::dns::{self, Measured};
use opti_core::net::fixes::{Backup, Fix, FixState};
use opti_core::net::journal::Journal;
use opti_core::net::watch::{By, Kind, Outage, Probe};
use opti_core::settings::GraphLines;
use opti_core::system::format::speed;
use opti_core::system::history::nice_ceiling;
use opti_win::dnsset;
use opti_win::metrics::NetMeter;
use opti_win::netinfo::{self, Adapter, AdapterKind};
use opti_win::system;
use opti_win::wlan::{self, Bss, Profile, Wifi};
use serde::Deserialize;
use slint::{ComponentHandle, VecModel};
use std::cell::{Cell, RefCell};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Повільні дані перечитуються не частіше.
const FRESH_FOR: Duration = Duration::from_secs(30);
/// Як часто оновлювати швидкість, поки вкладку видно.
const TICK: Duration = Duration::from_secs(2);
/// Скільки чекати, щоб зібрати в одне заповнення фонові збори, що скінчилися майже разом.
const FILL_DELAY: Duration = Duration::from_millis(150);
/// Скільки записів журналу показувати, поки його не розгорнули.
const JOURNAL_SHOWN: usize = 8;
/// Скільки сторож вважає обрив власним після початку перезапуску адаптера (рішення 5 плану).
const RESTART_WINDOW: Duration = Duration::from_secs(30);
/// Найменша верхня межа графіка пінгу, мс.
const MIN_CEILING_MS: f64 = 40.0;
/// Втрати, від яких колір — жовтий і червоний, %.
const LOSS_WARN: u32 = 1;
const LOSS_BAD: u32 = 10;
/// Код помилки Windows, коли не вдалося навіть створити потік.
const ERROR_GEN_FAILURE: u32 = 31;
const DAY: i64 = 86_400;
/// Рядок «немає дозволу на розташування»: його кнопка відкриває налаштування Windows.
const LOCATION: &str = "location";
/// Рядок підтвердження лімітного з'єднання перед тестом швидкості.
const TEST_CONFIRM: &str = "test:confirm";
/// Рядок відкату DNS.
const DNS_UNDO: &str = "dns:undo";
/// Підсумок, коли тест DNS не вдалося запустити.
const DNS_TEST: &str = "dns:test";

/// Повільні дані.
#[derive(Debug, Clone, Default)]
struct Slow {
    wifi: Option<Wifi>,
    /// Інтерфейс маршруту за замовчуванням.
    route: Option<u32>,
    adapters: Vec<Adapter>,
    /// GUID-и Wi-Fi-інтерфейсів (`wlan::interfaces`).
    wlan: Vec<String>,
    visible: Vec<Bss>,
    profiles: Vec<Profile>,
    fixes: FixState,
    backup: Backup,
}

impl Slow {
    fn route_adapter(&self) -> Option<&Adapter> {
        self.adapters.iter().find(|a| Some(a.index) == self.route)
    }
}

/// Читає все повільне. Лише читання, без прав; блокує — з фонового потоку.
fn collect_slow() -> Slow {
    let wifi = wlan::current();
    let guid = wifi.as_ref().map(|w| w.guid.clone());
    Slow {
        route: netinfo::default_route(),
        adapters: netinfo::adapters(),
        wlan: wlan::interfaces(),
        visible: guid.as_deref().map(wlan::visible).unwrap_or_default(),
        profiles: guid.as_deref().map(wlan::profiles).unwrap_or_default(),
        fixes: guid.as_deref().map(netfix::state).unwrap_or_default(),
        backup: netfix::backup(),
        wifi,
    }
}

/// Тон підсумку дії.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Ok,
    Bad,
    /// Скасовано, триває — без кольору.
    Neutral,
}

#[derive(Default)]
struct Page {
    slow: Option<Slow>,
    collected: Option<Instant>,
    collecting: bool,
    /// Wi-Fi перечитується (раз на крок таймера).
    reading: bool,
    /// Збір уже йшов, коли знадобився свіжий (після виправлення): зібрати ще раз, щойно скінчиться.
    again: bool,
    meter: NetMeter,
    /// Байт/с: (прийом, передача).
    speed: Option<(f64, f64)>,
    /// Виправлення, що триває (`NetRow::id`).
    busy: Option<String>,
    /// Підсумки дій: (id, текст, тон).
    statuses: Vec<(String, String, Tone)>,
    journal_all: bool,
    /// Знімок (`--screenshot`): стан сторожа й журнал зі зразка замість справжніх.
    sample: Option<(Live, Vec<Outage>)>,
    /// Знімок: стан тесту швидкості й чи лімітне з'єднання.
    test_sample: Option<(speedtest::State, bool)>,
    /// Результати тесту DNS (відсортовані); `None` — тесту ще не було.
    dns_results: Option<nettest::DnsRun>,
    dns_running: bool,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static TIMER: slint::Timer = slint::Timer::default();
    static FILL_PENDING: Cell<bool> = const { Cell::new(false) };
    static CHIPS: Rc<VecModel<NetChip>> = Rc::new(VecModel::default());
    static JOURNAL: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static ADAPTERS: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static FIXES: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static NETWORKS: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static TIPS: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static TEST_ROWS: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
    static DNS_ROWS: Rc<VecModel<NetRow>> = Rc::new(VecModel::default());
}

/// Запит на заповнення вже чекає таймера: фонові збори (тик, Wi-Fi, граф, повільне) закінчуються
/// майже разом і не мають заповнювати сторінку по кілька разів за крок.
fn request_fill(pending: &Cell<bool>) -> bool {
    !pending.replace(true)
}

/// Заповнити сторінку трохи згодом, одним разом на всі запити за цей час.
pub fn refresh_soon() {
    if FILL_PENDING.with(request_fill) {
        slint::Timer::single_shot(FILL_DELAY, || {
            FILL_PENDING.with(|p| p.set(false));
            crate::ui::refresh_net();
        });
    }
}

fn with_page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

/// Вкладку відкрили: зібрати повільне, якщо його ще немає або воно застаріло.
pub fn open() {
    if stale() {
        collect();
    }
}

fn stale() -> bool {
    with_page(|p| p.sample.is_none() && !p.collecting && p.collected.is_none_or(|at| at.elapsed() >= FRESH_FOR))
}

/// Зібрати повільне у фоні; якщо збір уже йде — ще раз після нього.
fn collect() {
    let busy = with_page(|p| {
        p.again = p.collecting;
        std::mem::replace(&mut p.collecting, true)
    });
    if busy {
        return;
    }
    let spawned = std::thread::Builder::new().name("opti-net".into()).spawn(|| {
        let slow = collect_slow();
        let _ = slint::invoke_from_event_loop(move || {
            let again = with_page(|p| {
                p.slow = Some(slow);
                p.collected = Some(Instant::now());
                p.collecting = false;
                std::mem::take(&mut p.again)
            });
            if again {
                collect();
            }
            refresh_soon();
        });
    });
    if spawned.is_err() {
        with_page(|p| p.collecting = false);
    }
}

/// Вмикає таймер вкладки, поки її видно; вимикає, коли ні.
pub fn watch(on: bool) {
    TIMER.with(|timer| {
        if !on {
            timer.stop();
            // Без пульсу таймер крапок «Живе» стоїть: у згорнутому вікні нічого не тікає.
            // Після показу пульс повертає перше ж опитування.
            if let Some(ui) = crate::ui::window() {
                ui.global::<Net>().set_graph_pulse(0.0);
            }
        } else if !timer.running() {
            // Перший вимір лише запам'ятовує лічильники: швидкість — від наступного.
            with_page(|p| {
                p.meter.sample();
                p.speed = None;
            });
            timer.start(slint::TimerMode::Repeated, TICK, tick);
            netgraph::poll();
        }
    });
}

fn tick() {
    with_page(|p| {
        if p.sample.is_none() {
            p.speed = p.meter.sample();
        }
    });
    if stale() {
        collect();
    } else {
        refresh_wifi();
    }
    netgraph::poll();
    refresh_soon();
}

/// Перечитати Wi-Fi для карток у фоні (сигнал змінюється частіше, ніж раз на 30 с).
fn refresh_wifi() {
    let skip = with_page(|p| p.sample.is_some() || p.slow.is_none() || std::mem::replace(&mut p.reading, true));
    if skip {
        return;
    }
    let spawned = std::thread::Builder::new().name("opti-net-wifi".into()).spawn(|| {
        let wifi = wlan::current();
        let _ = slint::invoke_from_event_loop(move || {
            with_page(|p| {
                p.reading = false;
                if let Some(slow) = p.slow.as_mut() {
                    slow.wifi = wifi;
                }
            });
            refresh_soon();
        });
    });
    if spawned.is_err() {
        with_page(|p| p.reading = false);
    }
}

// ---------------------------------------------------------------- дії

/// Що робить кнопка рядка.
fn fix_of(id: &str) -> Option<Fix> {
    match id {
        "power" => Some(Fix::Power),
        "sleep" => Some(Fix::DeviceSleep),
        // Відкат DNS: провайдер не потрібен (процес з правами бере копію).
        DNS_UNDO => Some(Fix::Dns { provider: String::new() }),
        _ => id.strip_prefix("profile:").map(|name| Fix::ProfileAuto { name: name.to_string() }).or_else(|| {
            let provider = id.strip_prefix("dns:")?;
            dns::servers_of(provider).map(|_| Fix::Dns { provider: provider.to_string() })
        }),
    }
}

/// Куди йде клік по кнопці рядка.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Location,
    TestStart,
    TestCancel,
    Fix,
}

/// `undo` — натиснуто другу кнопку рядка. Рядок підтвердження тесту й «Налаштування розташування»
/// обробляються до `act`.
fn route(id: &str, undo: bool) -> Route {
    match (id, undo) {
        (LOCATION, false) => Route::Location,
        (TEST_CONFIRM, false) => Route::TestStart,
        (TEST_CONFIRM, true) => Route::TestCancel,
        _ => Route::Fix,
    }
}

/// GUID адаптера, на якому діє виправлення: DNS — адаптер маршруту, решта — Wi-Fi.
fn adapter_for(fix: &Fix, slow: &Slow) -> Option<String> {
    let guid = if matches!(fix, Fix::Dns { .. }) {
        slow.route_adapter().map(|a| &a.guid)
    } else {
        slow.wifi.as_ref().map(|w| &w.guid)
    };
    guid.cloned()
}

/// Скільки сторож вважає обрив власним, коли Opti перезапускає адаптер («вимикання адаптера»).
/// До підсумку (`None`) — увесь можливий час UAC і процесу з правами плюс 30 с: повільна відповідь
/// в UAC не має перетворити власний перезапуск на справжній обрив. Після «готово» — 30 с від
/// завершення; після відмови чи збою вікно закривається.
fn restart_window(outcome: Option<Outcome>) -> Duration {
    match outcome {
        None => Duration::from_millis(u64::from(netfix::ELEVATED_TIMEOUT_MS)) + RESTART_WINDOW,
        Some(Outcome::Done) => RESTART_WINDOW,
        Some(Outcome::Cancelled | Outcome::Failed(_) | Outcome::BackupBroken | Outcome::BackupLocked) => Duration::ZERO,
    }
}

/// Причина обриву: для відомих кодів — власний текст Opti (Windows пише мовою системи),
/// для решти — текст Windows як є.
fn reason_text(code: Option<u32>, reason: Option<&str>) -> Option<String> {
    match code {
        Some(0) => Some(i18n::t("net.reason.0")),
        Some(3) => Some(i18n::t("net.reason.3")),
        _ => reason.filter(|r| !r.trim().is_empty()).map(String::from),
    }
}

/// Застосувати чи відкотити виправлення: у фоновому потоці, одне за раз.
fn act(id: &str, undo: bool) {
    let Some(fix) = fix_of(id) else { return };
    // Той самий Wi-Fi, що показують картки; DNS міняється на адаптері маршруту за замовчуванням.
    let dns = matches!(fix, Fix::Dns { .. });
    let adapter = with_page(|p| p.slow.as_ref().and_then(|s| adapter_for(&fix, s)));
    let Some(adapter) = adapter else {
        // Картки вже зникнуть із наступним оновленням, але клік не має пропасти мовчки.
        let key = if dns { "net.dns.no_adapter" } else { "net.fix.no_adapter" };
        with_page(|p| {
            p.statuses.retain(|(row, _, _)| row != id);
            p.statuses.push((id.to_string(), i18n::t(key), Tone::Bad));
        });
        crate::ui::refresh_net();
        return;
    };
    let started = with_page(|p| {
        if p.busy.is_some() || p.sample.is_some() {
            return false;
        }
        p.busy = Some(id.to_string());
        p.statuses.retain(|(row, _, _)| row != id);
        true
    });
    if !started {
        return;
    }
    crate::ui::refresh_net();
    let (id, back) = (id.to_string(), id.to_string());
    let spawned = std::thread::Builder::new().name("opti-net-fix".into()).spawn(move || {
        // Перезапуск адаптера — і при застосуванні, і при відкаті: сторож запише його як власний.
        let restarts = fix == Fix::DeviceSleep;
        if restarts {
            netwatch::expect_restart(restart_window(None));
        }
        let outcome = netfix::apply(fix, undo, &adapter);
        if restarts {
            netwatch::expect_restart(restart_window(Some(outcome)));
        }
        let _ = slint::invoke_from_event_loop(move || finish(id, outcome));
    });
    if spawned.is_err() {
        finish(back, Outcome::Failed(ERROR_GEN_FAILURE));
    }
}

/// Налаштування розташування Windows: без дозволу wlanapi не дає SSID, сигналу й сусідніх мереж.
fn open_location() {
    const URI: &str = "ms-settings:privacy-location";
    if !system::open(URI) {
        state::log(&format!("net: could not open {URI}"));
    }
}

fn finish(id: String, outcome: Outcome) {
    let (text, tone) = outcome_status(outcome);
    with_page(|p| {
        p.busy = None;
        // Після зміни DNS «поточний» у результатах застарів: тест треба зробити знову.
        if outcome == Outcome::Done && id.starts_with("dns:") {
            p.dns_results = None;
        }
        p.statuses.retain(|(row, _, _)| *row != id);
        p.statuses.push((id, text, tone));
    });
    // Після запису (навіть невдалого — він міг пройти частково) — перечитати стан і копію.
    if outcome != Outcome::Cancelled {
        collect();
    }
    crate::ui::refresh_net();
}

fn outcome_status(outcome: Outcome) -> (String, Tone) {
    match outcome {
        Outcome::Done => (i18n::t("net.done"), Tone::Ok),
        // Відмова в UAC — не помилка.
        Outcome::Cancelled => (i18n::t("net.cancelled"), Tone::Neutral),
        Outcome::Failed(code) => (i18n::tv("net.failed", &[("code", &code.to_string())]), Tone::Bad),
        Outcome::BackupBroken => (i18n::t("net.fix.backup_broken"), Tone::Bad),
        Outcome::BackupLocked => (i18n::t("net.fix.backup_locked"), Tone::Bad),
    }
}

/// Адаптер маршруту й його DNS зараз.
fn route_dns(p: &Page) -> (String, Vec<Ipv4Addr>) {
    p.slow.as_ref().and_then(|s| s.route_adapter()).map_or_else(Default::default, |a| (a.guid.clone(), a.dns.clone()))
}

/// Тест DNS: по потоку на сервер, запити всередині сервера — по черзі; результат — в потік інтерфейсу.
/// Результат, знятий для іншого адаптера чи іншого DNS, ніж зараз, відкидається.
fn dns_test() {
    let started = with_page(|p| {
        // Поки DNS змінюється, «поточний» ще не відомий.
        let changing = p.busy.as_deref().is_some_and(|id| id.starts_with("dns:"));
        let (guid, current) = route_dns(p);
        let speed = matches!(speedtest::state(), speedtest::State::Running { .. });
        if p.sample.is_some() || !nettest::dns_test_allowed(!guid.is_empty(), p.dns_running, changing, speed) {
            return None;
        }
        p.dns_running = true;
        Some((guid, current))
    });
    let Some((guid, current)) = started else { return };
    crate::ui::refresh_net();
    let spawned = std::thread::Builder::new().name("opti-net-dns".into()).spawn(move || {
        let stop = AtomicBool::new(false);
        let mut list = dns::targets(&current);
        std::thread::scope(|scope| {
            let stop = &stop;
            let workers: Vec<_> = list
                .iter()
                .map(|m| {
                    let server = SocketAddrV4::new(m.addr, 53);
                    std::thread::Builder::new().spawn_scoped(scope, move || {
                        dns::measure(server, stop, |s, domain| dns::query_ms(s, domain, dns::TIMEOUT_MS))
                    })
                })
                .collect();
            for (m, worker) in list.iter_mut().zip(workers) {
                m.ms = worker.ok().and_then(|w| w.join().ok()).flatten();
            }
        });
        let run = nettest::DnsRun { adapter: guid, current, list: dns::rank(list) };
        let _ = slint::invoke_from_event_loop(move || {
            with_page(|p| {
                let (guid, current) = route_dns(p);
                p.dns_results = Some(run).filter(|r| r.fresh(&guid, &current));
                p.dns_running = false;
            });
            crate::ui::refresh_net();
        });
    });
    if spawned.is_err() {
        with_page(|p| {
            p.dns_running = false;
            p.dns_results = None;
            p.statuses.retain(|(row, _, _)| row != DNS_TEST);
            p.statuses.push((DNS_TEST.to_string(), i18n::t("net.dns.test_failed"), Tone::Bad));
        });
        crate::ui::refresh_net();
    }
}

pub fn connect(ui: &MainWindow) {
    // (Не частіше за раз на 30 с і в фоновому потоці.)
    // Повільне збираємо вже зараз, а не з відкриттям вкладки: інакше картки Wi-Fi при першому
    // відкритті з'являються пізніше за решту.
    open();
    crate::netgraph::install_geometry(&ui.global::<GraphGeo>());
    let g = ui.global::<Net>();
    g.on_set_graph_lines(|dots| {
        state::app().update_settings(|s| s.graph_lines = if dots { GraphLines::Dots } else { GraphLines::Solid });
        crate::ui::refresh_net();
    });
    g.on_clear_journal(|| {
        if with_page(|p| p.sample.is_none()) {
            netwatch::clear_journal();
        }
        crate::ui::refresh_net();
    });
    g.on_toggle_journal(|| {
        with_page(|p| p.journal_all = !p.journal_all);
        crate::ui::refresh_net();
    });
    g.on_apply(|id| match route(&id, false) {
        Route::Location => open_location(),
        Route::TestStart => {
            if with_page(|p| p.sample.is_none() && !p.dns_running) {
                speedtest::start(true);
            }
        }
        _ => act(&id, false),
    });
    g.on_undo(|id| match route(&id, true) {
        Route::TestCancel => {
            if with_page(|p| p.sample.is_none()) {
                speedtest::cancel_confirm();
            }
        }
        _ => act(&id, true),
    });
    g.on_test_clicked(|| {
        if with_page(|p| p.sample.is_some()) {
            return;
        }
        let running = matches!(speedtest::state(), speedtest::State::Running { .. });
        match nettest::speed_click(running, with_page(|p| p.dns_running)) {
            nettest::SpeedClick::Stop => speedtest::stop(),
            nettest::SpeedClick::Start => speedtest::start(false),
            nettest::SpeedClick::Ignore => {}
        }
    });
    g.on_dns_test(dns_test);
    g.on_set_watch(|on| {
        netwatch::set_enabled(on);
        crate::ui::refresh_net();
    });
    g.on_set_reconnect(|on| {
        state::app().update_settings(|s| s.net.reconnect = on);
        crate::ui::refresh_net();
    });
    // Розмір графіка змінився: перемалювати після поточної розкладки, а не посеред неї.
    g.on_chart_resized(|| {
        slint::Timer::single_shot(Duration::ZERO, || {
            if let Some(ui) = crate::ui::window().filter(|_| crate::ui::showing("net")) {
                fill_chart(&ui.global::<Net>(), &live_now().0);
            }
        });
    });
}

// ---------------------------------------------------------------- знімок

/// Підставні дані для знімка: `OPTI_SCREENSHOT_NET=<файл.json>` (див. `docs/screenshots/net-sample.json`).
#[derive(Deserialize)]
struct Sample {
    #[serde(default)]
    wifi: Option<SampleWifi>,
    #[serde(default)]
    gateway_skipped: bool,
    /// Обрив, що триває: (тип, скільки секунд тому почався).
    #[serde(default)]
    current: Option<(Kind, i64)>,
    /// Пінги за кроками (`null` — втрата); повторюються, доки не наберуть 5 хв.
    #[serde(default)]
    gateway: Vec<Option<u32>>,
    #[serde(default)]
    internet: Vec<Option<u32>>,
    adapters: Vec<SampleAdapter>,
    #[serde(default)]
    visible: Vec<SampleBss>,
    #[serde(default)]
    profiles: Vec<SampleProfile>,
    #[serde(default)]
    power_ok: bool,
    #[serde(default)]
    sleep_ok: bool,
    #[serde(default)]
    backup: Backup,
    /// Записи журналу; `start` — скільки секунд тому.
    #[serde(default)]
    journal: Vec<Outage>,
    /// Байт/с: (прийом, передача).
    #[serde(default)]
    speed: Option<(f64, f64)>,
    /// Показати виправлення посеред виконання.
    #[serde(default)]
    busy: Option<String>,
    /// Стан тесту швидкості.
    #[serde(default)]
    speed_test: Option<SampleTest>,
    /// Результати тесту DNS: (назва, мс; `null` — не відповідає). Немає — тесту ще не було.
    #[serde(default)]
    dns: Option<Vec<(String, Option<u32>)>>,
    /// З'єднання для картки «Зв'язки»: `{"app", "host", "conns"}`.
    #[serde(default)]
    graph: serde_json::Value,
}

#[derive(Deserialize)]
struct SampleWifi {
    ssid: String,
    signal: u32,
    mhz: u32,
}

#[derive(Deserialize)]
struct SampleAdapter {
    name: String,
    description: String,
    /// "wifi", "ethernet" або "other".
    kind: String,
    up: bool,
    link_mbps: Option<u64>,
    #[serde(default)]
    ipv4: Vec<Ipv4Addr>,
    gateway: Option<Ipv4Addr>,
    #[serde(default)]
    dns: Vec<Ipv4Addr>,
    #[serde(default)]
    dns_manual: bool,
    /// Маршрут за замовчуванням іде через цей адаптер.
    #[serde(default)]
    route: bool,
}

#[derive(Deserialize)]
struct SampleBss {
    ssid: String,
    mhz: u32,
    signal: u32,
}

#[derive(Deserialize)]
struct SampleProfile {
    name: String,
    auto: bool,
}

/// GUID адаптера у зразку — за порядковим номером.
fn sample_guid(index: usize) -> String {
    format!("{{00000000-0000-0000-0000-{:012}}}", index + 1)
}

/// Зразок → повільні дані, стан сторожа й журнал на момент `now`.
fn from_sample(sample: Sample, now: i64) -> (Slow, Live, Vec<Outage>) {
    let adapters: Vec<Adapter> = sample
        .adapters
        .iter()
        .enumerate()
        .map(|(i, a)| Adapter {
            index: i as u32 + 1,
            guid: sample_guid(i),
            name: a.name.clone(),
            description: a.description.clone(),
            kind: match a.kind.as_str() {
                "wifi" => AdapterKind::Wifi,
                "ethernet" => AdapterKind::Ethernet,
                _ => AdapterKind::Other,
            },
            up: a.up,
            link_mbps: a.link_mbps,
            ipv4: a.ipv4.clone(),
            gateway: a.gateway,
            dns: a.dns.clone(),
            dns_manual: a.dns_manual,
        })
        .collect();
    let route = sample.adapters.iter().position(|a| a.route).map(|i| i as u32 + 1);
    let wifi_guid = adapters.iter().find(|a| a.kind == AdapterKind::Wifi).map(|a| a.guid.clone());
    let wifi = wifi_guid.map(|guid| {
        let (ssid, signal, mhz) =
            sample.wifi.as_ref().map_or((String::new(), 0, 0), |w| (w.ssid.clone(), w.signal, w.mhz));
        Wifi {
            guid,
            profile: ssid.clone(),
            connected: !ssid.is_empty(),
            ssid,
            signal,
            mhz,
            radio_on: true,
            denied: false,
        }
    });
    let slow = Slow {
        route,
        // Wi-Fi-інтерфейс зразка — його Wi-Fi-адаптер.
        wlan: wifi.iter().map(|w| w.guid.clone()).collect(),
        visible: sample.visible.into_iter().map(|b| Bss { ssid: b.ssid, mhz: b.mhz, signal: b.signal }).collect(),
        profiles: sample
            .profiles
            .into_iter()
            .map(|p| Profile { name: p.name, auto: p.auto, all_users: true })
            .collect(),
        fixes: FixState { power_ok: sample.power_ok, sleep_ok: sample.sleep_ok },
        backup: sample.backup,
        wifi: wifi.clone(),
        adapters,
    };
    let at = |list: &[Option<u32>], i: usize| if list.is_empty() { None } else { list[i % list.len()] };
    let probed = slow.route_adapter().is_some_and(|a| a.gateway.is_some()) && !sample.gateway_skipped;
    let history: Vec<netwatch::Sample> = (0..HISTORY)
        .map(|i| {
            let gateway =
                if probed { at(&sample.gateway, i).map_or(Probe::Lost, Probe::Reply) } else { Probe::Skipped };
            (now - 2 * (HISTORY - 1 - i) as i64, gateway, at(&sample.internet, i))
        })
        .collect();
    let reply = |probe: Probe| if let Probe::Reply(ms) = probe { Some(ms) } else { None };
    let last = history.last().copied();
    let connection = match (&wifi, slow.route_adapter()) {
        (Some(w), Some(a)) if a.kind == AdapterKind::Wifi && w.connected => w.ssid.clone(),
        (_, Some(a)) => a.name.clone(),
        (_, None) => String::new(),
    };
    let live = Live {
        connection,
        gateway: last.and_then(|s| reply(s.1)),
        internet: last.and_then(|s| s.2),
        current: sample.current.map(|(kind, ago)| (kind, now - ago)),
        history,
        gateway_skipped: sample.gateway_skipped,
    };
    let journal = sample.journal.into_iter().map(|o| Outage { start: now - o.start, ..o }).collect();
    (slow, live, journal)
}

/// Знімок (`--screenshot`): дані одразу, без потоків. `OPTI_SCREENSHOT_NET=<файл.json>` — зразок,
/// інакше — справжнє повільне цього ПК (сторожа в режимі знімка немає).
pub fn screenshot_load() {
    let now = now_wall();
    let sample = std::env::var_os("OPTI_SCREENSHOT_NET")
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Sample>(&text).ok());
    with_page(|p| {
        match sample {
            Some(sample) => {
                netgraph::load_sample(&sample.graph);
                p.speed = sample.speed;
                p.busy = sample.busy.clone();
                p.test_sample = Some(
                    sample.speed_test.as_ref().map_or((speedtest::State::Idle, false), |t| (t.state(), t.metered)),
                );
                let dns_sample = sample.dns.clone();
                let (slow, live, journal) = from_sample(sample, now);
                p.dns_results = dns_sample.map(|results| {
                    let (adapter, current) =
                        slow.route_adapter().map_or_else(Default::default, |a| (a.guid.clone(), a.dns.clone()));
                    let list = dns::targets(&current)
                        .into_iter()
                        .map(|m| Measured { ms: results.iter().find(|(n, _)| *n == m.name).and_then(|r| r.1), ..m })
                        .collect();
                    nettest::DnsRun { adapter, current, list: dns::rank(list) }
                });
                p.slow = Some(slow);
                p.sample = Some((live, journal));
            }
            None => p.slow = Some(collect_slow()),
        }
        p.collected = Some(Instant::now());
    });
}

// ---------------------------------------------------------------- показ

fn now_wall() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Стан сторожа й журнал: зі зразка або справжні.
fn live_now() -> (Live, Vec<Outage>) {
    with_page(|p| p.sample.clone()).unwrap_or_else(|| (netwatch::live(), netwatch::journal()))
}

/// Усе, з чого будується вкладка.
struct Facts<'a> {
    live: &'a Live,
    slow: Option<&'a Slow>,
    journal: &'a [Outage],
    now: i64,
    /// Зсув місцевого часу, с.
    offset: i32,
    watching: bool,
    speed: Option<(f64, f64)>,
    busy: Option<&'a str>,
    statuses: &'a [(String, String, Tone)],
    journal_all: bool,
}

/// Пінг для показу.
#[derive(Debug, Default)]
struct PingView {
    title: String,
    /// Замість чисел і графіка; порожньо — числа є.
    note: String,
    now: String,
    median: String,
    loss: String,
    loss_level: &'static str,
}

/// Медіана й втрати за 5 хв.
#[derive(Debug, PartialEq, Eq)]
struct PingStats {
    /// `None` — жодної відповіді.
    median: Option<u32>,
    /// Втрати, %.
    loss: u32,
}

/// Усе, що показують картки, — уже перекладене.
#[derive(Debug, Default)]
struct View {
    connection: String,
    connection_level: &'static str,
    now: String,
    now_level: &'static str,
    week: String,
    chips: Vec<NetChip>,
    wifi: bool,
    journal: Vec<NetRow>,
    journal_note: String,
    journal_more: String,
    ping_note: String,
    gateway: PingView,
    internet: PingView,
    down: String,
    up: String,
    adapters: Vec<NetRow>,
    fixes: Vec<NetRow>,
    networks: Vec<NetRow>,
    tips: Vec<NetRow>,
    tips_note: String,
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Net>();
    let (live, journal) = live_now();
    let watching = state::app().settings().net.watch;
    let reconnect = state::app().settings().net.reconnect;
    let (view, ready, busy) = with_page(|p| {
        let facts = Facts {
            live: &live,
            slow: p.slow.as_ref(),
            journal: &journal,
            now: now_wall(),
            offset: system::utc_offset_secs(),
            watching,
            speed: p.speed,
            busy: p.busy.as_deref(),
            statuses: &p.statuses,
            journal_all: p.journal_all,
        };
        (view(&facts), p.slow.is_some(), p.busy.is_some())
    });
    g.set_ready(ready);
    g.set_watching(watching);
    g.set_reconnect(reconnect);
    g.set_wifi(view.wifi);
    g.set_busy(busy);
    g.set_connection(view.connection.into());
    g.set_connection_level(view.connection_level.into());
    g.set_now_text(view.now.into());
    g.set_now_level(view.now_level.into());
    g.set_week_text(view.week.into());
    CHIPS.with(|m| bind(m, view.chips, || g.get_chips(), |v| g.set_chips(v)));
    g.set_journal_clearable(!journal.is_empty());
    JOURNAL.with(|m| bind(m, view.journal, || g.get_journal(), |v| g.set_journal(v)));
    g.set_journal_note(view.journal_note.into());
    g.set_journal_more(view.journal_more.into());
    g.set_ping_note(view.ping_note.into());
    let p = &view.gateway;
    g.set_gw_title(p.title.clone().into());
    g.set_gw_note(p.note.clone().into());
    g.set_gw_now(p.now.clone().into());
    g.set_gw_median(p.median.clone().into());
    g.set_gw_loss(p.loss.clone().into());
    g.set_gw_loss_level(p.loss_level.into());
    let p = &view.internet;
    g.set_inet_title(p.title.clone().into());
    g.set_inet_note(p.note.clone().into());
    g.set_inet_now(p.now.clone().into());
    g.set_inet_median(p.median.clone().into());
    g.set_inet_loss(p.loss.clone().into());
    g.set_inet_loss_level(p.loss_level.into());
    fill_chart(&g, &live);
    g.set_down(view.down.into());
    g.set_up(view.up.into());
    ADAPTERS.with(|m| bind(m, view.adapters, || g.get_adapters(), |v| g.set_adapters(v)));
    FIXES.with(|m| bind(m, view.fixes, || g.get_fixes(), |v| g.set_fixes(v)));
    NETWORKS.with(|m| bind(m, view.networks, || g.get_networks(), |v| g.set_networks(v)));
    TIPS.with(|m| bind(m, view.tips, || g.get_tips(), |v| g.set_tips(v)));
    g.set_tips_note(view.tips_note.into());
    let down = with_page(|p| p.speed.map_or(0.0, |s| s.0));
    netgraph::fill(&g, down);
    fill_tests(&g);
}

/// Картки «Тест швидкості» й «DNS»: вхідні дані збирає сторінка, рядки будує `nettest`.
fn fill_tests(g: &Net) {
    let (test, metered, dns_input, has_route) = with_page(|p| {
        let (test, metered) = p.test_sample.clone().unwrap_or_else(|| (speedtest::state(), speedtest::metered()));
        let route = p.slow.as_ref().and_then(|s| s.route_adapter());
        let saved = route.and_then(|a| {
            let slow = p.slow.as_ref()?;
            slow.backup.dns.iter().find(|d| d.adapter.eq_ignore_ascii_case(&a.guid)).cloned()
        });
        let (guid, current) = route_dns(p);
        let input = nettest::DnsInput {
            current: current.clone(),
            results: p.dns_results.as_ref().filter(|r| r.fresh(&guid, &current)).map(|r| r.list.clone()),
            running: p.dns_running,
            supported: dnsset::supported(),
            saved,
            busy: p.busy.clone(),
            statuses: p.statuses.iter().map(|(id, text, tone)| (id.clone(), text.clone(), tone_name(*tone))).collect(),
        };
        (test, metered, input, !guid.is_empty())
    });
    let (rows, note, action) = nettest::test_view(&test, metered);
    TEST_ROWS.with(|m| bind(m, rows, || g.get_test_rows(), |v| g.set_test_rows(v)));
    g.set_test_note(note.into());
    g.set_test_action(action.into());
    let (rows, note, action) = nettest::dns_view(&dns_input);
    DNS_ROWS.with(|m| bind(m, rows, || g.get_dns_rows(), |v| g.set_dns_rows(v)));
    g.set_dns_note(note.into());
    g.set_dns_action(action.into());
    // Поки DNS змінюється, перевіряти нічого: «поточний» ще не відомий.
    let changing = dns_input.busy.as_deref().is_some_and(|id| id.starts_with("dns:"));
    let speed = matches!(test, speedtest::State::Running { .. });
    g.set_dns_action_enabled(nettest::dns_test_allowed(has_route, dns_input.running, changing, speed));
    g.set_test_action_enabled(nettest::speed_click(speed, dns_input.running) != nettest::SpeedClick::Ignore);
}

/// Пінги з історії: шлюз (пропущені кроки — не втрати й не беруться) та інтернет.
fn ping_values(live: &Live) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let gateway = live
        .history
        .iter()
        .filter_map(|s| match s.1 {
            Probe::Reply(ms) => Some(Some(ms)),
            Probe::Lost => Some(None),
            Probe::Skipped => None,
        })
        .collect();
    (gateway, live.history.iter().map(|s| s.2).collect())
}

/// Графіки пінгу під поточний розмір. Втрата — червона риска, а лінія на ній тримає попереднє
/// значення: стрибок до верху читався б як дуже великий пінг.
fn fill_chart(g: &Net, live: &Live) {
    let (w, h) = (f64::from(g.get_chart_width()), f64::from(g.get_chart_height()));
    let (gateway, internet) = ping_values(live);
    let draw = |values: &[Option<u32>]| {
        let max = values.iter().flatten().copied().max().map_or(0.0, f64::from);
        let ceiling = nice_ceiling(max.max(MIN_CEILING_MS));
        let mut last = 0.0;
        let points: Vec<f64> = values
            .iter()
            .map(|v| {
                last = v.map_or(last, f64::from);
                last
            })
            .collect();
        let (line, area, _) = chart::series(&points, HISTORY, ceiling, w, h);
        let lost: Vec<bool> = values.iter().map(Option::is_none).collect();
        (line, area, chart::marks(&lost, HISTORY, w, h), ms_text(ceiling as u32))
    };
    let (line, area, lost, top) = draw(&gateway);
    g.set_gw_line(line.into());
    g.set_gw_area(area.into());
    g.set_gw_lost(lost.into());
    g.set_gw_top(top.into());
    let (line, area, lost, top) = draw(&internet);
    g.set_inet_line(line.into());
    g.set_inet_area(area.into());
    g.set_inet_lost(lost.into());
    g.set_inet_top(top.into());
}

/// Медіана відповідей і частка втрат; `None` — замірів ще немає.
fn ping_summary(values: &[Option<u32>]) -> Option<PingStats> {
    if values.is_empty() {
        return None;
    }
    let mut replies: Vec<u32> = values.iter().flatten().copied().collect();
    replies.sort_unstable();
    let n = replies.len();
    let median = match n {
        0 => None,
        _ if n % 2 == 1 => Some(replies[n / 2]),
        _ => Some((replies[n / 2 - 1] + replies[n / 2]).div_ceil(2)),
    };
    let lost = (values.len() - n) as u32;
    Some(PingStats { median, loss: (lost * 100 + values.len() as u32 / 2) / values.len() as u32 })
}

fn ms_text(ms: u32) -> String {
    format!("{ms} {}", i18n::t("net.unit.ms"))
}

fn view(f: &Facts) -> View {
    let live = f.live;
    // Без сторожа (чи до першого його кроку) підключення видно з повільних даних.
    let from_watch = f.watching && !live.history.is_empty();
    let wifi = f.slow.and_then(|s| s.wifi.clone());
    // Немає дозволу на розташування: ні SSID, ні частоти, ні сусідніх мереж (Windows 11 24H2+).
    let denied = wifi.as_ref().is_some_and(|w| w.denied);
    let connection = if from_watch { live.connection.clone() } else { f.slow.map(slow_connection).unwrap_or_default() };
    let mut v = View { wifi: wifi.is_some(), ..View::default() };

    // Через Wi-Fi (телефон чи роутер) чи кабель (лише роутер): від цього залежать підказки.
    let on_wifi = match f.slow.and_then(Slow::route_adapter) {
        Some(a) => a.kind == AdapterKind::Wifi,
        None => {
            wifi.as_ref().is_some_and(|w| !connection.is_empty() && (w.ssid == connection || w.profile == connection))
        }
    };

    // Зведення.
    v.connection = connection_text(&connection, wifi.as_ref());
    let current = live.current.filter(|_| f.watching);
    (v.now, v.now_level) = if !f.watching {
        (i18n::t("net.now.off"), "unknown")
    } else if let Some((kind, start)) = current {
        let kind_name =
            if kind == Kind::GatewaySilent && !on_wifi { i18n::t("net.kind.router") } else { kind_text(kind) };
        let mut text = i18n::tv("net.now.outage", &[("kind", &kind_name), ("time", &span((f.now - start).max(0)))]);
        if kind == Kind::NoInternet {
            let hint = i18n::t(if on_wifi { "net.now.hint_phone" } else { "net.now.hint_router" });
            text = i18n::tv("net.now.hint_join", &[("text", &text), ("hint", &hint)]);
        }
        (text, kind_level(kind))
    } else if connection.is_empty() && f.slow.is_some() {
        (i18n::t("net.now.none"), "bad")
    } else if live.history.is_empty() {
        (i18n::t("net.now.checking"), "unknown")
    } else {
        (i18n::t("net.now.ok"), "ok")
    };
    v.connection_level = if connection.is_empty() && f.slow.is_some() { "bad" } else { v.now_level };
    let stats = Journal::from_entries(f.journal.to_vec()).stats(f.now, f.offset);
    v.week = if stats.week == 0 {
        i18n::t("net.week.none")
    } else {
        let counts = [("today", stats.today.to_string()), ("week", stats.week.to_string())];
        let mut text = i18n::tv("net.week.counts", &[("today", &counts[0].1), ("week", &counts[1].1)]);
        if let Some(reason) = reason_text(stats.top_code, stats.top_reason.as_deref()) {
            text.push_str(&i18n::tv("net.week.top", &[("reason", &reason)]));
        }
        text
    };

    // Поради.
    let (mut switched_to, phone_drops) = advice::week(f.journal, f.now, f.offset);
    // «Інші мережі» без дозволу на розташування не показуємо (як і «Є 5 ГГц»).
    if denied {
        switched_to.clear();
    }
    let input = AdviceInput {
        wifi: v.wifi,
        // Поки стан виправлень не прочитано — пунктів про них немає.
        fixes: f.slow.map_or(FixState { power_ok: true, sleep_ok: true }, |s| s.fixes),
        switched_to: switched_to.clone(),
        phone_drops,
        band_5_available: !denied && f.slow.is_some_and(|s| wifi.as_ref().is_some_and(|w| band_5(w, &s.visible))),
        link_warning: f.slow.is_some_and(|s| s.adapters.iter().any(|a| a.up && netinfo::link_warning(a))),
        wired: f.slow.and_then(Slow::route_adapter).is_some_and(|a| a.kind != AdapterKind::Wifi),
    };
    v.chips = advice::chips(&input)
        .into_iter()
        .map(|c| NetChip {
            title: i18n::tv(c.key, &[("name", &c.name)]).into(),
            level: "warn".into(),
            card: c.card.into(),
        })
        .collect();

    // Журнал.
    let shown = if f.journal_all { f.journal.len() } else { JOURNAL_SHOWN };
    v.journal = f.journal.iter().take(shown).map(|o| journal_row(o, f.now, f.offset)).collect();
    v.journal_note = if f.journal.is_empty() { i18n::t("net.journal.empty") } else { String::new() };
    v.journal_more = if f.journal.len() <= JOURNAL_SHOWN {
        String::new()
    } else if f.journal_all {
        i18n::t("net.journal.less")
    } else {
        i18n::tv("net.journal.all", &[("n", &f.journal.len().to_string())])
    };

    // Пінг.
    let route = f.slow.and_then(Slow::route_adapter);
    v.ping_note = if !f.watching {
        i18n::t("net.ping.off")
    } else if connection.is_empty() && f.slow.is_some() {
        i18n::t("net.ping.no_connection")
    } else {
        String::new()
    };
    let (gateway, internet) = ping_values(live);
    // «Зараз»: `None` — не мірялося (ще немає кроків або шлюз пропущено).
    let gateway_now = live.history.last().filter(|s| s.1 != Probe::Skipped).map(|_| live.gateway);
    v.gateway = ping_view(&gateway, gateway_now);
    v.gateway.title = match route.and_then(|a| a.gateway) {
        Some(addr) => {
            i18n::tv(if on_wifi { "net.ping.gateway_at" } else { "net.ping.router_at" }, &[("addr", &addr.to_string())])
        }
        None => i18n::t(if on_wifi { "net.ping.gateway" } else { "net.ping.router" }),
    };
    let no_gateway = (!live.history.is_empty() && gateway.is_empty()) || route.is_some_and(|a| a.gateway.is_none());
    if live.gateway_skipped {
        v.gateway.note = i18n::t("net.ping.skipped");
    } else if no_gateway {
        v.gateway.note = i18n::t("net.ping.no_gateway");
    }
    v.internet = ping_view(&internet, live.history.last().map(|_| live.internet));
    v.internet.title = i18n::t("net.ping.internet");

    // Швидкість.
    (v.down, v.up) = match f.speed {
        Some((rx, tx)) => (format!("↓ {}", speed(rx)), format!("↑ {}", speed(tx))),
        None => ("—".into(), "—".into()),
    };

    let Some(slow) = f.slow else { return v };
    v.adapters = adapter_rows(slow);

    // Wi-Fi: виправлення, інші мережі, поради для телефона — лише з Wi-Fi-адаптером.
    let Some(wifi) = wifi.as_ref() else { return v };
    let status = |id: &str, restart: bool| -> (String, &'static str) {
        if f.busy == Some(id) {
            let key = if restart { "net.fix.working_restart" } else { "net.fix.working" };
            return (i18n::t(key), "neutral");
        }
        f.statuses
            .iter()
            .find(|(row, _, _)| row == id)
            .map_or((String::new(), ""), |(_, text, tone)| (text.clone(), tone_name(*tone)))
    };
    if denied {
        v.fixes.push(NetRow {
            id: LOCATION.into(),
            button: i18n::t("net.location.open").into(),
            ..info_row("warn", i18n::t("net.location.title"), i18n::t("net.location.text"))
        });
    }
    if input.band_5_available {
        v.fixes.push(info_row("warn", i18n::t("net.band.title"), i18n::tv("net.band.text", &[("name", &wifi.ssid)])));
    }
    let power_saved = slow.backup.power.is_some();
    v.fixes.push(fix_row(FixRow {
        id: "power",
        ok: slow.fixes.power_ok,
        title: "net.fix.power.title",
        ok_text: "net.fix.power.ok",
        text: i18n::t("net.fix.power.text"),
        apply: "net.fix.power.apply",
        undo: power_saved,
        status: status("power", false),
    }));
    let sleep_saved = slow.backup.pnp.iter().any(|(guid, _)| guid.eq_ignore_ascii_case(&wifi.guid));
    let mut sleep_text = i18n::t("net.fix.sleep.text");
    if !slow.fixes.sleep_ok || sleep_saved {
        sleep_text = format!("{sleep_text}\n{}", i18n::t("net.fix.sleep.warning"));
    }
    v.fixes.push(fix_row(FixRow {
        id: "sleep",
        ok: slow.fixes.sleep_ok,
        title: "net.fix.sleep.title",
        ok_text: "net.fix.sleep.ok",
        text: sleep_text,
        apply: "net.fix.sleep.apply",
        undo: sleep_saved,
        status: status("sleep", true),
    }));

    for name in &switched_to {
        let id = format!("profile:{name}");
        let saved = slow.backup.profiles.iter().any(|(p, _)| p == name);
        let profile = slow.profiles.iter().find(|p| p.name == *name);
        let (level, text, button) = match profile {
            None => ("info", i18n::t("net.other.gone"), ""),
            Some(p) if p.auto => ("warn", i18n::t("net.other.auto"), "net.other.apply"),
            Some(_) if saved => ("ok", i18n::t("net.other.off_by_opti"), ""),
            Some(_) => ("ok", i18n::t("net.other.off"), ""),
        };
        let (status, tone) = status(&id, false);
        v.networks.push(NetRow {
            level: level.into(),
            title: name.clone().into(),
            text: text.into(),
            button: if button.is_empty() { String::new() } else { i18n::t(button) }.into(),
            undo: if saved && profile.is_some() { i18n::t("net.other.undo") } else { String::new() }.into(),
            status: status.into(),
            tone: tone.into(),
            id: id.into(),
        });
    }

    if advice::phone_tips(&input) {
        v.tips = vec![
            info_row("info", i18n::t("net.phone.iphone"), i18n::t("net.phone.iphone_text")),
            info_row("info", i18n::t("net.phone.android"), i18n::t("net.phone.android_text")),
        ];
        v.tips_note = i18n::tv("net.phone.note", &[("n", &phone_drops.to_string())]);
    }
    v
}

/// Підключення з повільних даних: SSID, якщо маршрут іде через підключений Wi-Fi, інакше назва адаптера.
fn slow_connection(slow: &Slow) -> String {
    match (slow.route_adapter(), &slow.wifi) {
        // Без дозволу на розташування SSID немає — тоді назва адаптера, а не «немає підключення».
        (Some(a), Some(w)) if w.connected && !w.ssid.is_empty() && w.guid.eq_ignore_ascii_case(&a.guid) => {
            w.ssid.clone()
        }
        (Some(a), _) => a.name.clone(),
        (None, _) => String::new(),
    }
}

/// «Wi-Fi «iPhone» · сигнал 78 % · 2,4 ГГц», «Підключення «Ethernet»» або «Немає підключення».
fn connection_text(connection: &str, wifi: Option<&Wifi>) -> String {
    if connection.is_empty() {
        return i18n::t("net.conn.none");
    }
    match wifi.filter(|w| w.connected && w.ssid == connection) {
        Some(w) => {
            let mut text = i18n::tv("net.conn.wifi", &[("name", &w.ssid), ("signal", &w.signal.to_string())]);
            if w.mhz > 0 {
                text.push_str(" · ");
                text.push_str(&i18n::t(match wlan::band(w.mhz) {
                    6 => "net.band.6",
                    5 => "net.band.5",
                    _ => "net.band.2",
                }));
            }
            text
        }
        None => i18n::tv("net.conn.wired", &[("name", connection)]),
    }
}

/// Рішення 7 плану: та сама мережа видна на ≥ 5000 МГц із сигналом від 60 %, а підключено на < 3000 МГц.
fn band_5(wifi: &Wifi, visible: &[Bss]) -> bool {
    wifi.connected
        && wifi.mhz > 0
        && wifi.mhz < 3000
        && visible.iter().any(|b| b.ssid == wifi.ssid && b.mhz >= 5000 && b.signal >= 60)
}

fn kind_text(kind: Kind) -> String {
    i18n::t(match kind {
        Kind::WifiDropped => "net.kind.wifi",
        Kind::GatewaySilent => "net.kind.gateway",
        Kind::NoInternet => "net.kind.internet",
        Kind::OwnRestart => "net.kind.own",
    })
}

fn kind_level(kind: Kind) -> &'static str {
    match kind {
        Kind::WifiDropped => "bad",
        Kind::GatewaySilent | Kind::NoInternet => "warn",
        Kind::OwnRestart => "info",
    }
}

fn tone_name(tone: Tone) -> &'static str {
    match tone {
        Tone::Ok => "ok",
        Tone::Bad => "bad",
        Tone::Neutral => "neutral",
    }
}

/// Тривалість із секундами: «12 с», «3 хв 5 с», «1 год 2 хв».
fn span(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let (hour, minute, second) = (i18n::t("unit.hour"), i18n::t("unit.minute"), i18n::t("net.unit.sec"));
    match (h, m, s) {
        (0, 0, s) => format!("{s} {second}"),
        (0, m, 0) => format!("{m} {minute}"),
        (0, m, s) => format!("{m} {minute} {s} {second}"),
        (h, m, _) => format!("{h} {hour} {m} {minute}"),
    }
}

/// Коли почався обрив за місцевим часом: «сьогодні 14:32», «учора 23:10», «16.11 09:05».
fn when(start: i64, now: i64, offset: i32) -> String {
    let local = |t: i64| t + i64::from(offset);
    let (day, secs) = (local(start).div_euclid(DAY), local(start).rem_euclid(DAY));
    let time = format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60);
    match local(now).div_euclid(DAY) - day {
        0 => i18n::tv("net.when.today", &[("time", &time)]),
        1 => i18n::tv("net.when.yesterday", &[("time", &time)]),
        _ => {
            let (_, month, date) = civil(day);
            format!("{date:02}.{month:02} {time}")
        }
    }
}

/// День від 1970-01-01 → (рік, місяць, число). Алгоритм Говарда Гіннанта (`civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, date)
}

fn journal_row(o: &Outage, now: i64, offset: i32) -> NetRow {
    // Обрив на кабелі — лише роутер; старий запис (`None`) — без певності, що це телефон.
    let kind = match (o.kind, o.wifi) {
        (Kind::GatewaySilent, Some(false)) => i18n::t("net.kind.router"),
        (kind, _) => kind_text(kind),
    };
    let title = if o.network.is_empty() { kind } else { format!("{kind} · {}", o.network) };
    let mut lines = vec![format!("{} · {}", when(o.start, now, offset), span(i64::from(o.secs)))];
    let hint = match (o.kind, o.wifi) {
        (Kind::GatewaySilent, Some(false)) => Some("net.kind.gateway_hint_cable"),
        (Kind::GatewaySilent, _) => Some("net.kind.gateway_hint"),
        (Kind::NoInternet, Some(true)) => Some("net.kind.internet_hint"),
        (Kind::NoInternet, Some(false)) => Some("net.kind.internet_hint_cable"),
        (Kind::NoInternet, None) => Some("net.kind.internet_hint_any"),
        (Kind::OwnRestart, _) => Some("net.kind.own_hint"),
        (Kind::WifiDropped, _) => None,
    };
    lines.extend(hint.map(i18n::t));
    // Відомий код — власний текст; інша причина від Windows — як є, мовою Windows. Перехід на
    // іншу мережу з її назвою скаже наступний рядок.
    let switch_named = o.code == Some(3) && o.next.is_some();
    if let Some(reason) = reason_text(o.code, o.reason.as_deref()).filter(|_| !switch_named) {
        lines.push(reason);
    }
    if let Some(next) = &o.next {
        lines.push(i18n::tv("net.entry.next", &[("name", next)]));
    }
    match o.reconnected {
        Some(By::Opti) => lines.push(i18n::t("net.entry.by_opti")),
        Some(By::Windows) => lines.push(i18n::t("net.entry.by_windows")),
        None => {}
    }
    info_row(kind_level(o.kind), title, lines.join("\n"))
}

/// `now`: `None` — не мірялося, `Some(None)` — втрата.
fn ping_view(values: &[Option<u32>], now: Option<Option<u32>>) -> PingView {
    let stats = ping_summary(values);
    let dash = || "—".to_string();
    PingView {
        now: match now {
            Some(Some(ms)) => ms_text(ms),
            Some(None) => i18n::t("net.ping.lost"),
            None => dash(),
        },
        median: stats.as_ref().and_then(|s| s.median).map_or_else(dash, ms_text),
        loss: stats.as_ref().map_or_else(dash, |s| format!("{} %", s.loss)),
        loss_level: match stats.map_or(0, |s| s.loss) {
            l if l >= LOSS_BAD => "bad",
            l if l >= LOSS_WARN => "warn",
            _ => "ok",
        },
        ..PingView::default()
    }
}

/// Чи показувати адаптер у «Адаптерах»: підключений — завжди, вимкнений — лише Ethernet і справжній
/// Wi-Fi-інтерфейс (`wlan` — GUID-и з `wlan::interfaces`). Віртуальні Wi-Fi Direct є на кожному
/// ноутбуці й читалися б як мертвий другий адаптер.
fn listed(a: &Adapter, wlan: &[String]) -> bool {
    match a.kind {
        _ if a.up => true,
        AdapterKind::Ethernet => true,
        AdapterKind::Wifi => wlan.iter().any(|guid| guid.eq_ignore_ascii_case(&a.guid)),
        AdapterKind::Other => false,
    }
}

fn adapter_rows(slow: &Slow) -> Vec<NetRow> {
    let mut list: Vec<&Adapter> = slow.adapters.iter().filter(|a| listed(a, &slow.wlan)).collect();
    // Основне підключення — першим, далі підключені.
    list.sort_by_key(|a| (Some(a.index) != slow.route, !a.up));
    list.into_iter()
        .map(|a| {
            let main = Some(a.index) == slow.route;
            let warning = a.up && netinfo::link_warning(a);
            let kind = i18n::t(match a.kind {
                AdapterKind::Wifi => "net.adapter.wifi",
                AdapterKind::Ethernet => "net.adapter.ethernet",
                AdapterKind::Other => "net.adapter.other",
            });
            let link = a.link_mbps.filter(|_| a.up).map(|mbps| speed(mbps as f64 * 125_000.0));
            let mut lines = vec![[Some(a.description.clone()), Some(kind), link]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")];
            if a.up {
                let ips = a.ipv4.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(", ");
                let mut line = if ips.is_empty() { String::new() } else { i18n::tv("net.adapter.ip", &[("ip", &ips)]) };
                if let Some(gateway) = a.gateway {
                    if !line.is_empty() {
                        line.push_str(" · ");
                    }
                    line.push_str(&i18n::tv("net.adapter.gateway", &[("ip", &gateway.to_string())]));
                }
                lines.push(line);
                if !a.dns.is_empty() {
                    let list = a.dns.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(", ");
                    let key = if a.dns_manual { "net.adapter.dns_manual" } else { "net.adapter.dns_auto" };
                    lines.push(i18n::tv(key, &[("list", &list)]));
                }
            } else {
                lines.push(i18n::t("net.adapter.down"));
            }
            if warning {
                lines.push(i18n::t("net.adapter.cable"));
            }
            lines.retain(|l| !l.is_empty());
            let title = if main { format!("{} · {}", a.name, i18n::t("net.adapter.main")) } else { a.name.clone() };
            let level = if warning {
                "warn"
            } else if a.up {
                "ok"
            } else {
                "unknown"
            };
            info_row(level, title, lines.join("\n"))
        })
        .collect()
}

/// Рядок без кнопок.
fn info_row(level: &str, title: String, text: String) -> NetRow {
    NetRow { level: level.into(), title: title.into(), text: text.into(), ..NetRow::default() }
}

/// Виправлення Wi-Fi: діє — зелене без кнопки, не діє — жовте з кнопкою; є копія — «Повернути як було».
struct FixRow {
    id: &'static str,
    ok: bool,
    title: &'static str,
    ok_text: &'static str,
    text: String,
    apply: &'static str,
    undo: bool,
    status: (String, &'static str),
}

fn fix_row(r: FixRow) -> NetRow {
    let text = if r.ok && !r.undo {
        i18n::t(r.ok_text)
    } else if r.ok {
        // Діє, і зробила це Opti: «Повернути» перезапустить адаптер так само — попередження лишається.
        format!("{}{}", i18n::t(r.ok_text), r.text.split_once('\n').map_or(String::new(), |(_, w)| format!("\n{w}")))
    } else {
        r.text
    };
    NetRow {
        id: r.id.into(),
        level: if r.ok { "ok" } else { "warn" }.into(),
        title: i18n::t(r.title).into(),
        text: text.into(),
        button: if r.ok { String::new() } else { i18n::t(r.apply) }.into(),
        undo: if r.undo { i18n::t("net.fix.undo") } else { String::new() }.into(),
        status: r.status.0.into(),
        tone: r.status.1.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_close_together_share_one_fill() {
        let pending = Cell::new(false);
        // Перший запит запускає таймер, решта до його спрацювання — ні.
        assert!(request_fill(&pending));
        assert!(!request_fill(&pending));
        assert!(!request_fill(&pending));
        // Після заповнення знову можна просити.
        pending.set(false);
        assert!(request_fill(&pending));
    }

    fn adapter(index: u32, kind: AdapterKind, gateway: Option<Ipv4Addr>) -> Adapter {
        Adapter {
            index,
            guid: format!("{{A-{index}}}"),
            name: format!("Adapter {index}"),
            description: "Test".into(),
            kind,
            up: true,
            link_mbps: Some(144),
            ipv4: vec![Ipv4Addr::new(172, 20, 10, 3)],
            gateway,
            dns: vec![],
            dns_manual: false,
        }
    }

    fn wifi() -> Wifi {
        Wifi {
            guid: "{A-1}".into(),
            ssid: "iPhone".into(),
            profile: "iPhone".into(),
            signal: 70,
            mhz: 2437,
            connected: true,
            radio_on: true,
            denied: false,
        }
    }

    fn live() -> Live {
        Live {
            connection: "iPhone".into(),
            gateway: Some(5),
            internet: Some(40),
            current: None,
            history: vec![(1000, Probe::Reply(5), Some(40))],
            gateway_skipped: false,
        }
    }

    /// Виправлення не діють, Wi-Fi-адаптер у повільних даних — той самий, що в `live`.
    fn slow(wifi: Option<Wifi>) -> Slow {
        Slow {
            wifi,
            route: Some(1),
            adapters: vec![adapter(1, AdapterKind::Wifi, Some(Ipv4Addr::new(172, 20, 10, 1)))],
            fixes: FixState { power_ok: false, sleep_ok: false },
            ..Slow::default()
        }
    }

    fn view_of(live: &Live, slow: &Slow, journal: &[Outage]) -> View {
        view(&Facts {
            live,
            slow: Some(slow),
            journal,
            now: 2000,
            offset: 0,
            watching: true,
            speed: None,
            busy: None,
            statuses: &[],
            journal_all: false,
        })
    }

    #[test]
    fn view_without_wifi_hides_wifi_cards() {
        let with = view_of(&live(), &slow(Some(wifi())), &[]);
        assert!(with.wifi);
        assert_eq!(with.fixes.len(), 2);
        let without = view_of(&live(), &slow(None), &[]);
        assert!(!without.wifi);
        assert!(without.fixes.is_empty());
        assert!(without.networks.is_empty() && without.tips.is_empty());
        // Пунктів про виправлення Wi-Fi теж немає, хоч вони «не діють».
        assert!(without.chips.is_empty());
    }

    #[test]
    fn wifi_direct_virtual_adapters_are_hidden() {
        let wlan = vec!["{A-1}".to_string()];
        let down = |a: Adapter| Adapter { up: false, ..a };
        // Справжній Wi-Fi-інтерфейс видно й вимкненим.
        assert!(listed(&down(adapter(1, AdapterKind::Wifi, None)), &wlan));
        assert!(listed(&down(Adapter { guid: "{a-1}".into(), ..adapter(1, AdapterKind::Wifi, None) }), &wlan));
        // «Microsoft Wi-Fi Direct Virtual Adapter» — Wi-Fi за типом, але не WLAN-інтерфейс: лише підключений.
        assert!(!listed(&down(adapter(2, AdapterKind::Wifi, None)), &wlan));
        assert!(listed(&adapter(2, AdapterKind::Wifi, None), &wlan));
        // Решта — як і раніше: Ethernet завжди, «Інше» — лише підключене.
        assert!(listed(&down(adapter(3, AdapterKind::Ethernet, None)), &wlan));
        assert!(!listed(&down(adapter(4, AdapterKind::Other, None)), &wlan));
        assert!(listed(&adapter(4, AdapterKind::Other, None), &wlan));
    }

    #[test]
    fn ping_summary_uses_median_and_loss() {
        assert_eq!(ping_summary(&[Some(10), Some(20), None, Some(30)]), Some(PingStats { median: Some(20), loss: 25 }));
        assert_eq!(ping_summary(&[Some(10), Some(21)]), Some(PingStats { median: Some(16), loss: 0 }));
        assert_eq!(ping_summary(&[None, None]), Some(PingStats { median: None, loss: 100 }));
        assert_eq!(ping_summary(&[]), None);
    }

    #[test]
    fn skipped_gateway_steps_are_not_losses() {
        let mut l = live();
        l.history = vec![(1, Probe::Skipped, Some(40)), (3, Probe::Lost, None), (5, Probe::Reply(6), Some(41))];
        let (gateway, internet) = ping_values(&l);
        assert_eq!(gateway, vec![None, Some(6)]);
        assert_eq!(internet, vec![Some(40), None, Some(41)]);
    }

    #[test]
    fn gateway_note_tells_skipped_from_missing() {
        let mut l = live();
        l.gateway_skipped = true;
        assert_eq!(view_of(&l, &slow(None), &[]).gateway.note, i18n::t("net.ping.skipped"));
        let mut no_gateway = slow(None);
        no_gateway.adapters[0].gateway = None;
        assert_eq!(view_of(&live(), &no_gateway, &[]).gateway.note, i18n::t("net.ping.no_gateway"));
        assert_eq!(view_of(&live(), &slow(None), &[]).gateway.note, "");
    }

    #[test]
    fn band_5_follows_ruling_7() {
        let bss = |mhz, signal| Bss { ssid: "iPhone".into(), mhz, signal };
        assert!(band_5(&wifi(), &[bss(5180, 60)]));
        assert!(!band_5(&wifi(), &[bss(5180, 59)]));
        assert!(!band_5(&wifi(), &[Bss { ssid: "Home".into(), mhz: 5180, signal: 90 }]));
        assert!(!band_5(&Wifi { mhz: 5180, ..wifi() }, &[bss(5745, 90)]));
    }

    #[test]
    fn when_uses_local_days() {
        let now = 20_000 * DAY + 10 * 3600;
        // UTC+2: 23:30 UTC учора — це 01:30 сьогодні.
        assert_eq!(when(20_000 * DAY - 1800, now, 7200), i18n::tv("net.when.today", &[("time", "01:30")]));
        assert_eq!(when(20_000 * DAY - 1800, now, 0), i18n::tv("net.when.yesterday", &[("time", "23:30")]));
        // 20 000-й день від 1970-01-01 — 4 жовтня 2024 р.; за три дні до нього — 1 жовтня.
        assert_eq!(civil(20_000), (2024, 10, 4));
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        assert_eq!(when(19_997 * DAY + 9 * 3600 + 5 * 60, now, 0), "01.10 09:05");
    }

    #[test]
    fn span_keeps_seconds_for_short_drops() {
        let (s, m, h) = (i18n::t("net.unit.sec"), i18n::t("unit.minute"), i18n::t("unit.hour"));
        assert_eq!(span(12), format!("12 {s}"));
        assert_eq!(span(185), format!("3 {m} 5 {s}"));
        assert_eq!(span(120), format!("2 {m}"));
        assert_eq!(span(3725), format!("1 {h} 2 {m}"));
    }

    #[test]
    fn restart_window_covers_uac_and_ends_with_the_outcome() {
        let uac = Duration::from_millis(u64::from(netfix::ELEVATED_TIMEOUT_MS));
        assert_eq!(restart_window(None), uac + RESTART_WINDOW);
        assert_eq!(restart_window(Some(Outcome::Done)), RESTART_WINDOW);
        assert_eq!(restart_window(Some(Outcome::Cancelled)), Duration::ZERO);
        assert_eq!(restart_window(Some(Outcome::Failed(5))), Duration::ZERO);
    }

    #[test]
    fn broken_backup_has_its_own_status() {
        let (text, tone) = outcome_status(Outcome::BackupBroken);
        assert_eq!((text.as_str(), tone), (i18n::t("net.fix.backup_broken").as_str(), Tone::Bad));
        assert_ne!(text, "net.fix.backup_broken", "ключ є в словнику");
        // Нічого не запускалося — і адаптер ніхто не перезапускав.
        assert_eq!(restart_window(Some(Outcome::BackupBroken)), Duration::ZERO);
        // Зайнятий файл — окремий текст: він нікуди не «відкладений».
        let (locked, tone) = outcome_status(Outcome::BackupLocked);
        assert_eq!(tone, Tone::Bad);
        assert_ne!(locked, "net.fix.backup_locked", "ключ є в словнику");
        assert_ne!(locked, text);
        assert_eq!(restart_window(Some(Outcome::BackupLocked)), Duration::ZERO);
    }

    #[test]
    fn location_denied_explains_and_hides_wifi_details() {
        // Windows 11 24H2+ без дозволу на розташування: підключено, а ні SSID, ні частоти, ні сусідів.
        let denied = Wifi { ssid: String::new(), profile: String::new(), signal: 0, mhz: 0, denied: true, ..wifi() };
        let mut s = slow(Some(denied));
        s.visible = vec![Bss { ssid: "iPhone".into(), mhz: 5180, signal: 90 }];
        s.profiles = vec![Profile { name: "Home".into(), auto: true, all_users: true }];
        let switched = Outage {
            start: 1990,
            secs: 5,
            kind: Kind::WifiDropped,
            network: "iPhone".into(),
            next: Some("Home".into()),
            reason: None,
            code: Some(3),
            reconnected: None,
            wifi: Some(true),
        };
        let l = Live { connection: "Adapter 1".into(), ..live() };
        let v = view_of(&l, &s, &[switched]);
        // Перший рядок картки Wi-Fi — чому подробиць немає, з кнопкою до налаштувань розташування.
        let first = &v.fixes[0];
        assert_eq!((first.id.as_str(), first.title.as_str()), (LOCATION, i18n::t("net.location.title").as_str()));
        assert_eq!(first.button, i18n::t("net.location.open"));
        // Решта виправлень лишається, а «Є 5 ГГц» та «Інші мережі» — ні.
        assert_eq!(v.fixes.len(), 3, "{:?}", v.fixes);
        assert!(v.networks.is_empty());
        let keys: Vec<String> = v.chips.iter().map(|c| c.card.to_string()).collect();
        assert!(!keys.contains(&"networks".to_string()), "{keys:?}");
        assert!(v.chips.iter().all(|c| !c.title.contains("5")), "{:?}", v.chips);
        // Не «Немає підключення»: адаптер підключений, хоч назви мережі Windows не дала.
        assert_ne!(v.connection, i18n::t("net.conn.none"));
        assert_ne!(v.now_level, "bad");
        assert_eq!(slow_connection(&s), "Adapter 1");
        // З дозволом — як і раніше, без рядка про розташування.
        let v = view_of(&live(), &slow(Some(wifi())), &[]);
        assert!(v.fixes.iter().all(|r| r.id != LOCATION));
    }

    #[test]
    fn known_reason_codes_use_own_text() {
        let russian = "Сеть отключена драйвером.";
        let outage = |code, reason: &str| Outage {
            start: 1990,
            secs: 5,
            kind: Kind::WifiDropped,
            network: "iPhone".into(),
            next: None,
            reason: Some(reason.into()),
            code: Some(code),
            reconnected: None,
            wifi: Some(true),
        };
        let row = journal_row(&outage(0, russian), 2000, 0);
        assert!(row.text.contains(&i18n::t("net.reason.0")), "{}", row.text);
        assert!(!row.text.contains(russian));
        assert!(journal_row(&outage(3, "x"), 2000, 0).text.contains(&i18n::t("net.reason.3")));
        // Перехід із відомою назвою мережі — один рядок про нього, а не два однакові за змістом.
        let switched = journal_row(&Outage { next: Some("Home".into()), ..outage(3, "x") }, 2000, 0);
        assert!(!switched.text.contains(&i18n::t("net.reason.3")), "{}", switched.text);
        assert!(switched.text.contains(&i18n::tv("net.entry.next", &[("name", "Home")])), "{}", switched.text);
        // Інший код — текст Windows як є.
        assert!(journal_row(&outage(7, "Інша причина"), 2000, 0).text.contains("Інша причина"));
        let journal = [outage(0, russian), outage(0, "The network is disconnected by the driver.")];
        let v = view_of(&live(), &slow(Some(wifi())), &journal);
        assert!(v.week.contains(&i18n::t("net.reason.0")), "{}", v.week);
    }

    #[test]
    fn cable_hints_do_not_mention_phone() {
        let v = sample_view(include_str!("../../../docs/screenshots/net-sample-cable.json"));
        let phone = |text: &str| {
            let lower = text.to_lowercase();
            lower.contains("телефон") || lower.contains("мобільн")
        };
        assert!(!phone(&v.now), "{}", v.now);
        assert!(!phone(&v.gateway.title), "{}", v.gateway.title);
        assert!(v.now.contains(&i18n::t("net.now.hint_router")), "{}", v.now);
        // Записи журналу знають, що обрив був на кабелі: ні слова про телефон.
        assert!(v.journal.iter().all(|r| !phone(&r.title) && !phone(&r.text)), "{:?}", v.journal);
        // З Wi-Fi — як і раніше, «телефон чи роутер».
        let v = sample_view(include_str!("../../../docs/screenshots/net-sample.json"));
        assert!(phone(&v.gateway.title), "{}", v.gateway.title);
    }

    #[test]
    fn journal_rows_follow_wifi_or_cable() {
        let phone = |text: &str| {
            let lower = text.to_lowercase();
            lower.contains("телефон")
                || lower.contains("мобільн")
                || lower.contains("phone")
                || lower.contains("mobile")
        };
        let row = |kind, wifi| {
            let o = Outage {
                start: 1990,
                secs: 5,
                kind,
                network: "Home".into(),
                next: None,
                reason: None,
                code: None,
                reconnected: None,
                wifi,
            };
            let r = journal_row(&o, 2000, 0);
            format!("{}\n{}", r.title, r.text)
        };
        for kind in [Kind::GatewaySilent, Kind::NoInternet] {
            // Кабель — ні слова про телефон і мобільний зв'язок.
            assert!(!phone(&row(kind, Some(false))), "{}", row(kind, Some(false)));
            // Старий запис — нейтрально: про мобільний зв'язок не стверджує.
            assert!(!row(kind, None).to_lowercase().contains("мобільн"), "{}", row(kind, None));
        }
        // Wi-Fi — як і раніше.
        assert!(row(Kind::GatewaySilent, Some(true)).contains(&i18n::t("net.kind.gateway_hint")));
        assert!(row(Kind::NoInternet, Some(true)).contains(&i18n::t("net.kind.internet_hint")));
        assert!(row(Kind::GatewaySilent, Some(false)).starts_with(&i18n::t("net.kind.router")));
    }

    fn sample_view(text: &str) -> View {
        let sample: Sample = serde_json::from_str(text).expect("зразок читається");
        let now = 20_000 * DAY + 12 * 3600;
        let (slow, live, journal) = from_sample(sample, now);
        view(&Facts {
            live: &live,
            slow: Some(&slow),
            journal: &journal,
            now,
            offset: 0,
            watching: true,
            speed: None,
            busy: None,
            statuses: &[],
            journal_all: false,
        })
    }

    #[test]
    fn samples_for_screenshots_parse() {
        let v = sample_view(include_str!("../../../docs/screenshots/net-sample.json"));
        assert!(v.wifi);
        let cards: Vec<String> = v.chips.iter().map(|c| c.card.to_string()).collect();
        assert_eq!(cards, ["fixes", "fixes", "networks", "phone", "fixes"]);
        assert_eq!(v.journal.len(), JOURNAL_SHOWN);
        assert!(!v.journal_more.is_empty());
        assert_eq!(v.networks.len(), 1);
        assert_eq!(v.tips.len(), 2);
        assert_eq!(v.fixes.len(), 3);

        let v = sample_view(include_str!("../../../docs/screenshots/net-sample-cable.json"));
        assert!(!v.wifi);
        assert!(v.fixes.is_empty() && v.networks.is_empty() && v.tips.is_empty());
        let cards: Vec<String> = v.chips.iter().map(|c| c.card.to_string()).collect();
        assert_eq!(cards, ["adapters"]);
        assert_eq!(v.gateway.note, i18n::t("net.ping.skipped"));
        assert_eq!(v.now_level, "warn");
    }

    #[test]
    fn dns_fix_id_maps_to_known_providers_and_undo() {
        assert_eq!(fix_of("dns:Quad9"), Some(Fix::Dns { provider: "Quad9".into() }));
        // Відкат — особливий випадок, а не провайдер із назвою «undo».
        assert_eq!(fix_of("dns:undo"), Some(Fix::Dns { provider: String::new() }));
        assert_eq!(fix_of("dns:Невідомий"), None);
    }

    #[test]
    fn clicks_are_routed_before_act() {
        assert_eq!(route("test:confirm", false), Route::TestStart);
        assert_eq!(route("test:confirm", true), Route::TestCancel);
        assert_eq!(route(LOCATION, false), Route::Location);
        assert_eq!(route("dns:undo", true), Route::Fix);
        assert_eq!(route("power", false), Route::Fix);
        // Рядок підтвердження не є виправленням.
        assert_eq!(fix_of("test:confirm"), None);
    }

    #[test]
    fn dns_acts_on_the_route_adapter_and_the_rest_on_wifi() {
        let mut wifi_adapter = adapter(1, AdapterKind::Wifi, None);
        wifi_adapter.guid = "{WIFI}".into();
        let mut cable = adapter(2, AdapterKind::Ethernet, Some(Ipv4Addr::new(10, 0, 0, 1)));
        cable.guid = "{CABLE}".into();
        let slow = Slow {
            wifi: Some(Wifi { guid: "{WIFI}".into(), ..wifi() }),
            route: Some(2),
            adapters: vec![wifi_adapter, cable],
            ..Slow::default()
        };
        assert_eq!(adapter_for(&Fix::Dns { provider: "Quad9".into() }, &slow).as_deref(), Some("{CABLE}"));
        assert_eq!(adapter_for(&Fix::Power, &slow).as_deref(), Some("{WIFI}"));
        assert_eq!(adapter_for(&Fix::Dns { provider: String::new() }, &Slow::default()), None);
    }
}
