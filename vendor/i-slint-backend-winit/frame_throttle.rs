// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use std::rc::{Rc, Weak};

use i_slint_core::timers::{Timer, TimerMode};

#[cfg(target_vendor = "apple")]
mod apple_display_link;

use crate::winitwindowadapter::WinitWindowAdapter;

pub fn create_frame_throttle(
    window_adapter: Weak<WinitWindowAdapter>,
    _winit_window: &winit::window::Window,
    _is_wayland: bool,
) -> Box<dyn FrameThrottle> {
    if _is_wayland {
        WinitBasedFrameThrottle::create()
    } else {
        #[cfg(target_vendor = "apple")]
        if let Some(throttle) =
            apple_display_link::try_create(window_adapter.clone(), _winit_window)
        {
            return throttle;
        }
        // Opti: frames in step with the monitor's refreshes (`vsync`); the timer if its thread
        // could not start.
        #[cfg(target_os = "windows")]
        if let Some(throttle) = vsync::try_create(window_adapter.clone()) {
            return throttle;
        }
        TimerBasedFrameThrottle::create(window_adapter)
    }
}

pub trait FrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window);
}

struct TimerBasedFrameThrottle {
    window_adapter: Weak<WinitWindowAdapter>,
    timer: Rc<Timer>,
}

impl TimerBasedFrameThrottle {
    fn create(window_adapter: Weak<WinitWindowAdapter>) -> Box<dyn FrameThrottle> {
        Box::new(Self { window_adapter, timer: Rc::new(Timer::default()) })
    }
}

impl FrameThrottle for TimerBasedFrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
        if self.timer.running() {
            return;
        }
        let refresh_interval_millihertz = winit_window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .unwrap_or(60000) as u64;
        let window_adapter = self.window_adapter.clone();
        let timer = Rc::downgrade(&self.timer);
        let interval = frame_interval(refresh_interval_millihertz);
        self.timer.start(TimerMode::Repeated, interval, move || {
            let Some(timer) = timer.upgrade() else { return };
            let Some(adapter) = window_adapter.upgrade() else { return };

            // Opti: малюємо лише тоді, коли кадр ще чекає. Оригінал викликав `redraw_now` на кожен
            // такт, а перевіряв лише після: кадр на першому такті ще не намальований (`pending`
            // істинне), тож таймер жив до наступного такту й там просив перемалювати вже намальоване —
            // щоразу зайвий порожній кадр (обхід усього дерева елементів).
            if !adapter.pending_redraw() {
                timer.stop();
                return;
            }
            redraw_now(&window_adapter);

            let keep_running = adapter.pending_redraw();

            if timer.running() {
                if !keep_running {
                    timer.stop();
                }
            } else if keep_running {
                timer.restart();
            }
        });
    }
}

/// Opti: the fastest frame rate the software renderer is asked for, when the monitor allows a
/// rate of at least `MIN_FRAMES_MILLIHERTZ` under it.
const MAX_FRAMES_MILLIHERTZ: u64 = 90_000;
/// Opti: 60 frames/s, with room for the 59.94 / 119.88 Hz kind of rates.
const MIN_FRAMES_MILLIHERTZ: u64 = 59_000;
/// Opti: Windows reports 0 or 1 Hz ("hardware default") for some virtual and remote displays.
const LOWEST_REAL_REFRESH_MILLIHERTZ: u64 = 20_000;

/// Opti: one frame every `n` monitor refreshes, the smallest `n` that keeps the rate at or below
/// `MAX_FRAMES_MILLIHERTZ` unless that drops it under `MIN_FRAMES_MILLIHERTZ` (170 Hz -> 85
/// frames/s, 144 -> 72, 120 -> 60, 100 -> 100, 60 -> 60). Following a 170 Hz monitor left 5.9 ms
/// per frame while a frame of a list scrolled in a theme with translucent cards takes 6-9 ms: the
/// window thread rendered back to back, wheel input queued up and scrolling stuttered. A whole
/// number of refreshes keeps the cadence even. An unreal rate counts as 60 Hz.
fn frame_interval(refresh_millihertz: u64) -> std::time::Duration {
    let refresh = if refresh_millihertz < LOWEST_REAL_REFRESH_MILLIHERTZ {
        60_000
    } else {
        refresh_millihertz
    };
    let mut n = refresh.div_ceil(MAX_FRAMES_MILLIHERTZ);
    if n > 1 && refresh / n < MIN_FRAMES_MILLIHERTZ {
        n -= 1;
    }
    std::time::Duration::from_micros(n * 1_000_000_000 / refresh)
}

