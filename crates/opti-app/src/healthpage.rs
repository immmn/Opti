//! Вкладка «Стан ПК»: чи з ПК усе гаразд і що варто виправити.
//!
//! Основне збирається у фоновому потоці, коли вкладку відкривають (не частіше ніж раз на 60 с),
//! або кнопкою «Оновити». Детальне, якому потрібні права адміністратора, збирає окремий процес —
//! той самий `Opti.exe --health-elevated <файл>`, запущений через UAC. Детальне живе лише в пам'яті,
//! поки Opti відкрита. Поки вкладку не видно, сторінка не тримає ні потоків, ні таймерів.

use crate::models::bind;
use crate::status::{Arg, Status};
use crate::{helperfile, state, tweakstate, Health, Issue, Line, MainWindow, Problem};
use opti_core::i18n;
use opti_core::system::format::{bytes, count, decimal_in, things_key};
use opti_core::system::health::{
    self as model, Bus, Card, Created, Details, Disk, Finding, Level, Media, Open, Snapshot, Verdict,
};
use opti_win::system::Launch;
use opti_win::{health, system};
use serde::Deserialize;
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const FLAG: &str = "--health-elevated";
/// Другий прапорець процесу з правами: спершу створити точку відновлення.
pub const RESTORE_POINT: &str = "--restore-point";

/// Повторний збір при поверненні на вкладку — не частіше.
const FRESH_FOR: Duration = Duration::from_secs(60);
/// Скільки чекати процес з правами (рішення 3 розробки).
const ELEVATED_TIMEOUT_MS: u32 = 60_000;
/// Те саме, коли процес ще й створює точку відновлення: служба тіньових копій буває повільною,
/// а передчасне «не вдалося» при створеній точці було б хибним.
const POINT_TIMEOUT_MS: u32 = 180_000;
/// Скільки точок відновлення показувати.
const POINTS_SHOWN: usize = 5;
/// Префікс тимчасових файлів процесу з правами (див. [`helperfile`]).
const PREFIX: &str = "opti-health-";

/// Чи запускався в цьому сеансі процес з правами: лише тоді є що прибирати при закритті вікна.
static HELPER_RAN: AtomicBool = AtomicBool::new(false);

/// Тон підсумку під заголовком.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Ok,
    Warn,
    /// Без кольору: дія триває («Створюю точку відновлення…») або її скасовано (рішення 3 розробки:
    /// відмова в UAC — не помилка).
    Neutral,
}

struct Page {
    snapshot: Option<Snapshot>,
    collected: Option<Instant>,
    details: Option<Details>,
    collecting: bool,
    /// Скільки разів детальне мінялося: старіша відповідь не затирає новішої.
    details_no: u32,
    /// Процес з правами або створення точки триває: кнопки «Показати детальніше» й «Створити» вимкнені.
    elevating: bool,
    status: Option<Status<Tone>>,
}

impl Page {
    fn set_details(&mut self, details: Details) {
        self.details = Some(details);
        self.details_no += 1;
    }
}

thread_local! {
    static PAGE: RefCell<Page> = const {
        RefCell::new(Page {
            snapshot: None,
            collected: None,
            details: None,
            details_no: 0,
            collecting: false,
            elevating: false,
            status: None,
        })
    };
    static ISSUES: Rc<VecModel<Issue>> = Rc::new(VecModel::default());
    static SECURITY: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static DISKS: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static DEVICES: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static PROBLEMS: Rc<VecModel<Problem>> = Rc::new(VecModel::default());
    static GPUS: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static POINTS: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static BOOTS: Rc<VecModel<Line>> = Rc::new(VecModel::default());
    static SYSTEM: Rc<VecModel<Line>> = Rc::new(VecModel::default());
}

fn with_page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

/// Вкладку відкрили: зібрати основне, якщо його ще немає або воно старше за хвилину.
pub fn open() {
    let stale = with_page(|p| !p.collecting && p.collected.is_none_or(|at| at.elapsed() >= FRESH_FOR));
    if stale {
        collect(with_page(|p| p.details.is_none()));
    }
}

/// Вкладку закрили: підсумок дії вже побачили, наступного разу там знову підзаголовок.
pub fn leave() {
    with_page(|p| {
        if !p.elevating {
            p.status = None;
        }
    });
}

