//! Головна: живі показники, оцінка стану, поради, диски, відомості про систему.
//!
//! Виміри робить окремий потік, і лише поки Головну видно. Коли вікно закрите або
//! відкрита інша сторінка, потік спить на умовній змінній — 0 % процесора.

use crate::helper::Helper;
use crate::livepc::{self, Measured, Part, Sensors};
use crate::models::bind;
use crate::{chart, state, AdviceRow, DriveRow, Home, InfoRow, MainWindow, ScorePart, StatCard};
use opti_core::i18n;
use opti_core::system::advice::{self, Advice, Level};
use opti_core::system::format::{bytes, duration, greeting_key};
use opti_core::system::history::History;
use opti_core::system::junk;
use opti_core::system::score::{self, PartId, Verdict};
use opti_core::system::tier::Tier;
use opti_core::system::{Drive, Snapshot};
use opti_win::metrics::{self, CpuMeter, Memory};
use opti_win::{gputemp, info, system};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Як часто перераховувати повільні дані (автозапуск, сміття, відомості про систему).
const SLOW_EVERY: Duration = Duration::from_secs(600);
/// Як часто оновлювати вільне місце на дисках.
const DRIVES_EVERY: Duration = Duration::from_secs(5);
/// Найкоротший проміжок, який показує графік: щойно відкритий він уже займає всю ширину,
/// а далі поступово «віддаляється» до повних двох хвилин.
const MIN_SPAN: Duration = Duration::from_secs(20);
/// Після довшої перерви у вимірах (Головну не було видно, комп'ютер спав) графік починається наново:
/// час на ньому рахується за кількістю точок, і старі виглядали б щойно знятими.
const MAX_GAP: Duration = MIN_SPAN;
/// Скільки чекати на лічильник відеокарти, перш ніж вважати, що його немає: він в окремому процесі,
/// який після повернення на Головну запускається знову, а під навантаженням відповідає із запізненням.
const GPU_PATIENCE: Duration = Duration::from_secs(10);
/// Перший вимір після відкриття Головної — швидше за звичайний, щоб картки не стояли з «—».
/// Процесор рахується за проміжок між двома вимірами, тож зовсім без паузи не можна.
const FIRST_SAMPLE: Duration = Duration::from_millis(250);

pub const METRIC_CPU: i32 = 0;
pub const METRIC_RAM: i32 = 1;
pub const METRIC_GPU: i32 = 3;

struct Live {
    tier: Tier,
    cpu: History,
    ram: History,
    gpu: History,
    /// Останній вимір відеокарти або мить, коли її лічильник запустили.
    gpu_at: Option<Instant>,
    memory: Option<Memory>,
    drives: Vec<Drive>,
    drives_at: Option<Instant>,
    /// Коли зроблено останній вимір.
    sampled_at: Option<Instant>,
    /// The graphics card's temperature, °C (when its driver reports it).
    gpu_temp: Option<f32>,
    /// The devices of this PC, for the live Home.
    parts: Vec<Part>,
}

impl Live {
    fn new() -> Live {
        let total = metrics::memory().map_or(0, |m| m.total);
        let tier = Tier::detect(total, info::threads());
        let h = || History::new(tier.history_len());
        Live {
            tier,
            cpu: h(),
            ram: h(),
            gpu: h(),
            gpu_at: None,
            memory: None,
            drives: Vec::new(),
            drives_at: None,
            sampled_at: None,
            gpu_temp: None,
            parts: Vec::new(),
        }
    }

    /// Прибирає історію, якщо від останнього виміру минуло більше за `MAX_GAP`.
    fn drop_old_history(&mut self, now: Instant) {
        if self.sampled_at.is_some_and(|at| now.duration_since(at) > MAX_GAP) {
            let h = || History::new(self.tier.history_len());
            (self.cpu, self.ram, self.gpu) = (h(), h(), h());
        }
    }

    fn gpu_lost(&self, now: Instant) -> bool {
        self.gpu_at.is_none_or(|at| now.duration_since(at) > GPU_PATIENCE)
    }

    /// Новий вимір відеокарти: (коли, завантаження). Той самий двічі не рахується.
    fn push_gpu(&mut self, sample: Option<(Instant, f64)>, now: Instant) {
        match sample {
            Some((at, v)) if self.gpu_at != Some(at) => {
                self.gpu.push(v);
                self.gpu_at = Some(at);
            }
            None if self.gpu_lost(now) && !self.gpu.is_empty() => self.gpu = History::new(self.tier.history_len()),
            _ => {}
        }
    }
}

