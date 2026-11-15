//! Вкладка «Процеси»: хто навантажує комп'ютер просто зараз, і завершення програм.
//!
//! Виміри робить окремий потік, і лише поки вкладку видно. Коли вікно закрите або
//! відкрита інша вкладка, потік спить на умовній змінній — 0 % процесора.

use crate::models::bind;
use crate::{state, MainWindow, ProcRow, Procs};
use opti_core::i18n;
use opti_core::system::format::{bytes, one_decimal};
use opti_core::system::procs::{self as core, is_protected_name, Group, Sort, Table};
use opti_win::metrics::{self, Memory};
use opti_win::procs::{self, Ended};
use opti_win::system;
use slint::{ComponentHandle, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

/// Скільки чекати, поки завершені процеси зникнуть.
const END_WAIT_MS: u32 = 3000;

/// Останній вимір: пише потік вимірів, читає інтерфейс.
#[derive(Default)]
struct Measured {
    groups: Vec<Group>,
    /// Опис файлу за шляхом exe; порожній — опису немає. Читається один раз на шлях.
    names: HashMap<String, String>,
    memory: Option<Memory>,
}

#[derive(Default)]
struct Wake {
    /// Вкладку видно.
    on: bool,
    /// Виміряти зараз, не чекаючи інтервалу (після завершення програми).
    now: bool,
    /// Вкладку відкрили наново: почати виміри спочатку, старий вимір не показувати.
    fresh: bool,
}

struct Watch {
    state: Mutex<Wake>,
    wake: Condvar,
}

/// Програма, яку збираються завершити: процеси — ті, що були на момент кліку.
struct Pending {
    key: String,
    title: String,
    pids: Vec<(u32, u64)>,
}

thread_local! {
    static ROWS: Rc<VecModel<ProcRow>> = Rc::new(VecModel::default());
    /// Ключі в показаному зараз порядку — щоб заморозити його під курсором.
    static ORDER: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static SORT: Cell<Sort> = const { Cell::new(Sort::Cpu) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    /// Підсумок завершення: (текст, тон — `ok`, `warn` чи порожній). Порожній текст — підзаголовок.
    static STATUS: RefCell<(String, &'static str)> = const { RefCell::new((String::new(), "")) };
}

static WATCH: OnceLock<Watch> = OnceLock::new();

fn measured() -> MutexGuard<'static, Measured> {
    static MEASURED: OnceLock<Mutex<Measured>> = OnceLock::new();
    MEASURED.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn watch_state() -> &'static Watch {
    WATCH.get_or_init(|| {
        std::thread::Builder::new().name("opti-procs".into()).spawn(sampler).ok();
        Watch { state: Mutex::new(Wake::default()), wake: Condvar::new() }
    })
}

fn wake_state(w: &Watch) -> MutexGuard<'_, Wake> {
    w.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Вмикає або присипляє виміри. Вмикати — коли вкладку видно. Потік створюється
/// лише при першому ввімкненні.
pub fn watch(on: bool) {
    if !on && WATCH.get().is_none() {
        return;
    }
    let w = watch_state();
    wake_state(w).on = on;
    w.wake.notify_all();
}

/// Виміряти одразу, не чекаючи інтервалу.
fn measure_now() {
    if let Some(w) = WATCH.get() {
        wake_state(w).now = true;
        w.wake.notify_all();
    }
}

fn sampler() {
    let w = watch_state();
    let own = std::process::id();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    loop {
        {
            let mut s = wake_state(w);
            while !s.on {
                s = w.wake.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            s.now = false;
            s.fresh = false;
        }
        // Після паузи все наново: інакше перший вимір усереднив би весь час сну.
        let interval = crate::home::tier().interval() * 2;
        let mut table = Table::default();
        let mut last: Option<Instant> = None;
        // Перший знімок лише запам'ятовує час процесора: його відсотки — нулі, і список
        // переставився б із другим виміром. Показуємо з другого — через пів інтервалу.
        let mut pause = interval / 2;
        loop {
            let publish = last.is_some();
            measure(&mut table, &mut last, cores, own, publish);
            if publish {
                let _ = slint::invoke_from_event_loop(crate::ui::refresh_procs);
            }
            let s = wake_state(w);
            let (mut s, _) =
                w.wake.wait_timeout_while(s, pause, |s| s.on && !s.now && !s.fresh).unwrap_or_else(|e| e.into_inner());
            if !s.on || s.fresh {
                break;
            }
            s.now = false;
            pause = interval;
        }
    }
}

/// Знімок процесів; `publish` — показати його (інакше лише заготовка для наступного).
fn measure(table: &mut Table, last: &mut Option<Instant>, cores: u32, own: u32, publish: bool) {
    let now = Instant::now();
    let samples = procs::snapshot();
    let elapsed = last.map_or(0, |t| (now - t).as_nanos() / 100) as u64;
    *last = Some(now);
    let groups = table.update(&samples, elapsed, cores, own);
    if !publish {
        return;
    }
    let missing: Vec<String> = {
        let m = measured();
        groups.iter().filter_map(|g| g.path.clone()).filter(|p| !m.names.contains_key(p)).collect()
    };
    // Опис читається з файлу — поза замком, щоб не затримувати інтерфейс.
    let described: Vec<(String, String)> = missing
        .into_iter()
        .map(|path| {
            let name = procs::file_description(&path).unwrap_or_default();
            (path, name)
        })
        .collect();
    let memory = metrics::memory();
    let mut m = measured();
    m.names.extend(described);
    // Поки вимірювали, вкладку відкрили наново (`open` уже все очистив): вимір застарів.
    if WATCH.get().is_some_and(|w| wake_state(w).fresh) {
        return;
    }
    m.groups = groups;
    m.memory = memory;
}

/// Назва програми: опис файлу, інакше ім'я файлу зі шляху без розширення (у його регістрі),
/// інакше ключ без `.exe`.
fn title(g: &Group, names: &HashMap<String, String>) -> String {
    let path = g.path.as_deref();
    path.and_then(|p| names.get(p))
        .filter(|n| !n.is_empty())
        .cloned()
        .or_else(|| path.and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| g.key.strip_suffix(".exe").unwrap_or(&g.key).to_string())
}

/// Чи можна завершити: не захищена, і хоч один процес відкрився при вимірі (відомий час
/// створення). Решту `terminate` однаково не чіпає — кнопка була б обіцянкою, якої не виконати.
fn can_end(g: &Group) -> bool {
    !g.protected && g.pids.iter().any(|&(_, created)| created != 0)
}

fn row(g: &Group, top_memory: u64, names: &HashMap<String, String>) -> ProcRow {
    let title = title(g, names);
    let base = g.path.clone().unwrap_or_else(|| format!("PID {}", g.pids.first().map_or(0, |p| p.0)));
    let sub = if g.protected { format!("{} · {base}", i18n::t("procs.protected")) } else { base };
    // Процес не відкрився (чужий чи захищений системою): процесор і пам'ять невідомі.
    let known = g.path.is_some() || g.memory > 0;
    let unknown = || "—".to_string();
    ProcRow {
        key: g.key.as_str().into(),
        letter: title.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default().into(),
        title: title.into(),
        sub: sub.into(),
        count: if g.pids.len() > 1 { format!("×{}", g.pids.len()) } else { String::new() }.into(),
        cpu_text: if known { format!("{}%", one_decimal(g.cpu)) } else { unknown() }.into(),
        // ×2 — щоб невеликі значення було видно.
        cpu_share: ((g.cpu * 2.0).min(100.0) / 100.0) as f32,
        mem_text: if known { bytes(g.memory) } else { unknown() }.into(),
        mem_share: (g.memory as f64 / top_memory.max(1) as f64) as f32,
        protected: g.protected,
        can_open: g.path.is_some(),
        can_end: can_end(g),
    }
}

/// Рядки списку в потрібному порядку й ключі цього порядку. `frozen` — порядок, показаний
/// зараз (курсор над списком): рядки не переставляються, нові — у кінці. `names` — опис
/// файлу за шляхом exe; порожній опис — назва з імені файлу.
pub fn rows(
    mut groups: Vec<Group>,
    sort: Sort,
    frozen: Option<&[String]>,
    names: &HashMap<String, String>,
) -> (Vec<String>, Vec<ProcRow>) {
    core::sort(&mut groups, sort, |g| title(g, names));
    if let Some(order) = frozen {
        groups = core::keep_order(groups, order);
    }
    let top = groups.iter().map(|g| g.memory).max().unwrap_or(0);
    let rows = groups.iter().map(|g| row(g, top, names)).collect();
    (groups.into_iter().map(|g| g.key).collect(), rows)
}

/// Викликається при відкритті вкладки: старий підсумок і незакритий діалог не потрібні, а
/// старий список не показується — інакше він переставився б із першим новим виміром. Поки
/// нового виміру немає, сторінка показує «Вимірюю…» і «—» у картках.
pub fn open(ui: Option<&MainWindow>) {
    STATUS.with(|s| s.borrow_mut().0.clear());
    PENDING.with(|p| p.borrow_mut().take());
    // Спершу позначка для потоку вимірів, потім очищення: вимір, що саме йде, уже не запишеться.
    if let Some(w) = WATCH.get() {
        wake_state(w).fresh = true;
        w.wake.notify_all();
    }
    {
        let mut m = measured();
        m.groups.clear();
        m.memory = None;
    }
    ORDER.with(|o| o.borrow_mut().clear());
    if let Some(ui) = ui {
        ui.global::<Procs>().set_hovering(false);
    }
}

pub fn connect(ui: &MainWindow) {
    let g = ui.global::<Procs>();
    g.on_set_sort(|by| {
        SORT.set(if by == "memory" { Sort::Memory } else { Sort::Cpu });
        crate::ui::refresh_procs();
    });
    g.on_ask_end(|key| ask_end(&key));
    g.on_confirm_end(confirm_end);
    g.on_cancel_end(|| {
        PENDING.with(|p| p.borrow_mut().take());
        crate::ui::refresh_procs();
    });
    g.on_open_folder(|key| {
        let path = measured().groups.iter().find(|g| g.key == key.as_str()).and_then(|g| g.path.clone());
        if let Some(path) = path {
            system::reveal(&path);
        }
    });
}

fn ask_end(key: &str) {
    let pending = {
        let m = measured();
        let Some(g) = m.groups.iter().find(|g| g.key == key) else { return };
        if !can_end(g) {
            return;
        }
        Pending { key: g.key.clone(), title: title(g, &m.names), pids: g.pids.clone() }
    };
    PENDING.with(|p| *p.borrow_mut() = Some(pending));
    crate::ui::refresh_procs();
}

fn confirm_end() {
    let Some(p) = PENDING.with(|p| p.borrow_mut().take()) else { return };
    crate::ui::refresh_procs();
    // Ще раз: системне й саму Opti не завершуємо, хоч би що було в діалозі.
    let own = std::process::id();
    if is_protected_name(&p.key) || p.pids.iter().any(|&(pid, _)| pid == own || pid == 0 || pid == 4) {
        return;
    }
    std::thread::spawn(move || {
        let ended = procs::terminate(&p.pids, END_WAIT_MS);
        let _ = slint::invoke_from_event_loop(move || finished(&p, ended));
    });
}

/// Підсумок завершення: текст і тон (`ok`, `warn` або порожній — нейтральний).
fn outcome(name: &str, ended: Ended) -> (String, &'static str) {
    let name = [("name", name)];
    if ended.denied > 0 {
        (i18n::t("procs.err.admin"), "warn")
    } else if ended.failed > 0 {
        (i18n::tv("procs.err.other", &name), "warn")
    } else if ended.ended == 0 {
        // Ніхто не відмовив, але й завершувати не було кого: програма закрилась сама.
        (i18n::tv("procs.closed", &name), "")
    } else {
        (i18n::tv("procs.ended", &name), "ok")
    }
}

fn finished(p: &Pending, ended: Ended) {
    state::log(&format!("procs: end {} -> {ended:?}", p.key));
    let status = outcome(&p.title, ended);
    STATUS.with(|s| *s.borrow_mut() = status);
    measure_now();
    crate::ui::refresh_procs();
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Procs>();
    let sort = SORT.get();
    // Порядок стоїть, поки курсор над списком або відкрито діалог підтвердження.
    let dialog = PENDING.with(|p| p.borrow().is_some());
    let frozen = (g.get_hovering() || dialog).then(|| ORDER.with(|o| o.borrow().clone()));
    let (order, list, processes, cpu, memory) = {
        let m = measured();
        let processes: usize = m.groups.iter().map(|g| g.pids.len()).sum();
        let cpu: f64 = m.groups.iter().map(|g| g.cpu).sum();
        let (order, list) = rows(m.groups.clone(), sort, frozen.as_deref(), &m.names);
        (order, list, processes, cpu, m.memory)
    };
    ORDER.with(|o| *o.borrow_mut() = order);
    ROWS.with(|m| bind(m, list, || g.get_rows(), |v| g.set_rows(v)));
    g.set_sort(if sort == Sort::Memory { "memory" } else { "cpu" }.into());
    g.set_process_count(if processes == 0 { "—".into() } else { processes.to_string() }.into());
    g.set_cpu_total(if processes == 0 { "—".into() } else { format!("{:.0}%", cpu.min(100.0)) }.into());
    g.set_mem_total(memory.map_or_else(|| "—".into(), |m| format!("{:.0}%", m.used_pct)).into());
    g.set_mem_detail(
        memory
            .map(|m| i18n::tv("home.ram.of", &[("used", &bytes(m.total - m.available)), ("total", &bytes(m.total))]))
            .unwrap_or_default()
            .into(),
    );
    let (status, tone) = STATUS.with(|s| s.borrow().clone());
    g.set_status(status.into());
    g.set_status_tone(tone.into());
    PENDING.with(|p| {
        let p = p.borrow();
        g.set_confirm_key(p.as_ref().map(|p| p.key.clone()).unwrap_or_default().into());
        if let Some(p) = p.as_ref() {
            g.set_confirm_title(i18n::tv("procs.confirm.title", &[("name", &p.title)]).into());
            g.set_confirm_text(i18n::tv("procs.confirm.text", &[("n", &p.pids.len().to_string())]).into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::i18n;

    fn g(key: &str, path: Option<&str>, pids: usize, cpu: f64, memory: u64) -> Group {
        Group {
            key: key.into(),
            path: path.map(String::from),
            pids: (0..pids as u32).map(|i| (100 + i, 1)).collect(),
            cpu,
            memory,
            protected: false,
        }
    }

    fn keys(rows: &[ProcRow]) -> Vec<String> {
        rows.iter().map(|r| r.key.to_string()).collect()
    }

    #[test]
    fn sorted_unless_the_order_is_frozen() {
        let groups = || vec![g("a.exe", None, 1, 1.0, 30), g("b.exe", None, 1, 9.0, 10), g("c.exe", None, 1, 5.0, 20)];
        let names = HashMap::new();
        let (order, r) = rows(groups(), Sort::Cpu, None, &names);
        assert_eq!(keys(&r), ["b.exe", "c.exe", "a.exe"]);
        assert_eq!(order, ["b.exe", "c.exe", "a.exe"]);
        let (_, r) = rows(groups(), Sort::Memory, None, &names);
        assert_eq!(keys(&r), ["a.exe", "c.exe", "b.exe"]);
        // Порядок заморожено: «d» зник, «b» новий — у кінці.
        let frozen = ["c.exe".to_string(), "d.exe".to_string(), "a.exe".to_string()];
        let (order, r) = rows(groups(), Sort::Cpu, Some(&frozen), &names);
        assert_eq!(keys(&r), ["c.exe", "a.exe", "b.exe"]);
        assert_eq!(order, ["c.exe", "a.exe", "b.exe"]);
    }

    #[test]
    fn title_is_the_description_or_the_file_name() {
        let names = HashMap::from([(r"C:\Apps\code.exe".to_string(), "Visual Studio Code".to_string())]);
        let groups =
            vec![g("code.exe", Some(r"C:\Apps\code.exe"), 3, 0.0, 2), g("tool.exe", Some(r"C:\tool.exe"), 1, 0.0, 1)];
        let (_, r) = rows(groups, Sort::Memory, None, &names);
        assert_eq!(r[0].title, "Visual Studio Code");
        assert_eq!(r[0].letter, "V");
        assert_eq!(r[0].count, "×3");
        assert_eq!(r[0].sub, r"C:\Apps\code.exe");
        assert!(r[0].can_open);
        assert_eq!(r[1].title, "tool");
        assert_eq!(r[1].count, "");
    }

    #[test]
    fn protected_and_unopened_groups_are_marked() {
        let mut system = g("svchost.exe", None, 2, 0.0, 0);
        system.protected = true;
        let (_, r) = rows(vec![system], Sort::Cpu, None, &HashMap::new());
        assert!(r[0].protected);
        assert!(!r[0].can_open);
        assert_eq!(r[0].sub, format!("{} · PID 100", i18n::t("procs.protected")));
    }

    #[test]
    fn unopened_group_shows_dashes_and_cannot_be_ended() {
        // Чужий процес: Toolhelp дав лише ім'я й pid, час створення невідомий.
        let mut foreign = g("secret.exe", None, 2, 0.0, 0);
        foreign.pids = vec![(500, 0), (501, 0)];
        let mut system = g("svchost.exe", Some(r"C:\Windows\System32\svchost.exe"), 1, 0.0, 1);
        system.protected = true;
        let own = g("notepad.exe", Some(r"C:\Windows\notepad.exe"), 1, 0.0, 1);
        let (_, r) = rows(vec![foreign, system, own], Sort::Memory, None, &HashMap::new());
        let by = |k: &str| r.iter().find(|r| r.key == k).expect("рядок є").clone();
        let foreign = by("secret.exe");
        assert_eq!(foreign.cpu_text, "—");
        assert_eq!(foreign.mem_text, "—");
        assert!(!foreign.can_end, "жоден процес не відкрився — завершити не вийде");
        assert!(!foreign.protected, "не захищена, просто недоступна");
        assert!(!by("svchost.exe").can_end);
        assert!(by("notepad.exe").can_end);
    }

    #[test]
    fn fallback_title_is_the_file_stem_in_its_case() {
        let groups = vec![g("myapp.exe", Some(r"C:\Apps\MyApp.exe"), 1, 0.0, 2), g("other.exe", None, 1, 0.0, 1)];
        let (_, r) = rows(groups, Sort::Memory, None, &HashMap::new());
        assert_eq!(r[0].title, "MyApp");
        assert_eq!(r[0].letter, "M");
        assert_eq!(r[1].title, "other");
    }

    #[test]
    fn end_outcome_texts_and_tones() {
        let name = [("name", "Блокнот")];
        let done = Ended { ended: 2, ..Ended::default() };
        assert_eq!(outcome("Блокнот", done), (i18n::tv("procs.ended", &name), "ok"));
        // Нічого не завершено й нічого не відмовило: програма вже закрилась сама.
        assert_eq!(outcome("Блокнот", Ended::default()), (i18n::tv("procs.closed", &name), ""));
        let denied = Ended { ended: 1, denied: 1, ..Ended::default() };
        assert_eq!(outcome("Блокнот", denied), (i18n::t("procs.err.admin"), "warn"));
        let failed = Ended { failed: 1, ..Ended::default() };
        assert_eq!(outcome("Блокнот", failed), (i18n::tv("procs.err.other", &name), "warn"));
    }

    #[test]
    fn bar_shares() {
        let groups = vec![g("a.exe", None, 1, 10.0, 400), g("b.exe", None, 1, 70.0, 100)];
        let (_, r) = rows(groups, Sort::Memory, None, &HashMap::new());
        // Процесор ×2, не більше повної смуги; пам'ять — від найбільшої групи.
        assert!((r[0].cpu_share - 0.2).abs() < 1e-6);
        assert!((r[1].cpu_share - 1.0).abs() < 1e-6);
        assert!((r[0].mem_share - 1.0).abs() < 1e-6);
        assert!((r[1].mem_share - 0.25).abs() < 1e-6);
    }
}