/// Кнопка «Оновити»: зібрати наново основне, а з правами й детальне (детальне з UAC лишається,
/// рішення 3 розробки).
fn refresh() {
    if !with_page(|p| p.collecting) {
        collect(true);
    }
}

/// Основний збір ще триває (наприклад, чекає завислий WMI): новий не запускається.
static BASIC_ALIVE: AtomicBool = AtomicBool::new(false);
/// Детальний збір (з правами) ще триває: другий не запускається, а основний оновлюється вільно.
static DETAILS_ALIVE: AtomicBool = AtomicBool::new(false);

/// Скидає свій прапорець, коли етап збору завершується, навіть паніці.
struct AliveGuard(&'static AtomicBool);

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Marks a stage as running for as long as the guard lives; `None` — it already runs.
fn claim(flag: &'static AtomicBool) -> Option<AliveGuard> {
    (!flag.swap(true, Ordering::SeqCst)).then(|| AliveGuard(flag))
}

/// Збір основного у фоновому потоці, а з правами адміністратора й `details` — ще й детального
/// (без UAC), окремим оновленням: основне видно одразу.
fn collect(details: bool) {
    let Some(basic) = claim(&BASIC_ALIVE) else { return };
    let details_stage = if details && system::is_admin() { claim(&DETAILS_ALIVE) } else { None };
    let asked = with_page(|p| {
        p.collecting = true;
        p.details_no
    });
    // A thread that does not start drops the closure, and with it both guards.
    let spawned = std::thread::Builder::new().name("opti-health".into()).spawn(move || {
        let snapshot = health::collect();
        drop(basic);
        let _ = slint::invoke_from_event_loop(move || {
            with_page(|p| {
                p.snapshot = Some(snapshot);
                p.collected = Some(Instant::now());
                p.collecting = false;
            });
            crate::ui::refresh_health();
        });
        if let Some(_running) = details_stage {
            let details = health::details();
            let _ = slint::invoke_from_event_loop(move || {
                with_page(|p| {
                    // Тим часом створили точку — її детальне новіше.
                    if p.details_no == asked {
                        p.set_details(details);
                    }
                });
                crate::ui::refresh_health();
            });
        }
    });
    if spawned.is_err() {
        with_page(|p| p.collecting = false);
    }
    crate::ui::refresh_health();
}

/// Підсумок процесу з правами.
enum Elevated {
    Cancelled,
    Failed,
    Got(Details),
}

/// Вікно закривають: прибрати залишки, якщо процес з правами запускався й зараз його не чекаємо.
pub fn forget() {
    if HELPER_RAN.load(Ordering::Relaxed) && !with_page(|p| p.elevating) {
        helperfile::remove_stale(PREFIX);
    }
}

/// Тіло процесу з правами (`Opti.exe --health-elevated <файл> [--restore-point]`):
/// за потреби створює точку відновлення, збирає детальне, пише JSON і виходить.
/// `Err` — результату не записано: процес завершується з помилкою.
pub fn run_helper(file: &str, restore_point: bool) -> std::io::Result<()> {
    let path = Path::new(file);
    if !helperfile::helper_file_ok(path, PREFIX) {
        state::log(&format!("health: helper refused the file {file}"));
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let created = restore_point.then(health::create_point);
    let details = Details { created, ..health::details() };
    tweakstate::write_new(path, &serde_json::to_string(&details)?)
}

/// Запускає процес з правами й чекає на нього. Блокує — лише з фонового потоку.
fn run_elevated(restore_point: bool) -> Elevated {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    HELPER_RAN.store(true, Ordering::Relaxed);
    helperfile::remove_stale(PREFIX);
    let file = helperfile::temp_file(
        &std::env::temp_dir(),
        PREFIX,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed),
    );
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut params = format!("{FLAG} \"{}\"", file.to_string_lossy());
    if restore_point {
        params.push(' ');
        params.push_str(RESTORE_POINT);
    }
    let timeout = if restore_point { POINT_TIMEOUT_MS } else { ELEVATED_TIMEOUT_MS };
    // Файл видаляється в будь-якому разі, навіть зіпсований (ruling 10).
    let (launch, text) = tweakstate::ask_helper(&file, || system::launch_elevated(&exe, &params, timeout));
    state::log(&format!("health: elevated {launch:?}"));
    elevated_of(launch, text.as_deref())
}

/// Підсумок запуску й прочитаний файл → підсумок процесу з правами.
fn elevated_of(launch: Launch, text: Option<&str>) -> Elevated {
    match launch {
        Launch::Exited(0) => text.and_then(model::parse_details).map_or(Elevated::Failed, Elevated::Got),
        // «Скасовано» — лише відмова в UAC; інший збій запуску — «не вдалося».
        Launch::Cancelled => Elevated::Cancelled,
        Launch::Failed(_) | Launch::Exited(_) => Elevated::Failed,
    }
}

/// Почати дію з правами: друга, поки триває перша, не починається.
fn begin(busy_key: &'static str) -> bool {
    let started = with_page(|p| {
        if p.elevating {
            return false;
        }
        p.elevating = true;
        p.status = Some(Status::new(busy_key, Tone::Neutral));
        true
    });
    if started {
        crate::ui::refresh_health();
    }
    started
}

/// Робота в потоці `opti-health-elevated`; підсумок — у потоці інтерфейсу.
fn spawn_elevated(work: impl FnOnce() -> Elevated + Send + 'static, point: bool) {
    let spawned = std::thread::Builder::new().name("opti-health-elevated".into()).spawn(move || {
        let result = work();
        let _ = slint::invoke_from_event_loop(move || finish(result, point));
    });
    if spawned.is_err() {
        finish(Elevated::Failed, point);
    }
}

/// «Показати детальніше».
fn more() {
    if begin("health.more_working") {
        spawn_elevated(|| run_elevated(false), false);
    }
}

/// «Створити» точку відновлення: з правами — тут-таки у фоновому потоці, без прав — через UAC (ruling 6).
fn create_point() {
    if !begin("health.point_working") {
        return;
    }
    if system::is_admin() {
        spawn_elevated(
            || {
                let created = health::create_point();
                Elevated::Got(Details { created: Some(created), ..health::details() })
            },
            true,
        );
    } else {
        spawn_elevated(|| run_elevated(true), true);
    }
}

fn finish(result: Elevated, point: bool) {
    with_page(|p| {
        p.elevating = false;
        p.status = match result {
            Elevated::Cancelled => Some(Status::new("health.cancelled", Tone::Neutral)),
            Elevated::Failed if point => Some(Status::new("health.point_launch_failed", Tone::Warn)),
            Elevated::Failed => Some(Status::new("health.more_failed", Tone::Warn)),
            Elevated::Got(details) => {
                let status = if point { Some(point_status(details.created)) } else { None };
                p.set_details(details);
                status
            }
        };
    });
    crate::ui::refresh_health();
}

fn point_status(created: Option<Created>) -> Status<Tone> {
    match created {
        Some(Created::Done) => Status::new("health.point_done", Tone::Ok),
        // Не «створено» і не помилка: Windows прийняла запит, але точки ми не побачили.
        Some(Created::Unconfirmed) => Status::new("health.point_unconfirmed", Tone::Neutral),
        Some(Created::Skipped) => Status::new("health.point_skipped", Tone::Ok),
        Some(Created::Failed(code)) => {
            Status::new("health.point_failed", Tone::Warn).with("code", Arg::Text(code.to_string()))
        }
        None => Status::new("health.more_failed", Tone::Warn),
    }
}

fn open_target(target: &str) {
    let what = match target {
        "defender" => "windowsdefender:",
        "firewall" => "firewall.cpl",
        "uac" => "UserAccountControlSettings.exe",
        _ => return,
    };
    if !system::open(what) {
        state::log(&format!("health: could not open {what}"));
    }
}

pub fn connect(ui: &MainWindow) {
    let g = ui.global::<Health>();
    g.on_refresh(refresh);
    g.on_more(more);
    g.on_create_point(create_point);
    g.on_open_target(|target| open_target(&target));
}

/// Підставні дані для знімка (ruling 9).
#[derive(Deserialize)]
struct Sample {
    snapshot: Snapshot,
    details: Option<Details>,
}

/// Знімок (`--screenshot`): дані одразу, без потоків. `OPTI_SCREENSHOT_HEALTH=<файл.json>` —
/// підставні `{"snapshot": …, "details": …}` (ruling 9), інакше — справжнє основне цього ПК.
pub fn screenshot_load() {
    let sample = std::env::var_os("OPTI_SCREENSHOT_HEALTH")
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Sample>(&text).ok());
    let (snapshot, details) = match sample {
        Some(sample) => (sample.snapshot, sample.details),
        None => (health::collect(), system::is_admin().then(health::details)),
    };
    with_page(|p| {
        p.snapshot = Some(snapshot);
        p.details = details;
        p.collected = Some(Instant::now());
    });
}