/// Повільні дані збираються в три кроки, і кожен видно, щойно він готовий: відомості з реєстру —
/// миттєво, стан системи — за частку секунди, сміття — до кількох секунд (`junk::Limits`).
/// При повторному зборі старі значення лишаються, доки їх не замінять нові.
#[derive(Clone, Default)]
struct Slow {
    windows: String,
    cpu: String,
    gpus: Vec<String>,
    startup: Option<u32>,
    power_saver: bool,
    /// Оптимізації: (застосовано рекомендованих, усього).
    tweaks: Option<(u32, u32)>,
    /// A monitor below its best refresh rate: (rate now, best rate).
    low_refresh: Option<(u32, u32)>,
    /// Program updates from the last fresh check.
    updates: Option<u32>,
    junk: Option<u64>,
    junk_partial: bool,
    /// Коли почався останній збір (`None` — ще жодного).
    at: Option<Instant>,
}

struct Watch {
    on: Mutex<bool>,
    wake: Condvar,
}

fn live() -> MutexGuard<'static, Live> {
    static LIVE: OnceLock<Mutex<Live>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(Live::new())).lock().unwrap_or_else(|e| e.into_inner())
}

fn slow() -> MutexGuard<'static, Option<Slow>> {
    static SLOW: Mutex<Option<Slow>> = Mutex::new(None);
    SLOW.lock().unwrap_or_else(|e| e.into_inner())
}

fn watch_state() -> &'static Watch {
    static WATCH: OnceLock<Watch> = OnceLock::new();
    WATCH.get_or_init(|| {
        std::thread::Builder::new().name("opti-home".into()).spawn(sampler).ok();
        Watch { on: Mutex::new(false), wake: Condvar::new() }
    })
}

/// Рівень комп'ютера: від нього залежить частота вимірів.
pub fn tier() -> Tier {
    live().tier
}

/// The live Home is shown: only it needs a reading of every device.
static EACH_DEVICE: AtomicBool = AtomicBool::new(false);

/// Вмикає або присипляє виміри. Вмикати — коли Головну видно.
pub fn watch(on: bool) {
    EACH_DEVICE.store(livepc::shown(), Ordering::Relaxed);
    let w = watch_state();
    *w.on.lock().unwrap_or_else(|e| e.into_inner()) = on;
    w.wake.notify_all();
}

fn wait_until_watched() {
    let w = watch_state();
    let mut on = w.on.lock().unwrap_or_else(|e| e.into_inner());
    while !*on {
        on = w.wake.wait(on).unwrap_or_else(|e| e.into_inner());
    }
}

fn watched() -> bool {
    *watch_state().on.lock().unwrap_or_else(|e| e.into_inner())
}

