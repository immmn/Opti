//! "Display" page: resolution and refresh rate with a 15-second trial, scale and HDR.
//!
//! Switching a mode takes a second and Windows sends `WM_DISPLAYCHANGE` to every window while it
//! does, so changes run on a worker thread and the page reads the monitors again afterwards.

use crate::models::bind;
use crate::{screen, Display, MainWindow, MonitorCard, Pick};
use opti_core::display::{self as logic, Mode};
use opti_core::i18n;
use opti_win::display::{self, Monitor};
use opti_win::system;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// How long a new mode waits for "Keep" before it goes back.
const TRIAL_SECS: u32 = 15;
/// HDR calibration app in the Store.
const HDR_CALIBRATION: &str = "ms-windows-store://pdp/?productid=9N7F2SM5D1LR";

struct Trial {
    device: String,
    before: Mode,
    after: Mode,
    left: u32,
}

thread_local! {
    static MONITORS: RefCell<Vec<Monitor>> = const { RefCell::new(Vec::new()) };
    static TRIAL: RefCell<Option<Trial>> = const { RefCell::new(None) };
    static TICK: Timer = Timer::default();
    static BUSY: Cell<bool> = const { Cell::new(false) };
    /// Number of the latest monitor read started off the window thread: only its result is shown.
    static READ: Cell<u32> = const { Cell::new(0) };
    /// Monitor (GDI name) and the translation key of its last failure.
    static ERROR: RefCell<Option<(String, &'static str)>> = const { RefCell::new(None) };
    static PICKER: Cell<i32> = const { Cell::new(-1) };
    static CARDS: Rc<VecModel<MonitorCard>> = Rc::new(VecModel::default());
}

fn reload() {
    MONITORS.with(|m| *m.borrow_mut() = display::monitors());
}

/// The page opens: the monitors as they are now.
pub fn open() {
    ERROR.with(|e| *e.borrow_mut() = None);
    // Fresher than any read still running.
    next_read();
    reload();
}

/// `WM_DISPLAYCHANGE`: monitors came or went, or a mode changed elsewhere.
pub fn changed() {
    crate::home::mark_stale();
    crate::playpage::screens_changed();
    if crate::ui::showing("display") && !BUSY.get() {
        // Right after a mode change Windows answers slowly (40-130 ms): read the monitors off the
        // window thread. A plugged monitor sends several changes; reads can end out of order.
        let read = next_read();
        std::thread::spawn(move || {
            let monitors = display::monitors();
            let _ = slint::invoke_from_event_loop(move || {
                // A change started meanwhile reads the monitors itself when it ends.
                if !BUSY.get() && READ.get() == read {
                    MONITORS.with(|m| *m.borrow_mut() = monitors);
                    crate::ui::refresh();
                }
            });
        });
    }
}

/// Starts a new monitor read; earlier ones still running are dropped when they end.
fn next_read() -> u32 {
    let read = READ.get().wrapping_add(1);
    READ.set(read);
    read
}

fn monitor(index: i32) -> Option<Monitor> {
    MONITORS.with(|m| m.borrow().get(usize::try_from(index).ok()?).cloned())
}

/// Runs `job` on a worker thread, then `done(result)` back on the window thread with fresh monitors.
fn run(job: impl FnOnce() -> bool + Send + 'static, done: impl FnOnce(bool) + Send + 'static) {
    if BUSY.replace(true) {
        return;
    }
    ERROR.with(|e| *e.borrow_mut() = None);
    crate::ui::refresh();
    // The reads of earlier changes are older than this one's.
    next_read();
    std::thread::spawn(move || {
        let ok = job();
        // Read here, not on the window thread: right after a change it takes up to 130 ms.
        let monitors = display::monitors();
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            MONITORS.with(|m| *m.borrow_mut() = monitors);
            done(ok);
            crate::home::mark_stale();
            crate::ui::refresh();
        });
    });
}