/// Усе, що показують картки, — уже перекладене.
#[derive(Default)]
struct View {
    summary: String,
    summary_level: &'static str,
    issues: Vec<Issue>,
    security: Vec<Line>,
    disks: Vec<Line>,
    devices: Vec<Line>,
    problems: Vec<Problem>,
    gpus: Vec<Line>,
    points: Vec<Line>,
    boots: Vec<Line>,
    system: Vec<Line>,
    disks_note: String,
    points_note: String,
    boot_note: String,
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Health>();
    let admin = system::is_admin();
    let (view, ready, collecting, elevating, status) = with_page(|p| {
        let view = p.snapshot.as_ref().map(|s| view(s, p.details.as_ref(), admin)).unwrap_or_default();
        (view, p.snapshot.is_some(), p.collecting, p.elevating, p.status.clone())
    });
    g.set_state(if ready { "ready" } else { "checking" }.into());
    g.set_refreshing(ready && collecting);
    g.set_admin(admin);
    g.set_elevating(elevating);
    let tone = status.as_ref().map(|s| s.tone);
    g.set_status(status.as_ref().map(Status::text).unwrap_or_default().into());
    g.set_status_ok(tone.is_none_or(|t| t == Tone::Ok));
    g.set_status_neutral(tone == Some(Tone::Neutral));
    g.set_summary(view.summary.into());
    g.set_summary_level(view.summary_level.into());
    ISSUES.with(|m| bind(m, view.issues, || g.get_issues(), |v| g.set_issues(v)));
    SECURITY.with(|m| bind(m, view.security, || g.get_security(), |v| g.set_security(v)));
    DISKS.with(|m| bind(m, view.disks, || g.get_disks(), |v| g.set_disks(v)));
    DEVICES.with(|m| bind(m, view.devices, || g.get_devices(), |v| g.set_devices(v)));
    PROBLEMS.with(|m| bind(m, view.problems, || g.get_problems(), |v| g.set_problems(v)));
    GPUS.with(|m| bind(m, view.gpus, || g.get_gpus(), |v| g.set_gpus(v)));
    POINTS.with(|m| bind(m, view.points, || g.get_points(), |v| g.set_points(v)));
    BOOTS.with(|m| bind(m, view.boots, || g.get_boots(), |v| g.set_boots(v)));
    SYSTEM.with(|m| bind(m, view.system, || g.get_system(), |v| g.set_system(v)));
    g.set_disks_note(view.disks_note.into());
    g.set_points_note(view.points_note.into());
    g.set_boot_note(view.boot_note.into());
}