fn sampler() {
    let mut sensors: Option<Sensors> = None;
    let mut cards = Vec::new();
    loop {
        wait_until_watched();
        // Після паузи лічильники починаються наново: інакше перший вимір усереднив би весь час сну.
        // Лічильник відеокарти — в окремому процесі, що живе лише поки Головну видно.
        let interval = {
            let mut l = live();
            let now = Instant::now();
            l.drop_old_history(now);
            l.gpu_at = Some(now);
            l.tier.interval()
        };
        let (mut cpu, helper) = (CpuMeter::default(), Helper::spawn(interval));
        cpu.sample();
        load_slow_if_stale();
        let mut wait = FIRST_SAMPLE.min(interval);
        while watched() {
            std::thread::sleep(wait);
            wait = interval;
            let gpu = helper.as_ref().and_then(Helper::latest);
            // Only where the card reports its load: no display driver data, no temperature either.
            cards = gputemp::cards().unwrap_or(cards);
            let gpu_temp = gpu.as_ref().and_then(|_| gputemp::hottest(&cards));
            let memory = metrics::memory();
            // Диск, що прокидається, відповідає кілька секунд, а замок потрібен вікну: питаємо без нього.
            let drives_stale = live().drives_at.is_none_or(|t| t.elapsed() >= DRIVES_EVERY);
            let drives = drives_stale.then(fixed_drives);
            let cpu_now = cpu.sample();
            // After a pause the devices start anew too: their first reading would average all of it.
            if live().sampled_at.is_some_and(|at| at.elapsed() > MAX_GAP) || !EACH_DEVICE.load(Ordering::Relaxed) {
                sensors = None;
            }
            let parts = if EACH_DEVICE.load(Ordering::Relaxed) {
                let known = if drives.is_none() { live().drives.clone() } else { Vec::new() };
                let drives = drives.as_deref().unwrap_or(&known);
                let gpu = gpu.as_ref().filter(|(at, _)| at.elapsed() < GPU_PATIENCE).map(|(_, load)| load);
                let sensors = sensors.get_or_insert_with(|| Sensors::new(live().tier.history_len()));
                sensors.sample(&Measured { cpu: cpu_now, memory, drives, gpu, cards: &cards }).to_vec()
            } else {
                Vec::new()
            };
            {
                let mut l = live();
                let now = Instant::now();
                l.drop_old_history(now);
                l.sampled_at = Some(now);
                l.parts = parts;
                if let Some(v) = cpu_now {
                    l.cpu.push(v);
                }
                if let Some(m) = memory {
                    l.ram.push(m.used_pct);
                    l.memory = Some(m);
                }
                l.push_gpu(gpu.map(|(at, load)| (at, load.total)), now);
                l.gpu_temp = gpu_temp;
                if let Some(drives) = drives {
                    l.drives = drives;
                    l.drives_at = Some(Instant::now());
                }
            }
            load_slow_if_stale();
            let _ = slint::invoke_from_event_loop(crate::ui::refresh_home);
        }
    }
}

fn fixed_drives() -> Vec<Drive> {
    let drives = metrics::fixed_drives();
    // OPTI_SCREENSHOT_DRIVES=<n> — лише для знімків: стільки дисків на картці «Диски».
    match std::env::var("OPTI_SCREENSHOT_DRIVES").ok().and_then(|v| v.parse().ok()) {
        Some(count) => drives.iter().cycle().take(count).cloned().collect(),
        None => drives,
    }
}

/// Повільні дані застаріли (щось почистили чи вимкнули з автозапуску) — перерахувати
/// при наступному вимірі, а не через 10 хвилин.
pub fn mark_stale() {
    if let Some(s) = slow().as_mut() {
        s.at = None;
    }
}

/// Повільні дані — в окремому потоці, щоб не затримувати живі графіки.
fn load_slow_if_stale() {
    static LOADING: Mutex<bool> = Mutex::new(false);
    if slow().as_ref().and_then(|s| s.at).is_some_and(|at| at.elapsed() < SLOW_EVERY) {
        return;
    }
    {
        let mut loading = LOADING.lock().unwrap_or_else(|e| e.into_inner());
        if *loading {
            return;
        }
        *loading = true;
    }
    std::thread::spawn(|| {
        let (windows, cpu, gpus) =
            (info::windows_name(), opti_core::system::format::short_cpu(&info::cpu_name()), info::gpu_names());
        publish(|s| {
            (s.windows, s.cpu, s.gpus) = (windows, cpu, gpus);
            s.at = Some(Instant::now());
        });
        let startup = info::startup_enabled_count();
        let power_saver = metrics::power_saver();
        let tweaks = crate::tweakstate::recommended_progress(&crate::tweakstate::scan().1);
        let refresh = low_refresh();
        let updates = crate::appspage::advice_count();
        publish(|s| {
            (s.startup, s.power_saver, s.tweaks) = (Some(startup), power_saver, Some(tweaks));
            (s.low_refresh, s.updates) = (refresh, updates);
        });
        let estimate = junk::estimate(&junk::default_roots(), &junk::Limits::default());
        let junk = estimate.bytes + info::recycle_bin_bytes();
        publish(|s| (s.junk, s.junk_partial) = (Some(junk), estimate.partial));
        *LOADING.lock().unwrap_or_else(|e| e.into_inner()) = false;
    });
}

/// Записує готовий крок повільних даних і одразу показує його.
fn publish(step: impl FnOnce(&mut Slow)) {
    step(slow().get_or_insert_with(Slow::default));
    let _ = slint::invoke_from_event_loop(crate::ui::refresh_home);
}

// ---------------------------------------------------------------- показ

