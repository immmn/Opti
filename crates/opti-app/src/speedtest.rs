//! Тест швидкості на вкладці «Мережа»: фоновий потік `opti-net-speed` проводить три фази
//! (спокій → завантаження → віддача), у кожній раз на 100 мс пінгує `1.1.1.1`.
//!
//! Поки тест іде, сторож з'єднання мовчить (`netwatch::quiet`): під навантаженням пінг може
//! не вкластися в тайм-аут, і без цього в журналі з'явилося б хибне «Немає інтернету».
//! `stop` не чекає на потоки: стан одразу `Idle`, а потоки, що ще завершуються, бачать спільний
//! прапорець зупинки й нічого не пишуть (кожен запуск має своє покоління).

use crate::netwatch;
use opti_core::net::speedtest::{
    self as stats, Phase, PhaseRaw, Report, DOWN_PATH, HOST, METERED_CAP, PHASE_MS, PING_EVERY_MS, PING_TARGET,
    PING_TIMEOUT_MS, STREAMS, UP_CHUNK, UP_PATH, WARMUP_MS,
};
use opti_win::{http, netcost, netinfo};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Тиша сторожа на старті (з запасом на весь тест) і після кінця (хвіст відповідей).
const QUIET_START: Duration = Duration::from_secs(40);
/// Поновлення тиші на початку фази й на кожному кроці.
const QUIET_RENEW: Duration = Duration::from_secs(15);
const QUIET_END: Duration = Duration::from_secs(5);
/// Як часто потік фази дивиться на годинник.
const POLL: Duration = Duration::from_millis(2);
/// Як часто просити інтерфейс перемалюватися.
const REFRESH_EVERY: Duration = Duration::from_millis(250);
/// `ERROR_NOT_ENOUGH_MEMORY`: потік тесту не створився.
const NO_THREAD: u32 = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Idle,
    /// Лімітне з'єднання: чекає підтвердження.
    Confirm,
    Running {
        phase: Phase,
        elapsed_ms: u32,
        mbps: f64,
        ping: Option<u32>,
    },
    Done(Report),
    /// Код помилки `GetLastError` або HTTP-статус.
    Failed(u32),
}

struct Slot {
    /// Номер запуску: потік, чий номер застарів, більше нічого не пише.
    generation: u64,
    state: State,
    stop: Option<Arc<AtomicBool>>,
    /// З'єднання гілок цього запуску: `stop` рве їх, не чекаючи тайм-ауту читання.
    aborters: Option<Arc<Aborters>>,
    /// Запуск уже просили, але потік ще не поставив `Running`/`Confirm` (іде питання про лімітне
    /// з'єднання): повторний клік у цей проміжок нічого не робить.
    starting: bool,
}

static SLOT: Mutex<Slot> =
    Mutex::new(Slot { generation: 0, state: State::Idle, stop: None, aborters: None, starting: false });

/// Переривачі з'єднань гілок одного запуску.
#[derive(Default)]
struct Aborters(Mutex<AbortersInner>);

#[derive(Default)]
struct AbortersInner {
    stopped: bool,
    next: u64,
    live: Vec<(u64, http::Aborter)>,
}

/// Клієнт у реєстрі; при знищенні вилучається, щоб реєстр не ріс і не тримав мертвих клієнтів.
struct Registered<'a> {
    aborters: &'a Aborters,
    id: u64,
}

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        self.aborters.0.lock().unwrap_or_else(|e| e.into_inner()).live.retain(|(id, _)| *id != self.id);
    }
}

impl Aborters {
    /// Бере клієнта під облік; якщо запуск уже зупинено — одразу рве його.
    fn add(&self, aborter: http::Aborter) -> Registered<'_> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let id = inner.next;
        inner.next += 1;
        if inner.stopped {
            aborter.abort();
        } else {
            inner.live.push((id, aborter));
        }
        Registered { aborters: self, id }
    }

    /// Рве всі з'єднання: гілки, що висіли на читанні, одразу повертають помилку.
    fn abort_all(&self) {
        let list = {
            let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
            inner.stopped = true;
            std::mem::take(&mut inner.live)
        };
        for (_, aborter) in list {
            aborter.abort();
        }
    }
}