fn view(snapshot: &Snapshot, details: Option<&Details>, admin: bool) -> View {
    let findings = model::evaluate(snapshot, details);
    let fix = model::to_fix(&findings);
    let verdict = model::verdict(&findings);
    let mut v = View {
        summary: match verdict {
            Verdict::Fix(n, _) => i18n::tv(things_key(n), &[("n", &n.to_string())]),
            Verdict::Unchecked(n) => i18n::tv("health.unchecked", &[("n", &n.to_string())]),
            Verdict::AllOk => i18n::t("health.all_ok"),
        },
        summary_level: match verdict {
            Verdict::Fix(_, level) => level_name(level),
            Verdict::Unchecked(_) => "unknown",
            Verdict::AllOk => "ok",
        },
        issues: fix.iter().copied().map(issue).collect(),
        ..View::default()
    };
    let of = |card: Card| findings.iter().filter(move |f| f.card == card);

    v.security = of(Card::Security).map(line).collect();

    // Знахідки дисків ідуть у порядку списку дисків (одна на диск) або одна «не вдалося перевірити».
    let disks: Vec<&Finding> = of(Card::Disks).collect();
    v.disks = match snapshot.disks.as_deref() {
        Some(list) if list.len() == disks.len() => {
            list.iter().zip(disks).map(|(disk, f)| disk_line(disk, f, details)).collect()
        }
        _ => disks.into_iter().map(line).collect(),
    };

    v.devices = of(Card::Devices).map(line).collect();
    v.problems = snapshot.problems.iter().flatten().map(problem).collect();
    v.gpus = snapshot.gpus.iter().map(gpu_line).collect();
    v.system = of(Card::System).map(line).collect();

    // Без детального: без прав — примітка, з правами воно ще збирається разом з основним.
    let note = |missing: bool| {
        if details.is_none() && !admin {
            i18n::t("health.admin_note")
        } else if missing {
            i18n::t("health.read_failed")
        } else {
            String::new()
        }
    };
    v.disks_note = note(false);
    v.points_note = note(details.is_some_and(|d| d.points.is_none()));
    v.boot_note = note(details.is_some_and(|d| d.boots.is_none()));
    if let Some(points) = details.and_then(|d| d.points.as_ref()) {
        v.points = if points.is_empty() {
            vec![info(i18n::t("health.no_points"), String::new())]
        } else {
            let title =
                |p: &model::Point| if p.description.is_empty() { "—".to_string() } else { p.description.clone() };
            points.iter().take(POINTS_SHOWN).map(|p| Line { name: true, ..info(title(p), p.created.clone()) }).collect()
        };
    }
    if let Some(boots) = details.and_then(|d| d.boots.as_ref()) {
        v.boots = if boots.is_empty() {
            vec![info(i18n::t("health.no_boots"), String::new())]
        } else {
            boots
                .iter()
                .map(|b| info(i18n::tv("health.boot_x", &[("when", &b.when), ("secs", &seconds(b.ms))]), String::new()))
                .collect()
        };
    }
    v
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Warn => "warn",
        Level::Bad => "bad",
        Level::Unknown => "unknown",
        Level::Info => "info",
    }
}