/// Списки Головної живуть між оновленнями й змінюються на місці. Якби щосекунди
/// підставлявся новий список, Slint перебудовував би картки з нуля: зникав би відгук
/// під курсором (нова картка «не знає», що курсор над нею) і росла б зайва робота.
#[derive(Default)]
struct Models {
    stats: Rc<VecModel<StatCard>>,
    parts: Rc<VecModel<ScorePart>>,
    advice: Rc<VecModel<AdviceRow>>,
    drives: Rc<VecModel<DriveRow>>,
    info: Rc<VecModel<InfoRow>>,
}

thread_local! {
    static MODELS: Models = Models::default();
}

fn level_of(value: f64, warn: f64, bad: f64) -> i32 {
    if value >= bad {
        2
    } else if value >= warn {
        1
    } else {
        0
    }
}

fn pct(value: f64) -> String {
    format!("{value:.0}%")
}

fn snapshot(l: &Live, s: Option<&Slow>, engine: bool) -> Snapshot {
    Snapshot {
        ram_total: l.memory.map_or(0, |m| m.total),
        ram_used_pct: l.memory.map_or(0.0, |m| m.used_pct),
        uptime_secs: metrics::uptime_secs(),
        drives: l.drives.clone(),
        startup_enabled: s.and_then(|s| s.startup),
        junk_bytes: s.and_then(|s| s.junk),
        power_saver: s.is_some_and(|s| s.power_saver),
        sound_engine: engine,
        tweaks: s.and_then(|s| s.tweaks),
        low_refresh: s.and_then(|s| s.low_refresh),
        updates: s.and_then(|s| s.updates),
    }
}

fn advice_text(a: &Advice) -> String {
    let key = a.key();
    match a {
        Advice::LowDisk { letter, free } => i18n::tv(key, &[("letter", &letter.to_string()), ("free", &bytes(*free))]),
        Advice::RamFull { pct } => i18n::tv(key, &[("pct", &format!("{pct:.0}"))]),
        Advice::Uptime { secs } => i18n::tv(key, &[("time", &duration(*secs))]),
        Advice::Startup { count } => i18n::tv(key, &[("count", &count.to_string())]),
        Advice::Junk { bytes: b } => i18n::tv(key, &[("size", &bytes(*b))]),
        Advice::SmallRam { total } => i18n::tv(key, &[("size", &bytes(*total))]),
        Advice::Tweaks { pending } => i18n::tv(key, &[("count", &pending.to_string())]),
        Advice::LowRefresh { hz, max } => i18n::tv(key, &[("hz", &hz.to_string()), ("max", &max.to_string())]),
        Advice::Updates { count } => i18n::tv(key, &[("count", &count.to_string())]),
        Advice::PowerSaver | Advice::NoSoundEngine | Advice::AllGood => i18n::t(key),
    }
}

/// The advice in a few words, for the pills of the live Home.
fn advice_short(a: &Advice) -> String {
    let key = a.key().replacen("advice.", "advice.short.", 1);
    let (name, value) = match a {
        Advice::LowDisk { letter, free } => {
            return i18n::tv(&key, &[("letter", &letter.to_string()), ("free", &bytes(*free))]);
        }
        Advice::LowRefresh { hz, max } => {
            return i18n::tv(&key, &[("hz", &hz.to_string()), ("max", &max.to_string())]);
        }
        Advice::RamFull { pct } => ("pct", format!("{pct:.0}")),
        Advice::Uptime { secs } => ("time", duration(*secs)),
        Advice::Startup { count } | Advice::Updates { count } | Advice::Tweaks { pending: count } => {
            ("count", count.to_string())
        }
        Advice::Junk { bytes: size } | Advice::SmallRam { total: size } => ("size", bytes(*size)),
        Advice::PowerSaver | Advice::NoSoundEngine | Advice::AllGood => return i18n::t(&key),
    };
    i18n::tv(&key, &[(name, &value)])
}

fn metric_history(l: &Live, metric: i32) -> &History {
    match metric {
        METRIC_RAM => &l.ram,
        METRIC_GPU => &l.gpu,
        _ => &l.cpu,
    }
}

fn metric_name(metric: i32) -> String {
    i18n::t(match metric {
        METRIC_RAM => "home.ram",
        METRIC_GPU => "home.gpu",
        _ => "home.cpu",
    })
}