fn fail(device: String, key: &'static str) {
    ERROR.with(|e| *e.borrow_mut() = Some((device, key)));
}

/// Tries a mode without writing it to the registry; "Keep" writes it, otherwise it goes back.
fn try_mode(index: i32, mode: Mode) {
    if TRIAL.with(|t| t.borrow().is_some()) {
        return;
    }
    let Some(m) = monitor(index) else { return };
    if mode == m.current {
        return;
    }
    let (device, before) = (m.device.clone(), m.current);
    let job_device = device.clone();
    run(
        move || display::set_mode(&job_device, mode, false),
        move |ok| {
            if !ok {
                fail(device, "display.err.mode");
                return;
            }
            screen::set_trial(Some((device.clone(), before)));
            TRIAL.with(|t| *t.borrow_mut() = Some(Trial { device, before, after: mode, left: TRIAL_SECS }));
            TICK.with(|t| t.start(TimerMode::Repeated, Duration::from_secs(1), tick));
        },
    );
}

fn tick() {
    let expired = TRIAL.with(|t| {
        let mut t = t.borrow_mut();
        match t.as_mut() {
            Some(trial) => {
                trial.left = trial.left.saturating_sub(1);
                trial.left == 0
            }
            None => true,
        }
    });
    if expired {
        go_back();
    } else {
        crate::ui::refresh();
    }
}

fn end_trial() -> Option<Trial> {
    TICK.with(Timer::stop);
    screen::set_trial(None);
    TRIAL.with(|t| t.borrow_mut().take())
}

fn go_back() {
    let Some(trial) = end_trial() else { return };
    let device = trial.device.clone();
    run(move || display::set_mode(&trial.device, trial.before, false), move |ok| {
        if !ok {
            fail(device, "display.err.mode");
        }
    });
}

fn keep() {
    let Some(trial) = end_trial() else { return };
    let device = trial.device.clone();
    run(move || display::save_mode(&trial.device, trial.after), move |ok| {
        if !ok {
            fail(device, "display.err.save");
        }
    });
}

pub fn connect(ui: &MainWindow) {
    let g = ui.global::<Display>();
    g.on_open_sizes(|index| {
        PICKER.set(index);
        crate::ui::refresh();
    });
    g.on_close_sizes(|| {
        PICKER.set(-1);
        crate::ui::refresh();
    });
    g.on_pick_size(|index, pick| {
        PICKER.set(-1);
        let Some(m) = monitor(index) else { return };
        let Some(&(width, height)) = logic::sizes(&m.modes).get(pick.max(0) as usize) else { return };
        // Keep the rate if the new resolution has it, otherwise its best one.
        let rates = logic::rates(&m.modes, width, height);
        let hz = if rates.contains(&m.current.hz) { m.current.hz } else { rates.first().copied().unwrap_or(m.current.hz) };
        try_mode(index, Mode { width, height, hz });
        crate::ui::refresh();
    });
    g.on_pick_rate(|index, pick| {
        let Some(m) = monitor(index) else { return };
        if let Some(&hz) = logic::rates(&m.modes, m.current.width, m.current.height).get(pick.max(0) as usize) {
            try_mode(index, Mode { hz, ..m.current });
        }
    });
    g.on_boost(|index| {
        let Some(m) = monitor(index) else { return };
        try_mode(index, Mode { hz: logic::top_rate(&m.modes, m.current), ..m.current });
    });
    g.on_keep(|_| keep());
    g.on_revert(|_| go_back());
    g.on_pick_scale(|index, pick| {
        let Some(m) = monitor(index) else { return };
        let Some(&(rel, _)) = m.scale.and_then(|s| s.options().get(pick.max(0) as usize).copied()).as_ref() else { return };
        let device = m.device.clone();
        run(move || display::set_scale(&m, rel), move |ok| {
            if !ok {
                fail(device, "display.err.scale");
            }
        });
    });
    g.on_set_hdr(|index, on| {
        let Some(m) = monitor(index) else { return };
        let device = m.device.clone();
        run(move || display::set_hdr(&m, on), move |ok| {
            if !ok {
                fail(device, "display.err.hdr");
            }
        });
    });
    g.on_hdr_calibration(|| {
        system::open(HDR_CALIBRATION);
    });
    g.on_open_settings(|| {
        system::open("ms-settings:display");
    });
}