fn card_name(card: Card) -> &'static str {
    match card {
        Card::Security => "security",
        Card::Disks => "disks",
        Card::Devices => "devices",
        Card::Restore => "restore",
        Card::Boot => "boot",
        Card::System => "system",
    }
}

fn open_name(open: Option<Open>) -> &'static str {
    match open {
        Some(Open::Defender) => "defender",
        Some(Open::Firewall) => "firewall",
        Some(Open::Uac) => "uac",
        None => "",
    }
}

fn button_key(open: Open) -> &'static str {
    match open {
        Open::Defender => "health.win_security",
        Open::Firewall => "health.firewall",
        Open::Uac => "health.uac_btn",
    }
}

/// Заголовок, текст і короткий заголовок для зведення. Профілі брандмауера в `vars` — ключі
/// через «,»: перекладаємо кожен.
fn texts(f: &Finding) -> (String, String, String) {
    let vars: Vec<(&str, String)> = f
        .vars
        .iter()
        .map(|(name, value)| match *name {
            "profiles" => (*name, value.split(',').map(i18n::t).collect::<Vec<_>>().join(", ")),
            _ => (*name, value.clone()),
        })
        .collect();
    let vars: Vec<(&str, &str)> = vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
    let tr = |key: &str| if key.is_empty() { String::new() } else { i18n::tv(key, &vars) };
    let title = tr(f.title);
    let chip = if f.chip.is_empty() { title.clone() } else { tr(f.chip) };
    (title, tr(f.text), chip)
}

/// Рядок картки зі знахідки; кнопка — лише там, де є що вмикати (жовте чи червоне).
fn line(f: &Finding) -> Line {
    let (title, text, _) = texts(f);
    let open = f.open.filter(|_| matches!(f.level, Level::Warn | Level::Bad));
    Line {
        level: level_name(f.level).into(),
        title: title.into(),
        text: text.into(),
        button: open.map(|o| i18n::t(button_key(o))).unwrap_or_default().into(),
        open: open_name(open).into(),
        name: matches!(f.title, "health.av_title" | "health.disk_t"),
    }
}