/// Перебудовує лише графік — при зміні розміру чи вкладки.
pub fn fill_chart(home: &Home) {
    let l = live();
    let metric = home.get_metric();
    let history = metric_history(&l, metric);
    let values: Vec<f64> = history.values().collect();
    let ceiling = 100.0;
    let step = l.tier.interval().as_secs_f64();
    let min_points = (MIN_SPAN.as_secs_f64() / step).round() as usize;
    let span = values.len().max(min_points).min(history.capacity());
    let points = chart::share(&values, ceiling);
    let span_secs = ((span.saturating_sub(1)) as f64 * step).round() as u64;
    home.set_chart_sub(
        if span >= history.capacity() {
            i18n::t("home.chart.sub")
        } else {
            i18n::tv("home.chart.sub_secs", &[("n", &span_secs.to_string())])
        }
        .into(),
    );
    let n = values.len();
    let labels: Vec<SharedString> = values.iter().map(|v| pct(*v).into()).collect();
    let times: Vec<SharedString> = (0..n)
        .map(|i| {
            let ago = ((n - 1 - i) as f64 * step).round() as u64;
            if ago == 0 {
                i18n::t("home.chart.now").into()
            } else {
                i18n::tv("home.chart.ago", &[("n", &ago.to_string())]).into()
            }
        })
        .collect();
    home.set_chart_points(ModelRc::new(VecModel::from(points)));
    home.set_chart_labels(ModelRc::new(VecModel::from(labels)));
    home.set_chart_times(ModelRc::new(VecModel::from(times)));
    home.set_chart_top(pct(ceiling).into());
    home.set_chart_mid(pct(ceiling / 2.0).into());
    home.set_chart_value(history.last().map(pct).unwrap_or_else(|| "—".into()).into());
    home.set_chart_name(metric_name(metric).into());
    let peak =
        if values.is_empty() { String::new() } else { i18n::tv("home.chart.peak", &[("value", &pct(history.max()))]) };
    home.set_chart_peak(peak.into());
    drop(l);
    draw_wave(home);
}

thread_local! {
    static WAVE: slint::Timer = slint::Timer::default();
}

/// The wave of the chart as it is at this moment.
fn draw_wave(home: &Home) {
    let l = live();
    let history = metric_history(&l, home.get_metric());
    let values: Vec<f64> = history.values().collect();
    let every = l.tier.interval();
    let running = WAVE.with(slint::Timer::running);
    let behind = l.sampled_at.filter(|_| running).map_or(0.0, |at| chart::late(at, every));
    let least = MIN_SPAN.as_secs_f64() / every.as_secs_f64();
    // Two readings of a full history are past the edges.
    let span = (values.len() as f64 - behind).max(least.round()).min(history.capacity() as f64 - 2.0);
    let (w, h) = (f64::from(home.get_chart_width()), f64::from(home.get_chart_height()));
    let (line, area) = chart::wave(&values, span, behind, 100.0, w, h);
    home.set_chart_line(line.into());
    home.set_chart_area(area.into());
    home.set_chart_span(span as f32);
    home.set_chart_behind(behind as f32);
}

/// The wave runs while someone can see it.
fn run_wave(ui: &MainWindow, on: bool) {
    let on = on && crate::ui::motion_on() && crate::ui::home_shown() && crate::ui::in_sight(ui);
    WAVE.with(|t| {
        if !on {
            t.stop();
        } else if !t.running() {
            t.start(slint::TimerMode::Repeated, chart::FRAME, || match crate::ui::window() {
                Some(ui) if crate::ui::home_shown() => draw_wave(&ui.global()),
                _ => WAVE.with(slint::Timer::stop),
            });
        }
    });
}

