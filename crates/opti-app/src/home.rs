//! Головна: живі показники, оцінка стану, поради, диски, відомості про систему.
//!
//! Виміри робить окремий потік, і лише поки Головну видно. Коли вікно закрите або
//! відкрита інша сторінка, потік спить на умовній змінній — 0 % процесора.

use crate::helper::Helper;
use crate::models::bind;
use crate::{chart, state, AdviceRow, DriveRow, Home, InfoRow, MainWindow, ScorePart, StatCard};
use opti_core::i18n;
use opti_core::system::advice::{self, Advice, Level};
use opti_core::system::format::{bytes, duration, greeting_key, speed};
use opti_core::system::history::{nice_ceiling, History};
use opti_core::system::junk;
use opti_core::system::score::{self, PartId, Verdict};
use opti_core::system::tier::Tier;
use opti_core::system::{Drive, Snapshot};
use opti_win::metrics::{self, CpuMeter, Memory, NetMeter};
use opti_win::{info, system};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Як часто перераховувати повільні дані (автозапуск, сміття, відомості про систему).
const SLOW_EVERY: Duration = Duration::from_secs(600);
/// Як часто оновлювати вільне місце на дисках.
const DRIVES_EVERY: Duration = Duration::from_secs(5);
/// Найкоротший проміжок, який показує графік: щойно відкритий він уже займає всю ширину,
/// а далі поступово «віддаляється» до повних двох хвилин.
const MIN_SPAN: Duration = Duration::from_secs(20);

pub const METRIC_CPU: i32 = 0;
pub const METRIC_RAM: i32 = 1;
pub const METRIC_NET: i32 = 2;
pub const METRIC_GPU: i32 = 3;
pub const METRIC_DISK: i32 = 4;

struct Live {
    tier: Tier,
    cpu: History,
    ram: History,
    rx: History,
    tx: History,
    gpu: History,
    disk: History,
    memory: Option<Memory>,
    drives: Vec<Drive>,
    drives_at: Option<Instant>,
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
            rx: h(),
            tx: h(),
            gpu: h(),
            disk: h(),
            memory: None,
            drives: Vec::new(),
            drives_at: None,
        }
    }
}