/// Opti: frames in step with the monitor, like vertical sync (the user's wish, 25.11.2026). The
/// timer of `TimerBasedFrameThrottle` drifts against the monitor's refreshes: now and then two
/// frames fall into one refresh and the next refresh shows no new one, so motion judders, and it
/// was held at 90 frames/s at most. Here a thread waits for each composition of the desktop by
/// DWM (`DwmFlush`, once per refresh of the monitor) and only then lets the waiting windows
/// draw: a frame drawn right after a refresh is on screen at the next one, at the monitor's rate.
///
/// A frame that does not fit into one refresh (a list scrolled in a theme with translucent cards
/// takes 6-9 ms; 170 Hz leaves 5.9 ms) would make frames come one and two refreshes apart in
/// turn, the stutter the 90 frames/s cap was for. After `SLOW_FRAMES` such frames in a row every
/// second refresh is used, until `HOLD_FRAMES` frames in a row fit again. The refreshes are
/// counted from the previous frame, not from the request: a frame that took most of a refresh
/// asks for the next one after that refresh has passed. The thread only waits while a window
/// asked for a frame; idle, it sleeps on its channel.
#[cfg(target_os = "windows")]
mod vsync {
    use super::{redraw_now, FrameThrottle, WinitWindowAdapter};
    use std::cell::{Cell, RefCell};
    use std::rc::Weak;
    use std::sync::mpsc::{channel, Sender};
    use std::time::{Duration, Instant};

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmFlush() -> i32;
    }

    /// A frame that takes more than this share of a refresh does not fit into one.
    const FIT_PERCENT: u32 = 70;
    /// Frames in a row that do not fit before every second refresh is used (the first frames of
    /// a page just opened are slow once and do not count).
    const SLOW_FRAMES: u32 = 3;
    /// Frames in a row that fit before every refresh is used again.
    const HOLD_FRAMES: u32 = 20;
    /// How long the refresh rate read from the monitor is trusted.
    const RATE_FOR: Duration = Duration::from_secs(1);

    thread_local! {
        /// Windows that asked for a frame since the last refresh.
        static WAITING: RefCell<Vec<Weak<WinitWindowAdapter>>> = const { RefCell::new(Vec::new()) };
        /// The thread was asked to wait for a refresh and has not answered yet.
        static ASKED: Cell<bool> = const { Cell::new(false) };
        static THREAD: RefCell<Option<Sender<(u32, Duration)>>> = const { RefCell::new(None) };
        /// Refreshes per frame (1, or 2 while frames do not fit), frames in a row that did not
        /// fit, frames left before trying every refresh again.
        static EVERY: Cell<u32> = const { Cell::new(1) };
        static SLOW: Cell<u32> = const { Cell::new(0) };
        static HOLD: Cell<u32> = const { Cell::new(0) };
        /// One refresh of the monitor and when it was read.
        static PERIOD: Cell<Option<(Duration, Instant)>> = const { Cell::new(None) };
    }

    struct VsyncFrameThrottle {
        window_adapter: Weak<WinitWindowAdapter>,
    }

    pub fn try_create(window_adapter: Weak<WinitWindowAdapter>) -> Option<Box<dyn FrameThrottle>> {
        if THREAD.with(|t| t.borrow().is_none()) {
            let sender = spawn()?;
            THREAD.with(|t| *t.borrow_mut() = Some(sender));
        }
        Some(Box::new(VsyncFrameThrottle { window_adapter }))
    }

    /// The thread: for each request (refreshes per frame, one refresh), waits for the refresh that
    /// many refreshes after the previous frame (or the next one) and wakes the window thread.
    fn spawn() -> Option<Sender<(u32, Duration)>> {
        let (sender, requests) = channel::<(u32, Duration)>();
        std::thread::Builder::new()
            .name("opti-vsync".into())
            .spawn(move || {
                let mut quick = 0u32;
                let mut last = Instant::now();
                while let Ok((every, period)) = requests.recv() {
                    // Half a refresh of slack: a refresh comes a little early or late.
                    let due = period * every - period / 2;
                    loop {
                        wait_refresh(&mut quick);
                        if last.elapsed() >= due {
                            break;
                        }
                    }
                    last = Instant::now();
                    if i_slint_core::api::invoke_from_event_loop(on_refresh).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(sender)
    }

    /// Waits for the next composition of the desktop. Where DWM does not wait (it returns at once
    /// three times in a row: no composition, some remote sessions) a 60 Hz refresh is slept instead.
    fn wait_refresh(quick: &mut u32) {
        let started = Instant::now();
        // SAFETY: no arguments; it only blocks the calling thread.
        let failed = unsafe { DwmFlush() } < 0;
        if failed || started.elapsed() < Duration::from_micros(500) {
            *quick += 1;
        } else {
            *quick = 0;
        }
        if *quick >= 3 {
            std::thread::sleep(Duration::from_micros(16_667).saturating_sub(started.elapsed()));
        }
    }

    /// On the window thread, right after a refresh: the waiting windows draw.
    fn on_refresh() {
        ASKED.set(false);
        let waiting = WAITING.take();
        let mut slowest = Duration::ZERO;
        for window in &waiting {
            let Some(adapter) = window.upgrade() else { continue };
            slowest = slowest.max(adapter.last_draw());
            if adapter.pending_redraw() {
                redraw_now(window);
            }
        }
        adapt(slowest);
    }

    /// One refresh or two per frame, by how long the last frame took.
    fn adapt(last: Duration) {
        let Some((period, _)) = PERIOD.get() else { return };
        if last * 100 > period * FIT_PERCENT {
            SLOW.set(SLOW.get() + 1);
            if SLOW.get() >= SLOW_FRAMES {
                EVERY.set(2);
                HOLD.set(HOLD_FRAMES);
            }
        } else {
            SLOW.set(0);
            if HOLD.get() > 0 {
                HOLD.set(HOLD.get() - 1);
            } else {
                EVERY.set(1);
            }
        }
    }

    impl FrameThrottle for VsyncFrameThrottle {
        fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
            WAITING.with(|w| {
                let mut w = w.borrow_mut();
                if !w.iter().any(|x| x.ptr_eq(&self.window_adapter)) {
                    w.push(self.window_adapter.clone());
                }
            });
            let period = match PERIOD.get() {
                Some((period, read)) if read.elapsed() <= RATE_FOR => period,
                _ => {
                    let millihertz = winit_window
                        .current_monitor()
                        .and_then(|monitor| monitor.refresh_rate_millihertz())
                        .filter(|&rate| rate >= 20_000)
                        .unwrap_or(60_000);
                    let period = Duration::from_micros(1_000_000_000 / u64::from(millihertz));
                    PERIOD.set(Some((period, Instant::now())));
                    period
                }
            };
            if ASKED.replace(true) {
                return;
            }
            let sent = THREAD.with(|t| t.borrow().as_ref().is_some_and(|s| s.send((EVERY.get(), period)).is_ok()));
            if !sent {
                // The thread is gone: draw unthrottled rather than not at all.
                ASKED.set(false);
                WAITING.take();
                winit_window.request_redraw();
            }
        }
    }
}

fn redraw_now(window_adapter: &Weak<WinitWindowAdapter>) {
    let Some(winit_window) = window_adapter.upgrade().and_then(|adapter| adapter.winit_window())
    else {
        return;
    };
    winit_window.request_redraw();
}

struct WinitBasedFrameThrottle;

impl WinitBasedFrameThrottle {
    fn create() -> Box<dyn FrameThrottle> {
        Box::new(Self)
    }
}

impl FrameThrottle for WinitBasedFrameThrottle {
    fn request_throttled_redraw(&self, winit_window: &winit::window::Window) {
        winit_window.request_redraw();
    }
}
