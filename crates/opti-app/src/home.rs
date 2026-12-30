//! Головна: показники деталей ПК, оцінка стану, поради, відомості про систему.
//!
//! Виміри робить окремий потік, і лише поки Головну видно. Коли вікно закрите або
//! відкрита інша сторінка, потік спить на умовній змінній — 0 % процесора.

use crate::helper::Helper;
use crate::livepc::{self, Measured, Part, Sensors};
use crate::models::bind;
use crate::{state, AdviceRow, Home, InfoRow, MainWindow, ScorePart};
use opti_core::i18n;
use opti_core::system::advice::{self, Advice, Level};
use opti_core::system::format::{bytes, duration};
use opti_core::system::junk;
use opti_core::system::score::{self, PartId, Verdict};
use opti_core::system::tier::Tier;
use opti_core::system::{Drive, Snapshot};
use opti_win::metrics::{self, CpuMeter, Memory};
use opti_win::{gputemp, info};
use slint::{ComponentHandle, VecModel};
use std::rc::Rc;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Як часто перераховувати повільні дані (автозапуск, сміття, відомості про систему).
const SLOW_EVERY: Duration = Duration::from_secs(600);
/// Як часто оновлювати вільне місце на дисках.
const DRIVES_EVERY: Duration = Duration::from_secs(5);
/// Після довшої перерви у вимірах (Головну не було видно, комп'ютер спав) деталі починають наново: графіки
/// рахують час за кількістю точок, і старі виглядали б щойно знятими.
const MAX_GAP: Duration = Duration::from_secs(20);
/// Скільки чекати на лічильник відеокарти, перш ніж вважати, що його немає: він в окремому процесі,
/// який після повернення на Головну запускається знову, а під навантаженням відповідає із запізненням.
const GPU_PATIENCE: Duration = Duration::from_secs(10);
/// Перший вимір після відкриття Головної — швидше за звичайний, щоб картки не стояли з «—».
/// Процесор рахується за проміжок між двома вимірами, тож зовсім без паузи не можна.
const FIRST_SAMPLE: Duration = Duration::from_millis(250);

struct Live {
    tier: Tier,
    memory: Option<Memory>,
    drives: Vec<Drive>,
    drives_at: Option<Instant>,
    /// Коли зроблено останній вимір.
    sampled_at: Option<Instant>,
    /// The devices of this PC, for the live Home.
    parts: Vec<Part>,
}

impl Live {
    fn new() -> Live {
        let total = metrics::memory().map_or(0, |m| m.total);
        let tier = Tier::detect(total, info::threads());
        Live { tier, memory: None, drives: Vec::new(), drives_at: None, sampled_at: None, parts: Vec::new() }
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
    let mut sensors: Option<Sensors> = None;
    let mut cards = Vec::new();
    loop {
        wait_until_watched();
        // Після паузи лічильники починаються наново: інакше перший вимір усереднив би весь час сну.
        // Лічильник відеокарти — в окремому процесі, що живе лише поки Головну видно.
        let interval = live().tier.interval();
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
            let memory = metrics::memory();
            // Диск, що прокидається, відповідає кілька секунд, а замок потрібен вікну: питаємо без нього.
            let drives_stale = live().drives_at.is_none_or(|t| t.elapsed() >= DRIVES_EVERY);
            let drives = drives_stale.then(fixed_drives);
            let cpu_now = cpu.sample();
            // After a pause the devices start anew too: their first reading would average all of it.
            if live().sampled_at.is_some_and(|at| at.elapsed() > MAX_GAP) {
                sensors = None;
            }
            let parts = {
                let known = if drives.is_none() { live().drives.clone() } else { Vec::new() };
                let drives = drives.as_deref().unwrap_or(&known);
                let gpu = gpu.as_ref().filter(|(at, _)| at.elapsed() < GPU_PATIENCE).map(|(_, load)| load);
                let sensors = sensors.get_or_insert_with(|| Sensors::new(live().tier.history_len()));
                sensors.sample(&Measured { cpu: cpu_now, memory, drives, gpu, cards: &cards }).to_vec()
            };
            {
                let mut l = live();
                l.sampled_at = Some(Instant::now());
                l.parts = parts;
                l.memory = memory.or(l.memory);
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
    parts: Rc<VecModel<ScorePart>>,
    advice: Rc<VecModel<AdviceRow>>,
    info: Rc<VecModel<InfoRow>>,
}

thread_local! {
    static MODELS: Models = Models::default();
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

/// The readings for the model on the page of optimizations.
pub fn fill_bench(ui: &MainWindow) {
    let (engine, slow_data) = (state::app().engine_seen(), slow().clone());
    let l = live();
    let (value, parts) = (score::value(&score::parts(&snapshot(&l, slow_data.as_ref(), engine))), l.parts.clone());
    drop(l);
    livepc::bench::fill(ui, &parts, (u32::from(value), rank(score::verdict(value))));
}

/// 0 — fine, 1 — so-so, 2 — bad.
fn rank(v: Verdict) -> usize {
    match v {
        Verdict::Great | Verdict::Good => 0,
        Verdict::Fair => 1,
        Verdict::Bad => 2,
    }
}

pub fn fill(ui: &MainWindow) {
    let home = ui.global::<Home>();
    let app = state::app();
    let engine = app.engine_seen();
    let slow_data = slow().clone();
    let l = live();
    let s = snapshot(&l, slow_data.as_ref(), engine);

    home.set_subtitle(slow_data.as_ref().map(|s| s.windows.clone()).unwrap_or_default().into());
    let system_drive = s.system_drive().cloned();
    // Оцінка стану: її показує й індикатор на платі.
    let parts = score::parts(&s);
    let value = score::value(&parts);
    let verdict = score::verdict(value);
    let level = rank(verdict);
    let (parts_now, sampled_at, every) = (l.parts.clone(), l.sampled_at, l.tier.interval());
    drop(l);
    if parts_now.is_empty() {
        livepc::rest();
    } else {
        livepc::fill(ui, &parts_now, (u32::from(value), level), sampled_at, every);
    }

    home.set_score(i32::from(value));
    home.set_verdict(i18n::t(verdict.key()).into());
    home.set_score_level(level as i32);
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
