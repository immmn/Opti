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