/// Куди ходить тест: справжній сервер (у тестах — локальний).
#[derive(Clone, Copy)]
struct Target {
    host: &'static str,
    port: u16,
    secure: bool,
}

const SERVER: Target = Target { host: HOST, port: 443, secure: true };

fn slot() -> MutexGuard<'static, Slot> {
    SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Чи останній запуск бачив лімітне з'єднання (для поради за оцінкою).
static METERED: AtomicBool = AtomicBool::new(false);

pub fn metered() -> bool {
    METERED.load(Ordering::Relaxed)
}

/// Знімок стану.
pub fn state() -> State {
    slot().state.clone()
}

/// Запускає тест. Поки він іде, повторний виклик нічого не робить. На лімітному з'єднанні без
/// `confirmed` стан стає `Confirm`.
pub fn start(confirmed: bool) {
    let mut slot = slot();
    if matches!(slot.state, State::Running { .. }) || slot.starting {
        return;
    }
    slot.starting = true;
    slot.generation += 1;
    let generation = slot.generation;
    let stop = Arc::new(AtomicBool::new(false));
    let aborters = Arc::new(Aborters::default());
    slot.stop = Some(Arc::clone(&stop));
    slot.aborters = Some(Arc::clone(&aborters));
    // «Іде тест» стає станом лише після питання про лімітне з'єднання (див. `run`).
    let spawned = std::thread::Builder::new()
        .name("opti-net-speed".into())
        .spawn(move || run(generation, confirmed, &stop, &aborters));
    if spawned.is_err() {
        slot.state = State::Failed(NO_THREAD);
        slot.starting = false;
    }
    drop(slot);
    refresh();
}

/// Зупиняє тест: стан одразу `Idle`, частковий результат не показується. Потоки не чекаємо.
pub fn stop() {
    let (was_running, aborters) = {
        let mut slot = slot();
        slot.generation += 1;
        if let Some(stop) = slot.stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        let running = matches!(slot.state, State::Running { .. });
        slot.state = State::Idle;
        slot.starting = false;
        (running, slot.aborters.take())
    };
    if let Some(aborters) = aborters {
        aborters.abort_all();
    }
    if was_running {
        netwatch::quiet(QUIET_END);
    }
    refresh();
}

/// Відмова від лімітного підтвердження.
pub fn cancel_confirm() {
    let mut slot = slot();
    if slot.state == State::Confirm {
        slot.state = State::Idle;
    }
    drop(slot);
    refresh();
}

/// Пише стан, якщо запуск ще актуальний.
fn set(generation: u64, state: State) -> bool {
    let mut slot = slot();
    if slot.generation != generation {
        return false;
    }
    slot.state = state;
    slot.starting = false;
    true
}

fn refresh() {
    let _ = slint::invoke_from_event_loop(crate::ui::refresh_net);
}

/// Тиша сторожа від імені запуску: лише поки він актуальний (зупинений запуск її не чіпає).
fn quiet_for(generation: u64, for_: Duration) -> bool {
    let slot = slot();
    let current = slot.generation == generation;
    if current {
        netwatch::quiet(for_);
    }
    current
}

/// Знімає `starting` свого запуску, якщо потік завершився, так і не записавши стан (паніка).
struct StartingGuard(u64);

impl Drop for StartingGuard {
    fn drop(&mut self) {
        let mut slot = slot();
        if slot.generation == self.0 {
            slot.starting = false;
        }
    }
}