pub fn fill(ui: &MainWindow) {
    let home = ui.global::<Home>();
    let app = state::app();
    let engine = app.engine_seen();
    let slow_data = slow().clone();
    let l = live();
    let s = snapshot(&l, slow_data.as_ref(), engine);

    home.set_greeting(i18n::t(greeting_key(system::local_hour())).into());
    home.set_subtitle(slow_data.as_ref().map(|s| s.windows.clone()).unwrap_or_default().into());
    home.set_tier(format!("{}: {}", i18n::t("home.tier"), i18n::t(l.tier.key())).into());

    // Load cards at the top: processor, memory, graphics card. Drives have their own card below.
    let cpu_now = l.cpu.last();
    let mem = l.memory;
    let system_drive = s.system_drive().cloned();
    let mut stats = vec![
        StatCard {
            label: i18n::t("home.cpu").into(),
            value: cpu_now.map(pct).unwrap_or_else(|| "—".into()).into(),
            sub: l
                .cpu
                .average(l.tier.history_len() / 2)
                .map(|a| i18n::tv("home.cpu.avg", &[("value", &pct(a))]))
                .unwrap_or_default()
                .into(),
            level: cpu_now.map_or(0, |v| level_of(v, 70.0, 90.0)),
            metric: METRIC_CPU,
        },
        StatCard {
            label: i18n::t("home.ram.card").into(),
            value: mem.map(|m| pct(m.used_pct)).unwrap_or_else(|| "—".into()).into(),
            sub: mem
                .map(|m| {
                    i18n::tv("home.ram.of", &[("used", &bytes(m.total - m.available)), ("total", &bytes(m.total))])
                })
                .unwrap_or_default()
                .into(),
            level: mem.map_or(0, |m| level_of(m.used_pct, 80.0, 90.0)),
            metric: METRIC_RAM,
        },
    ];
    // Graphics card load (from the metrics helper).
    if let Some(gpu_now) = l.gpu.last() {
        // With the temperature the line gets a shorter average, so it fits a narrow window.
        let avg = l.gpu.average(l.tier.history_len() / 2);
        let sub = match (l.gpu_temp, avg) {
            (Some(t), Some(a)) => i18n::tv("home.gpu.temp_avg", &[("temp", &format!("{t:.0}")), ("value", &pct(a))]),
            (Some(t), None) => format!("{t:.0} °C"),
            (None, a) => a.map(|a| i18n::tv("home.cpu.avg", &[("value", &pct(a))])).unwrap_or_default(),
        };
        stats.push(StatCard {
            label: i18n::t("home.gpu").into(),
            value: pct(gpu_now).into(),
            sub: sub.into(),
            level: level_of(gpu_now, 80.0, 95.0),
            metric: METRIC_GPU,
        });
    }
    MODELS.with(|m| bind(&m.stats, stats, || home.get_stats(), |v| home.set_stats(v)));
    // Вибір «Відеокарта» лишається, поки є надія дочекатися її лічильника.
    if l.gpu.is_empty() && l.gpu_lost(Instant::now()) && home.get_metric() == METRIC_GPU {
        home.set_metric(METRIC_CPU);
    }
    home.set_gpu_available(!l.gpu.is_empty() || home.get_metric() == METRIC_GPU);
    // Оцінка стану: її показує й індикатор на платі.
    let parts = score::parts(&s);
    let value = score::value(&parts);
    let verdict = score::verdict(value);
    let level = match verdict {
        Verdict::Great | Verdict::Good => 0,
        Verdict::Fair => 1,
        Verdict::Bad => 2,
    };
    let each = livepc::shown();
    EACH_DEVICE.store(each, Ordering::Relaxed);
    let parts_now = if each { l.parts.clone() } else { Vec::new() };
    let (sampled_at, every) = (l.sampled_at, l.tier.interval());
    drop(l);
    run_wave(ui, parts_now.is_empty());
    if parts_now.is_empty() {
        livepc::rest();
        fill_chart(&home);
    } else {
        livepc::fill(ui, &parts_now, (u32::from(value), level as usize), sampled_at, every);
    }

    // Оцінка стану.
    let (on, off) = chart::gauge(value, 176.0, 56);
    home.set_score(i32::from(value));
    home.set_verdict(i18n::t(verdict.key()).into());
    home.set_score_level(level);
    home.set_gauge_on(on.into());
    home.set_gauge_off(off.into());
    let junk_text = |b: u64| {
        let partial = slow_data.as_ref().is_some_and(|s| s.junk_partial);
        if partial {
            i18n::tv("home.junk.over", &[("size", &bytes(b))])
        } else {
            bytes(b)
        }
    };
    let part_rows: Vec<ScorePart> = parts
        .iter()
        .map(|p| {
            let detail = match p.id {
                PartId::Disk => system_drive.as_ref().map(|d| bytes(d.free)).unwrap_or_default(),
                PartId::Startup => s.startup_enabled.map(|c| c.to_string()).unwrap_or_default(),
                PartId::Uptime => duration(s.uptime_secs),
                PartId::Ram => pct(s.ram_used_pct),
                PartId::Junk => s.junk_bytes.map(junk_text).unwrap_or_default(),
                PartId::Tweaks => s.tweaks.map(|(a, t)| format!("{a} / {t}")).unwrap_or_default(),
            };
            ScorePart { label: i18n::t(p.id.key()).into(), value: p.ratio() as f32, detail: detail.into() }
        })
        .collect();
    MODELS.with(|m| bind(&m.parts, part_rows, || home.get_parts(), |v| home.set_parts(v)));

    // Поради: перша — великим текстом, решта — списком.
    let advice = advice::recommendations(&s);
    let rows: Vec<AdviceRow> = advice
        .iter()
        .map(|a| AdviceRow {
            text: advice_text(a).into(),
            short: advice_short(a).into(),
            level: match a.level() {
                Level::Warn => 1,
                Level::Info => 0,
                Level::Ok => 2,
            },
            page: match a {
                Advice::NoSoundEngine => crate::ui::DOWNLOAD_APO,
                _ => a.page().unwrap_or(""),
            }
            .into(),
        })
        .collect();
    MODELS.with(|m| bind(&m.advice, rows, || home.get_advice(), |v| home.set_advice(v)));

    // Диски.
    let drives: Vec<DriveRow> = s
        .drives
        .iter()
        .map(|d| {
            let name = if d.label.is_empty() { format!("{}:", d.letter) } else { format!("{}: {}", d.letter, d.label) };
            DriveRow {
                name: name.into(),
                used: (1.0 - d.free_ratio()) as f32,
                detail: i18n::tv("home.disk.free", &[("free", &bytes(d.free)), ("total", &bytes(d.total))]).into(),
                system: d.system,
                low: d.low(),
            }
        })
        .collect();
    MODELS.with(|m| bind(&m.drives, drives, || home.get_drives(), |v| home.set_drives(v)));

    // Відомості про систему.
    let mut info_rows = Vec::new();
    if let Some(sd) = &slow_data {
        info_rows.push(InfoRow { label: i18n::t("home.processor").into(), value: sd.cpu.clone().into() });
        if !sd.gpus.is_empty() {
            info_rows.push(InfoRow { label: i18n::t("home.graphics").into(), value: sd.gpus.join(", ").into() });
        }
    }
    if s.ram_total > 0 {
        info_rows.push(InfoRow { label: i18n::t("home.memory").into(), value: bytes(s.ram_total).into() });
    }
    info_rows.push(InfoRow { label: i18n::t("home.uptime").into(), value: duration(s.uptime_secs).into() });
    MODELS.with(|m| bind(&m.info, info_rows, || home.get_info(), |v| home.set_info(v)));
}

