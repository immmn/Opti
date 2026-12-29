//! The time line of the launch screen "from the screen to the PC": the eye wakes up on the pump's screen,
//! the camera draws back to the whole PC, and the window shows through.
//!
//! A plain function of time: no timer, no interface. The window asks for its frames.

/// The camera leaves no earlier than this: the eye has opened by then.
pub const LEAVE_AT: u32 = 1200;
/// From the moment everything is ready to the camera's start; the bar gets to its end in this time.
const FILL_MS: u32 = 200;
/// How long the camera draws back.
pub const PULL_MS: u32 = 1400;
/// The window shows through from just before the camera stops.
const VEIL_FROM: u32 = 1330;
const VEIL_MS: u32 = 320;
/// The menu and the page slide in.
const INTRO_FROM: u32 = 1250;
const INTRO_MS: u32 = 450;

/// The launch screen at one moment; every share is within 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub bar: f32,
    /// How clearly the name and the bar are seen.
    pub label: f32,
    /// How far back the camera is, eased.
    pub pull: f32,
    /// How opaque the launch screen is.
    pub veil: f32,
    pub intro: f32,
    pub done: bool,
}

/// The share of `[start, start + len]` that has passed, within 0..=1.
fn progress(elapsed: u32, start: u32, len: u32) -> f32 {
    (elapsed.saturating_sub(start) as f32 / len as f32).clamp(0.0, 1.0)
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Starts and stops with neither a jerk nor a jump of speed.
fn smoother(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// The launch screen `elapsed_ms` after it was shown. Until the PC behind it is ready (`ready_at_ms`), the
/// bar slows down but never gets to the end, and the eye lives on in place.
pub fn frame(elapsed_ms: u32, ready_at_ms: Option<u32>) -> Frame {
    let wait = |ms: u32| 0.94 * (1.0 - (-(ms as f32) / 700.0).exp());
    let Some(leave) = ready_at_ms.map(|ready| LEAVE_AT.max(ready.saturating_add(FILL_MS))) else {
        return Frame { bar: wait(elapsed_ms), label: 1.0, pull: 0.0, veil: 1.0, intro: 0.0, done: false };
    };
    let held = wait(elapsed_ms.min(leave - FILL_MS));
    Frame {
        bar: held + (1.0 - held) * progress(elapsed_ms, leave - FILL_MS, FILL_MS),
        label: 1.0 - smooth(progress(elapsed_ms, leave, 350)),
        pull: smoother(progress(elapsed_ms, leave, PULL_MS)),
        veil: 1.0 - smooth(progress(elapsed_ms, leave + VEIL_FROM, VEIL_MS)),
        intro: ease_out_cubic(progress(elapsed_ms, leave + INTRO_FROM, INTRO_MS)),
        done: elapsed_ms >= leave + INTRO_FROM + INTRO_MS,
    }
}

/// Чи показувати заставку: лише при справжньому запуску з вікном, коли її не вимкнено.
pub fn wanted(tray: bool, screenshot: bool, setting: bool) -> bool {
    !tray && !screenshot && setting
}

/// Чи показувати заставку, коли вікно відкривають з трею (чи повторним запуском): лише якщо вікна
/// не видно — видиме чи згорнуте просто виходить наперед.
pub fn wanted_on_open(visible: bool, setting: bool) -> bool {
    !visible && setting
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_for_the_pc_and_then_leaves() {
        let slow = frame(60_000, None);
        assert!(slow.bar < 0.95 && slow.pull == 0.0 && slow.veil == 1.0 && !slow.done);
        assert_eq!(frame(LEAVE_AT, Some(0)).pull, 0.0);
        assert!(frame(LEAVE_AT + 100, Some(0)).pull > 0.0);
        assert_eq!(frame(5000 + FILL_MS, Some(5000)).pull, 0.0);
        assert!(frame(5300 + FILL_MS, Some(5000)).pull > 0.0);
    }

    #[test]
    fn frames_never_go_backwards() {
        for ready in [0, 5000] {
            let mut prev = frame(0, Some(ready));
            let mut t = 0;
            while !prev.done {
                t += 10;
                let f = frame(t, Some(ready));
                assert!(f.bar >= prev.bar && f.pull >= prev.pull && f.intro >= prev.intro, "ready {ready}, t {t}");
                assert!(f.label <= prev.label && f.veil <= prev.veil, "ready {ready}, t {t}");
                assert!(f.pull == 0.0 || f.bar == 1.0, "the bar is full when the camera leaves, t {t}");
                assert!(f.veil == 1.0 || f.pull > 0.99, "the window shows through a camera that stands, t {t}");
                prev = f;
            }
            assert_eq!((prev.intro, prev.veil, prev.pull), (1.0, 0.0, 1.0));
        }
    }

    #[test]
    fn splash_only_on_a_real_window_start() {
        assert!(wanted(false, false, true));
        assert!(!wanted(true, false, true) && !wanted(false, true, true) && !wanted(false, false, false));
    }

    #[test]
    fn opening_from_tray_plays_splash_only_for_a_hidden_window() {
        assert!(wanted_on_open(false, true));
        assert!(!wanted_on_open(true, true), "видиме (чи згорнуте) вікно просто виходить наперед");
        assert!(!wanted_on_open(false, false), "заставку вимкнено");
    }
}