#[derive(Clone)]
struct Slow {
    windows: String,
    cpu: String,
    gpus: Vec<String>,
    startup: u32,
    junk: u64,
    junk_partial: bool,
    power_saver: bool,
    /// Оптимізації: (застосовано рекомендованих, усього).
    tweaks: (u32, u32),
    /// A monitor below its best refresh rate: (rate now, best rate).
    low_refresh: Option<(u32, u32)>,
    /// Program updates from the last fresh check.
    updates: Option<u32>,
    at: Instant,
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

/// Вмикає або присипляє виміри. Вмикати — коли Головну видно.
pub fn watch(on: bool) {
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
    loop {
        wait_until_watched();
        // Після паузи лічильники починаються наново: інакше перший вимір усереднив би весь час сну.
        // Лічильники відеокарти й диска — в окремому процесі, що живе лише поки Головну видно.
        let interval = live().tier.interval();
        let (mut cpu, mut net, helper) = (CpuMeter::default(), NetMeter::default(), Helper::spawn(interval));
        cpu.sample();
        net.sample();
        load_slow_if_stale();
        while watched() {
            std::thread::sleep(interval);
            let (gpu, disk) = helper.as_ref().map_or((None, None), Helper::latest);
            let memory = metrics::memory();
            {
                let mut l = live();
                if let Some(v) = cpu.sample() {
                    l.cpu.push(v);
                }
                if let Some(m) = memory {
                    l.ram.push(m.used_pct);
                    l.memory = Some(m);
                }
                if let Some((rx, tx)) = net.sample() {
                    l.rx.push(rx);
                    l.tx.push(tx);
                }
                if let Some(v) = gpu {
                    l.gpu.push(v);
                }
                if let Some(v) = disk {
                    l.disk.push(v);
                }
                if l.drives_at.is_none_or(|t| t.elapsed() >= DRIVES_EVERY) {
                    l.drives = metrics::fixed_drives();
                    l.drives_at = Some(Instant::now());
                }
            }
            load_slow_if_stale();
            let _ = slint::invoke_from_event_loop(crate::ui::refresh_home);
        }
    }
}

/// Повільні дані застаріли (щось почистили чи вимкнули з автозапуску) — перерахувати
/// при наступному вимірі, а не через 10 хвилин.
pub fn mark_stale() {
    if let Some(s) = slow().as_mut() {
        s.at = Instant::now() - SLOW_EVERY;
    }
}

/// Повільні дані — в окремому потоці, щоб не затримувати живі графіки.
fn load_slow_if_stale() {
    static LOADING: Mutex<bool> = Mutex::new(false);
    if slow().as_ref().is_some_and(|s| s.at.elapsed() < SLOW_EVERY) {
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
        let estimate = junk::estimate(&junk::default_roots(), &junk::Limits::default());
        let loaded = Slow {
            windows: info::windows_name(),
            cpu: opti_core::system::format::short_cpu(&info::cpu_name()),
            gpus: info::gpu_names(),
            startup: info::startup_enabled_count(),
            junk: estimate.bytes + info::recycle_bin_bytes(),
            junk_partial: estimate.partial,
            power_saver: metrics::power_saver(),
            tweaks: crate::tweakstate::recommended_progress(&crate::tweakstate::scan().1),
            low_refresh: low_refresh(),
            updates: crate::appspage::advice_count(),
            at: Instant::now(),
        };
        *slow() = Some(loaded);
        *LOADING.lock().unwrap_or_else(|e| e.into_inner()) = false;
        let _ = slint::invoke_from_event_loop(crate::ui::refresh_home);
    });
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
        startup_enabled: s.map(|s| s.startup),
        junk_bytes: s.map(|s| s.junk),
        power_saver: s.is_some_and(|s| s.power_saver),
        sound_engine: engine,
        tweaks: s.map(|s| s.tweaks),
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

/// Значення показника для підписів графіка.
fn format_metric(metric: i32, value: f64) -> String {
    if metric == METRIC_NET {
        speed(value)
    } else {
        pct(value)
    }
}

fn metric_history(l: &Live, metric: i32) -> &History {
    match metric {
        METRIC_RAM => &l.ram,
        METRIC_NET => &l.rx,
        METRIC_GPU => &l.gpu,
        METRIC_DISK => &l.disk,
        _ => &l.cpu,
    }
}

fn metric_name(metric: i32) -> String {
    i18n::t(match metric {
        METRIC_RAM => "home.ram",
        METRIC_NET => "home.net",
        METRIC_GPU => "home.gpu",
        METRIC_DISK => "home.diskio",
        _ => "home.cpu",
    })
}

/// Перебудовує лише графік — при зміні розміру чи вкладки.
pub fn fill_chart(home: &Home) {
    let l = live();
    let metric = home.get_metric();
    let history = metric_history(&l, metric);
    let values: Vec<f64> = history.values().collect();
    let ceiling = if metric == METRIC_NET { nice_ceiling(history.max().max(125_000.0)) } else { 100.0 };
    let (w, h) = (f64::from(home.get_chart_width()), f64::from(home.get_chart_height()));
    let step = l.tier.interval().as_secs_f64();
    let min_points = (MIN_SPAN.as_secs_f64() / step).round() as usize;
    let span = values.len().max(min_points).min(history.capacity());
    let (line, area, points) = chart::series(&values, span, ceiling, w, h);
    home.set_chart_line(line.into());
    home.set_chart_area(area.into());
    home.set_chart_capacity(span as i32);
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
    let labels: Vec<SharedString> = values.iter().map(|v| format_metric(metric, *v).into()).collect();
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
    home.set_chart_top(format_metric(metric, ceiling).into());
    home.set_chart_mid(format_metric(metric, ceiling / 2.0).into());
    home.set_chart_value(history.last().map(|v| format_metric(metric, v)).unwrap_or_else(|| "—".into()).into());
    home.set_chart_name(metric_name(metric).into());
    let peak = if values.is_empty() {
        String::new()
    } else {
        i18n::tv("home.chart.peak", &[("value", &format_metric(metric, history.max()))])
    };
    home.set_chart_peak(peak.into());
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

    // Чотири картки вгорі.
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
            unit: Default::default(),
        },
        StatCard {
            label: i18n::t("home.ram").into(),
            value: mem.map(|m| pct(m.used_pct)).unwrap_or_else(|| "—".into()).into(),
            sub: mem
                .map(|m| {
                    i18n::tv("home.ram.of", &[("used", &bytes(m.total - m.available)), ("total", &bytes(m.total))])
                })
                .unwrap_or_default()
                .into(),
            level: mem.map_or(0, |m| level_of(m.used_pct, 80.0, 90.0)),
            metric: METRIC_RAM,
            unit: Default::default(),
        },
    ];
    if let Some(d) = &system_drive {
        stats.push(StatCard {
            label: i18n::tv("home.disk", &[("letter", &d.letter.to_string())]).into(),
            value: pct(100.0 - d.free_ratio() * 100.0).into(),
            sub: i18n::tv("home.disk.free", &[("free", &bytes(d.free)), ("total", &bytes(d.total))]).into(),
            level: level_of(100.0 - d.free_ratio() * 100.0, 80.0, 90.0),
            metric: METRIC_DISK,
            unit: Default::default(),
        });
    }
    // Число й одиниця окремо: одиниця дрібніше, щоб швидкість уміщалась у вузькому вікні.
    let rx = l
        .rx
        .last()
        .map(|v| {
            let text = speed(v);
            match text.rsplit_once(' ') {
                Some((number, unit)) => (format!("↓ {number}"), unit.to_string()),
                None => (format!("↓ {text}"), String::new()),
            }
        })
        .unwrap_or_else(|| ("—".into(), String::new()));
    stats.push(StatCard {
        label: i18n::t("home.net").into(),
        value: rx.0.into(),
        unit: rx.1.into(),
        sub: l.tx.last().map(|v| i18n::tv("home.net.up", &[("value", &speed(v))])).unwrap_or_default().into(),
        level: 0,
        metric: METRIC_NET,
    });
    MODELS.with(|m| bind(&m.stats, stats, || home.get_stats(), |v| home.set_stats(v)));
    home.set_gpu_available(!l.gpu.is_empty());
    drop(l);
    fill_chart(&home);

    // Оцінка стану.
    let parts = score::parts(&s);
    let value = score::value(&parts);
    let verdict = score::verdict(value);
    let (on, off) = chart::gauge(value, 176.0, 56);
    home.set_score(i32::from(value));
    home.set_verdict(i18n::t(verdict.key()).into());
    home.set_score_level(match verdict {
        Verdict::Great | Verdict::Good => 0,
        Verdict::Fair => 1,
        Verdict::Bad => 2,
    });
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
                low: d.free_ratio() < 0.10,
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