fn picks(labels: impl IntoIterator<Item = (String, bool)>) -> ModelRc<Pick> {
    ModelRc::new(VecModel::from(labels.into_iter().map(|(label, selected)| Pick { label: label.into(), selected }).collect::<Vec<_>>()))
}

fn size_label(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

fn card(index: usize, m: &Monitor, trial: Option<&Trial>, error: Option<&(String, &'static str)>) -> MonitorCard {
    let name = if m.name.is_empty() { i18n::tv("display.unnamed", &[("n", &(index + 1).to_string())]) } else { m.name.clone() };
    let mut sub = vec![i18n::t(logic::connection_key(m.tech))];
    if m.primary {
        sub.push(i18n::t("display.primary"));
    }
    let left = trial.filter(|t| t.device == m.device).map_or(0, |t| t.left);
    let rates = logic::rates(&m.modes, m.current.width, m.current.height);
    let hz = |n: u32| i18n::tv("display.hz", &[("n", &n.to_string())]);
    let (advice, advice_button) = match logic::low_refresh(&m.modes, m.current) {
        Some(top) => (
            i18n::tv("display.low", &[("max", &top.to_string()), ("hz", &m.current.hz.to_string())]),
            i18n::tv("display.boost", &[("n", &top.to_string())]),
        ),
        None => (String::new(), String::new()),
    };
    let scales = m
        .scale
        .map(|s| {
            let recommended = s.recommended();
            s.options()
                .into_iter()
                .map(|(rel, pct)| {
                    let mark = if Some(pct) == recommended { format!(" · {}", i18n::t("display.recommended")) } else { String::new() };
                    (format!("{pct} %{mark}"), rel == s.cur_rel)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    MonitorCard {
        name: name.into(),
        sub: sub.join(" · ").into(),
        resolution: size_label(m.current.width, m.current.height).into(),
        rates: picks(rates.iter().map(|&r| (hz(r), r == m.current.hz))),
        scales: picks(scales),
        hdr_able: m.hdr.is_some(),
        hdr: m.hdr == Some(true),
        advice: advice.into(),
        advice_button: advice_button.into(),
        trial_left: left as i32,
        trial: if left > 0 { i18n::tv("display.trial", &[("n", &left.to_string())]) } else { String::new() }.into(),
        error: error.filter(|(d, _)| *d == m.device).map(|(_, key)| i18n::t(key)).unwrap_or_default().into(),
    }
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Display>();
    let monitors = MONITORS.with(|m| m.borrow().clone());
    let cards: Vec<MonitorCard> = TRIAL.with(|t| {
        ERROR.with(|e| {
            let (t, e) = (t.borrow(), e.borrow());
            monitors.iter().enumerate().map(|(i, m)| card(i, m, t.as_ref(), e.as_ref())).collect()
        })
    });
    CARDS.with(|c| bind(c, cards, || g.get_monitors(), |v| g.set_monitors(v)));
    g.set_busy(BUSY.get());
    let picker = PICKER.get();
    g.set_picker(picker);
    let sizes = usize::try_from(picker)
        .ok()
        .and_then(|i| monitors.get(i))
        .map(|m| {
            logic::sizes(&m.modes)
                .into_iter()
                .map(|(w, h)| (size_label(w, h), (w, h) == (m.current.width, m.current.height)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    g.set_sizes(picks(sizes));
}

/// For the Home page: the first monitor running below its best rate, (rate now, best rate).
pub fn low_refresh() -> Option<(u32, u32)> {
    display::monitors().iter().find_map(|m| logic::low_refresh(&m.modes, m.current).map(|top| (m.current.hz, top)))
}