/// Пункт зведення: короткий заголовок, що називає проблему («Диск X несправний», а не «X»).
fn issue(f: &Finding) -> Issue {
    Issue {
        title: texts(f).2.into(),
        level: level_name(f.level).into(),
        card: card_name(f.card).into(),
        open: open_name(f.open).into(),
    }
}

fn info(title: String, text: String) -> Line {
    Line {
        level: "info".into(),
        title: title.into(),
        text: text.into(),
        button: "".into(),
        open: "".into(),
        name: false,
    }
}

/// Диск: стан зі знахідки, під назвою — тип, шина й обсяг, з детальним — лічильники надійності.
fn disk_line(disk: &Disk, f: &Finding, details: Option<&Details>) -> Line {
    let mut row = line(f);
    let reliability = details.and_then(|d| d.reliability_of(disk));
    let mut parts = vec![disk_kind(disk.media, disk.bus, (disk.size > 0).then(|| bytes(disk.size)))];
    if let Some(r) = reliability {
        let mut more = Vec::new();
        if let Some(wear) = r.wear {
            more.push(i18n::tv("health.disk_wear", &[("n", &wear.to_string())]));
        }
        if let Some(temperature) = r.temperature {
            more.push(i18n::tv("health.disk_temp", &[("n", &temperature.to_string())]));
        }
        if let Some(hours) = r.hours {
            more.push(i18n::tv("health.disk_hours", &[("n", &count(u64::from(hours)))]));
        }
        if r.read_errors.is_some() || r.write_errors.is_some() {
            let n = |v: Option<u64>| v.map_or_else(|| "—".to_string(), |v| v.to_string());
            more.push(i18n::tv("health.disk_errors", &[("read", &n(r.read_errors)), ("write", &n(r.write_errors))]));
        }
        parts.push(more.join(" · "));
    }
    parts.push(row.text.to_string());
    parts.retain(|p| !p.is_empty());
    row.text = parts.join("\n").into();
    row
}