/// Потік тесту.
fn run(generation: u64, confirmed: bool, stop: &AtomicBool, aborters: &Aborters) {
    let _starting = StartingGuard(generation);
    let metered = netcost::metered();
    METERED.store(metered, Ordering::Relaxed);
    if metered && !confirmed {
        set(generation, State::Confirm);
        refresh();
        return;
    }
    if !set(generation, State::Running { phase: Phase::Idle, elapsed_ms: 0, mbps: 0.0, ping: None }) {
        return;
    }
    refresh();
    if !quiet_for(generation, QUIET_START) {
        return;
    }
    let cap = metered.then_some(METERED_CAP);
    let body = vec![0u8; UP_CHUNK];
    let state = match phases(generation, stop, cap, &body, aborters) {
        Ok(report) => State::Done(report),
        Err(code) => State::Failed(code),
    };
    // Застарілий (зупинений) запуск нічого не пише й тиші не продовжує: `stop` її вже виставив.
    if set(generation, state) {
        quiet_for(generation, QUIET_END);
    }
    refresh();
}

fn phases(
    generation: u64,
    stop: &AtomicBool,
    cap: Option<u64>,
    body: &[u8],
    aborters: &Aborters,
) -> Result<Report, u32> {
    let mut raws = Vec::with_capacity(3);
    let mut refreshed = Instant::now();
    for phase in [Phase::Idle, Phase::Down, Phase::Up] {
        quiet_for(generation, QUIET_RENEW);
        let started = Instant::now();
        let clock = || u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let on_tick = |elapsed_ms: u32, mbps: f64, ping: Option<u32>| {
            set(generation, State::Running { phase, elapsed_ms, mbps, ping });
            // Крок мережі може довго висіти на з'єднанні: тишу поновлюємо, поки тест живий.
            quiet_for(generation, QUIET_RENEW);
            if refreshed.elapsed() >= REFRESH_EVERY {
                refreshed = Instant::now();
                refresh();
            }
        };
        let cap = cap.filter(|_| phase != Phase::Idle);
        let raw = run_phase_with(
            phase,
            cap,
            stop,
            transfer(phase, body, SERVER, aborters, cap),
            || netinfo::ping(PING_TARGET, PING_TIMEOUT_MS),
            clock,
            on_tick,
        )?;
        if stop.load(Ordering::SeqCst) {
            return Err(0);
        }
        raws.push(raw);
    }
    Ok(stats::report(&raws[0], &raws[1], &raws[2]))
}

/// Справжній обмін однієї гілки: запити по колу до кінця фази.
fn transfer<'a>(
    phase: Phase,
    body: &'a [u8],
    target: Target,
    aborters: &'a Aborters,
    cap: Option<u64>,
) -> impl Fn(&AtomicU64, &AtomicBool) -> Result<(), u32> + Sync + 'a {
    move |bytes, stop| worker(phase, body, target, aborters, cap, bytes, stop)
}

/// Гілка: одне з'єднання на всю фазу (без нових рукостискань між запитами), до `stop` чи `cap`
/// спільного лічильника: кожна з `STREAMS` гілок може перебрати до одного буфера читання (64 КБ),
/// тож межа — `cap + STREAMS × 64 КБ`. З'єднання віддається `aborters`, щоб `stop` міг його розірвати.
fn worker(
    phase: Phase,
    body: &[u8],
    target: Target,
    aborters: &Aborters,
    cap: Option<u64>,
    bytes: &AtomicU64,
    stop: &AtomicBool,
) -> Result<(), u32> {
    if phase == Phase::Idle {
        return Ok(());
    }
    let client = http::Client::new(target.host, target.port, target.secure)?;
    // Клієнт, що завершився, вилучається з реєстру; `registered` оголошено після нього — знищується першим.
    let _registered = aborters.add(client.aborter());
    while !stop.load(Ordering::Relaxed) && !cap.is_some_and(|c| bytes.load(Ordering::Relaxed) >= c) {
        match phase {
            Phase::Idle => return Ok(()),
            Phase::Down => client.get(DOWN_PATH, bytes, stop, cap)?,
            Phase::Up => client.post(UP_PATH, body, bytes, stop, cap)?,
        }
    }
    Ok(())
}