/// The first monitor running below its best rate: (rate now, best rate).
fn low_refresh() -> Option<(u32, u32)> {
    opti_win::display::monitors()
        .iter()
        .find_map(|m| opti_core::display::low_refresh(&m.modes, m.current).map(|top| (m.current.hz, top)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_long_pause_the_chart_starts_again() {
        let mut live = Live::new();
        let start = Instant::now();
        live.drop_old_history(start); // ще жодного виміру
        live.cpu.push(40.0);
        live.ram.push(50.0);
        live.gpu.push(60.0);
        live.sampled_at = Some(start);
        live.drop_old_history(start + MAX_GAP);
        assert_eq!((live.cpu.len(), live.ram.len(), live.gpu.len()), (1, 1, 1), "коротка перерва — графік лишається");
        live.drop_old_history(start + MAX_GAP + Duration::from_secs(1));
        assert!(live.cpu.is_empty() && live.ram.is_empty() && live.gpu.is_empty());
    }

    #[test]
    fn gpu_history_survives_a_short_silence_but_not_a_dead_counter() {
        let mut live = Live::new();
        let start = Instant::now();
        live.push_gpu(Some((start, 30.0)), start);
        live.push_gpu(Some((start, 30.0)), start);
        assert_eq!(live.gpu.len(), 1, "той самий вимір — один раз");
        live.push_gpu(None, start + GPU_PATIENCE);
        assert_eq!(live.gpu.len(), 1);
        // Повернулися на Головну: лічильник щойно запущено, чекаємо на нього знову.
        let back = start + GPU_PATIENCE * 2;
        live.gpu_at = Some(back);
        live.push_gpu(None, back + Duration::from_secs(1));
        assert!(live.gpu.len() == 1 && !live.gpu_lost(back));
        live.push_gpu(None, back + GPU_PATIENCE + Duration::from_secs(1));
        assert!(live.gpu.is_empty());
    }
}