/// «SSD · NVMe · 931.5 ГБ»; невідомі тип і шина пропускаються.
fn disk_kind(media: Media, bus: Bus, size: Option<String>) -> String {
    let media = match media {
        Media::Ssd => Some("SSD"),
        Media::Hdd => Some("HDD"),
        Media::Unknown => None,
    };
    let bus = match bus {
        Bus::Nvme => Some("NVMe"),
        Bus::Sata => Some("SATA"),
        Bus::Usb => Some("USB"),
        Bus::Other => None,
    };
    let size = size.as_deref();
    [media, bus, size].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// «Realtek Audio» і « — драйвер не встановлено»; без назви — «Невідомий пристрій».
fn problem(p: &model::Problem) -> Problem {
    let code = p.code.to_string();
    let name = if p.name.trim().is_empty() { i18n::t("health.unknown_device") } else { p.name.clone() };
    let reason = format!(" — {}", i18n::tv(model::problem_key(p.code), &[("code", &code)]));
    Problem { name: name.into(), reason: reason.into() }
}

/// The card and its driver. A broken card is reported once, by the list of problem devices above.
fn gpu_line(gpu: &model::Gpu) -> Line {
    let text = match (gpu.version.is_empty(), gpu.date) {
        (true, _) => String::new(),
        (false, Some(date)) => {
            i18n::tv("health.gpu_x", &[("version", &gpu.version), ("date", &model::date_text(date))])
        }
        (false, None) => i18n::tv("health.gpu_v", &[("version", &gpu.version)]),
    };
    Line { name: true, ..info(i18n::tv("health.gpu_t", &[("name", &gpu.name)]), text) }
}

/// Секунди з однією цифрою після коми: 14 230 мс → «14.2».
fn seconds(ms: u32) -> String {
    seconds_in(ms, i18n::language())
}

fn seconds_in(ms: u32, lang: &str) -> String {
    decimal_in(&format!("{:.1}", f64::from(ms) / 1000.0), lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_is_not_started_while_it_runs() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let first = claim(&FLAG).expect("free");
        assert!(claim(&FLAG).is_none(), "taken");
        assert!(claim(&FLAG).is_none(), "a refused claim must not free it");
        drop(first);
        assert!(claim(&FLAG).is_some(), "free again once the stage ended");
    }

    #[test]
    fn only_a_declined_prompt_is_cancelled() {
        assert!(matches!(elevated_of(Launch::Cancelled, None), Elevated::Cancelled));
        assert!(matches!(elevated_of(Launch::Failed(2), None), Elevated::Failed));
        assert!(matches!(elevated_of(Launch::Exited(0), None), Elevated::Failed));
        assert!(matches!(elevated_of(Launch::Exited(0), Some("{")), Elevated::Failed));
        let text = serde_json::to_string(&Details {
            version: model::DETAILS_VERSION,
            reliability: vec![],
            points: None,
            boots: None,
            created: None,
        })
        .expect("серіалізація");
        assert!(matches!(elevated_of(Launch::Exited(0), Some(&text)), Elevated::Got(_)));
        assert!(matches!(elevated_of(Launch::Exited(1), Some(&text)), Elevated::Failed));
    }

    #[test]
    fn unconfirmed_point_is_neutral() {
        let status = point_status(Some(Created::Unconfirmed));
        assert_eq!(status.text_in("en"), i18n::tl("en", "health.point_unconfirmed"));
        assert!(status.tone == Tone::Neutral);
    }

    #[test]
    fn unnamed_problem_device_has_a_name() {
        for name in ["", "  "] {
            assert_eq!(problem(&model::Problem { name: name.into(), code: 28 }).name, i18n::t("health.unknown_device"));
        }
        let audio = problem(&model::Problem { name: "Audio".into(), code: 28 });
        assert!(audio.name == "Audio" && audio.reason.starts_with(" — "), "{audio:?}");
    }

    #[test]
    fn chips_name_the_problem() {
        let mut s = Snapshot::default();
        s.security.antivirus = Some(vec![model::Product { name: "Defender".into(), state: 0x1010 }]);
        s.disks = Some(vec![Disk {
            device_id: "0".into(),
            unique_id: String::new(),
            name: "Samsung".into(),
            media: Media::Ssd,
            bus: Bus::Nvme,
            size: 1,
            health: model::DiskHealth::Unhealthy,
        }]);
        let findings = model::evaluate(&s, None);
        let chip = |title: &str| issue(findings.iter().find(|f| f.title == title).expect("знахідка")).title.to_string();
        assert_eq!(chip("health.av_title"), i18n::t("health.av_stale_c"));
        assert_eq!(chip("health.disk_t"), i18n::tv("health.disk_bad_c", &[("name", "Samsung")]));
        // Заголовок, що вже називає проблему, лишається.
        s.security.antivirus = Some(vec![]);
        let findings = model::evaluate(&s, None);
        let off = issue(findings.iter().find(|f| f.title == "health.av_off_t").expect("знахідка"));
        assert_eq!(off.title.to_string(), i18n::t("health.av_off_t"));
    }

    #[test]
    fn disk_kind_skips_unknown_parts() {
        assert_eq!(disk_kind(Media::Ssd, Bus::Nvme, Some("1 ТБ".into())), "SSD · NVMe · 1 ТБ");
        assert_eq!(disk_kind(Media::Unknown, Bus::Usb, None), "USB");
        assert_eq!(disk_kind(Media::Unknown, Bus::Other, None), "");
    }

    #[test]
    fn boot_seconds_have_one_decimal() {
        assert_eq!(seconds_in(14_230, "en"), "14.2");
        assert_eq!(seconds_in(9_000, "en"), "9.0");
        assert_eq!(seconds_in(14_230, "uk"), "14,2");
    }

    #[test]
    fn sample_for_screenshots_parses() {
        let text = include_str!("../../../docs/screenshots/health-sample.json");
        let sample: Sample = serde_json::from_str(text).expect("зразок читається");
        let details = sample.details.expect("зразок з детальним");
        assert_eq!(details.version, model::DETAILS_VERSION);
        assert_eq!(details.points.map(|p| p.len()), Some(2));
        assert_eq!(details.boots.map(|b| b.len()), Some(3));
        assert_eq!(sample.snapshot.problems.map(|p| p.len()), Some(1));
    }
}