/// Одна фаза. Пінг-цикл веде фазу: раз на `PING_EVERY_MS` за `clock` (мс від початку фази)
/// пінгує й записує заміри; пропущені слоти не надолужуються. Закінчується через `PHASE_MS`,
/// на `cap`, на `stop` або коли всі гілки `transfer` повернулися. Усі гілки з помилкою й жодного
/// байта — `Err(перший код)`.
#[cfg(test)]
fn run_phase(
    phase: Phase,
    cap: Option<u64>,
    stop: &AtomicBool,
    transfer: impl Fn(&AtomicU64, &AtomicBool) -> Result<(), u32> + Sync,
    ping: impl FnMut() -> Option<u32>,
    clock: impl Fn() -> u32,
) -> Result<PhaseRaw, u32> {
    run_phase_with(phase, cap, stop, transfer, ping, clock, |_, _, _| {})
}

/// [`run_phase`] із зворотним викликом `on_tick(мс, жива швидкість, остання відповідь)` після кожного пінгу.
fn run_phase_with(
    phase: Phase,
    cap: Option<u64>,
    stop: &AtomicBool,
    transfer: impl Fn(&AtomicU64, &AtomicBool) -> Result<(), u32> + Sync,
    mut ping: impl FnMut() -> Option<u32>,
    clock: impl Fn() -> u32,
    mut on_tick: impl FnMut(u32, f64, Option<u32>),
) -> Result<PhaseRaw, u32> {
    let streams = if phase == Phase::Idle { 0 } else { STREAMS };
    let bytes = AtomicU64::new(0);
    let halt = AtomicBool::new(false);
    let outcomes: Mutex<Vec<Result<(), u32>>> = Mutex::new(Vec::new());
    let finished = || outcomes.lock().unwrap_or_else(|e| e.into_inner()).len();
    let mut raw = PhaseRaw::default();
    let (mut next_ping, mut last) = (0, None);
    let mut samples: Vec<(u64, u64)> = Vec::new();
    std::thread::scope(|scope| {
        for _ in 0..streams {
            scope.spawn(|| {
                let outcome = transfer(&bytes, &halt);
                outcomes.lock().unwrap_or_else(|e| e.into_inner()).push(outcome);
            });
        }
        loop {
            let t = clock();
            // Спершу гілки, потім байти: гілка додає байти до того, як записати результат.
            let all_done = streams > 0 && finished() == streams;
            let total = bytes.load(Ordering::Relaxed);
            if raw.mark.is_none() && t >= WARMUP_MS {
                raw.mark = Some((t, total));
            }
            if t >= PHASE_MS || stop.load(Ordering::SeqCst) || cap.is_some_and(|c| total >= c) || all_done {
                raw.elapsed_ms = t;
                raw.bytes = total;
                break;
            }
            if t >= next_ping {
                let reply = ping();
                raw.pings.push((t, reply));
                last = reply.or(last);
                next_ping = (t / PING_EVERY_MS + 1) * PING_EVERY_MS;
                samples.push((u64::from(t), bytes.load(Ordering::Relaxed)));
                let rate = stats::live_rate(&samples, u64::from(t), u64::from(WARMUP_MS));
                on_tick(t, rate * 8.0 / 1e6, last);
            } else {
                std::thread::sleep(POLL);
            }
        }
        halt.store(true, Ordering::SeqCst);
    });
    let outcomes = outcomes.into_inner().unwrap_or_else(|e| e.into_inner());
    if raw.bytes == 0 && streams > 0 && outcomes.len() == streams {
        if let Some(code) = outcomes.iter().find_map(|o| o.as_ref().err().copied()) {
            if outcomes.iter().all(Result::is_err) {
                return Err(code);
            }
        }
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Годинник, що біжить у `SCALE` разів швидше за справжній: фаза в 10 с триває ~1 с.
    const SCALE: u128 = 10;

    fn fast_clock() -> impl Fn() -> u32 {
        let start = Instant::now();
        move || u32::try_from(start.elapsed().as_micros() * SCALE / 1000).unwrap_or(u32::MAX)
    }

    /// Гілка, що додає `step` байтів раз на `every_ms` справжніх мс, поки її не зупинять.
    fn feeder(step: u64, every_ms: u64) -> impl Fn(&AtomicU64, &AtomicBool) -> Result<(), u32> + Sync {
        move |bytes, stop| {
            while !stop.load(Ordering::SeqCst) {
                bytes.fetch_add(step, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(every_ms));
            }
            Ok(())
        }
    }

    #[test]
    fn idle_phase_has_no_transfer() {
        let called = AtomicBool::new(false);
        let transfer = |_: &AtomicU64, _: &AtomicBool| {
            called.store(true, Ordering::SeqCst);
            Ok(())
        };
        let stop = AtomicBool::new(false);
        let raw = run_phase(Phase::Idle, None, &stop, transfer, || Some(10), fast_clock()).expect("фаза");
        assert!(!called.load(Ordering::SeqCst));
        assert_eq!(raw.bytes, 0);
        let expected = (PHASE_MS / PING_EVERY_MS) as usize;
        assert!((expected / 2..=expected + 1).contains(&raw.pings.len()), "{}", raw.pings.len());
        assert!(raw.pings.iter().all(|(_, v)| *v == Some(10)));
        // Кожен слот — не більше одного заміру.
        let slots: std::collections::HashSet<_> = raw.pings.iter().map(|(t, _)| t / PING_EVERY_MS).collect();
        assert_eq!(slots.len(), raw.pings.len());
    }

    #[test]
    fn metered_cap_stops_phase() {
        let stop = AtomicBool::new(false);
        let cap = 100_000_000;
        let raw =
            run_phase(Phase::Down, Some(cap), &stop, feeder(10_000_000, 20), || Some(5), fast_clock()).expect("фаза");
        assert!(raw.bytes >= cap, "{}", raw.bytes);
        assert!(raw.bytes < cap + STREAMS as u64 * 10_000_000, "{}", raw.bytes);
        assert!(raw.elapsed_ms < PHASE_MS, "{}", raw.elapsed_ms);
    }

    #[test]
    fn stop_ends_phase_early() {
        let stop = AtomicBool::new(false);
        let base = fast_clock();
        let clock = || {
            let t = base();
            if t >= 300 {
                stop.store(true, Ordering::SeqCst);
            }
            t
        };
        let raw = run_phase(Phase::Up, None, &stop, feeder(1000, 5), || Some(5), clock).expect("фаза");
        assert!(raw.elapsed_ms >= 300 && raw.elapsed_ms < PHASE_MS, "{}", raw.elapsed_ms);
    }

    #[test]
    fn failed_transfer_is_an_error() {
        let stop = AtomicBool::new(false);
        let raw = run_phase(Phase::Down, None, &stop, |_, _| Err(12029), || Some(5), fast_clock());
        assert_eq!(raw, Err(12029));
    }

    #[test]
    fn partial_bytes_before_failure_are_kept() {
        let stop = AtomicBool::new(false);
        let transfer = |bytes: &AtomicU64, _: &AtomicBool| {
            bytes.fetch_add(1000, Ordering::SeqCst);
            Err(12030)
        };
        let raw = run_phase(Phase::Down, None, &stop, transfer, || Some(5), fast_clock()).expect("частково");
        assert_eq!(raw.bytes, 1000 * STREAMS as u64);
    }

    #[test]
    fn partial_bytes_survive_the_race() {
        for _ in 0..50 {
            let stop = AtomicBool::new(false);
            let transfer = |bytes: &AtomicU64, _: &AtomicBool| {
                bytes.fetch_add(1000, Ordering::SeqCst);
                Err(12030)
            };
            let raw = run_phase(Phase::Down, None, &stop, transfer, || Some(5), fast_clock()).expect("частково");
            assert!(raw.bytes > 0);
        }
    }

    #[test]
    fn stale_run_does_not_touch_quiet() {
        let _quiet = netwatch::test_quiet_guard();
        let generation = slot().generation;
        assert!(quiet_for(generation, Duration::from_secs(40)));
        assert_eq!(netwatch::quieted(opti_core::net::watch::Probe::Lost), opti_core::net::watch::Probe::Skipped);
        netwatch::quiet(Duration::ZERO);
        assert!(!quiet_for(generation + 1, Duration::from_secs(40)));
        assert_eq!(netwatch::quieted(opti_core::net::watch::Probe::Lost), opti_core::net::watch::Probe::Lost);
    }

    #[test]
    fn mark_is_set_at_warmup() {
        let stop = AtomicBool::new(false);
        let raw = run_phase(Phase::Down, None, &stop, feeder(1000, 5), || Some(5), fast_clock()).expect("фаза");
        let (t, bytes) = raw.mark.expect("розгін минув");
        assert!((WARMUP_MS..WARMUP_MS + 300).contains(&t), "{t}");
        assert!(bytes > 0 && bytes <= raw.bytes);
    }

    #[test]
    fn lost_pings_are_recorded_and_slots_are_not_caught_up() {
        let stop = AtomicBool::new(false);
        let mut n = 0;
        let ping = move || {
            n += 1;
            // Кожен 5-й пінг — втрата й до того ж довгий: слоти, що минули, не надолужуються.
            if n % 5 == 0 {
                std::thread::sleep(Duration::from_millis(60));
                None
            } else {
                Some(7)
            }
        };
        let raw = run_phase(Phase::Idle, None, &stop, |_, _| Ok(()), ping, fast_clock()).expect("фаза");
        assert!(raw.pings.iter().any(|(_, v)| v.is_none()));
        assert!(raw.pings.len() < (PHASE_MS / PING_EVERY_MS) as usize);
        assert!(raw.pings.windows(2).all(|w| w[1].0 > w[0].0));
    }

    #[test]
    fn stopped_run_cannot_write_state() {
        // Спільний замок з іншими тестами, що чіпають глобальний слот і покоління.
        let _quiet = netwatch::test_quiet_guard();
        let generation = {
            let mut s = slot();
            s.generation += 1;
            s.state = State::Done(stats::report(&PhaseRaw::default(), &PhaseRaw::default(), &PhaseRaw::default()));
            s.generation
        };
        assert!(set(generation, State::Failed(1)));
        stop();
        assert_eq!(state(), State::Idle);
        // Старий потік, що ще завершується, не псує новий стан.
        assert!(!set(generation, State::Failed(2)));
        assert_eq!(state(), State::Idle);
    }

    #[test]
    fn finished_worker_leaves_the_registry() {
        let aborters = Aborters::default();
        let target = Target { host: "127.0.0.1", port: 9, secure: false };
        // `stop` уже піднято: гілка відкриває клієнта й одразу виходить.
        let halt = AtomicBool::new(true);
        let res = worker(Phase::Down, &[], target, &aborters, None, &AtomicU64::new(0), &halt);
        assert_eq!(res, Ok(()));
        assert!(aborters.0.lock().expect("замок").live.is_empty(), "переривач клієнта, якого вже немає, лишився");
    }

    #[test]
    fn starting_guard_is_cleared_by_set_and_stop() {
        let _quiet = netwatch::test_quiet_guard();
        let generation = {
            let mut s = slot();
            s.generation += 1;
            s.starting = true;
            s.generation
        };
        assert!(set(generation, State::Confirm));
        assert!(!slot().starting);
        slot().starting = true;
        stop();
        assert!(!slot().starting);
    }

    #[test]
    fn stop_unblocks_a_hanging_read() {
        // Приймає з'єднання й мовчить: гілка висить на читанні відповіді.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("порт");
        let port = listener.local_addr().expect("адреса").port();
        let _server = std::thread::spawn(move || {
            let (_stream, _) = listener.accept().expect("з'єднання");
            std::thread::sleep(Duration::from_secs(5));
        });
        let target = Target { host: "127.0.0.1", port, secure: false };
        let aborters = Aborters::default();
        let bytes = AtomicU64::new(0);
        let halt = AtomicBool::new(false);
        let started = Instant::now();
        std::thread::scope(|scope| {
            let hanging = scope.spawn(|| worker(Phase::Down, &[], target, &aborters, None, &bytes, &halt));
            std::thread::sleep(Duration::from_millis(200));
            aborters.abort_all();
            while !hanging.is_finished() && started.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(hanging.is_finished(), "гілка досі висить");
        });
        assert!(started.elapsed() < Duration::from_millis(1200), "{:?}", started.elapsed());
    }
}
