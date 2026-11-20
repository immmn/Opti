//! Часова шкала заставки: око розплющується, смужка заповнюється, око летить у бокову панель.
//!
//! Чиста функція від часу: ні таймера, ні UI. Кадри розраховує викликач (таймер у вікні).

/// Повіка починає підніматися.
pub const LID_FROM: u32 = 150;
/// Скільки триває розплющення.
pub const LID_MS: u32 = 500;
/// За скільки смужка доходить до кінця.
pub const BAR_MS: u32 = 800;
/// Найраніше, коли око може полетіти.
pub const MIN_FLY_AT: u32 = 800;
/// Пауза між готовністю й початком польоту.
pub const AFTER_READY: u32 = 100;
/// Тривалість польоту.
pub const FLY_MS: u32 = 450;
/// Пауза між початком польоту й проявленням решти вікна.
pub const INTRO_DELAY: u32 = 100;
/// Тривалість проявлення решти вікна.
pub const INTRO_MS: u32 = 450;

/// Стан заставки в один момент; усе в межах 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub open: f32,
    pub bar: f32,
    pub fly: f32,
    pub intro: f32,
    pub done: bool,
}

/// Частка проміжку `[start, start + len]`, яку пройдено, у межах 0..=1.
fn progress(elapsed: u32, start: u32, len: u32) -> f32 {
    (elapsed.saturating_sub(start) as f32 / len as f32).clamp(0.0, 1.0)
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Кадр на `elapsed_ms` від показу заставки. `ready_at_ms` — коли вікно стало готовим;
/// `None` — ще ні: смужка стоїть на 0,9, а око не летить.
pub fn frame(elapsed_ms: u32, ready_at_ms: Option<u32>) -> Frame {
    let open = ease_out_cubic(progress(elapsed_ms, LID_FROM, LID_MS)).clamp(0.0, 1.0);
    let mut bar = progress(elapsed_ms, 0, BAR_MS);
    if ready_at_ms.is_none_or(|ready| elapsed_ms < ready) {
        bar = bar.min(0.9);
    }
    let Some(ready) = ready_at_ms else {
        return Frame { open, bar, fly: 0.0, intro: 0.0, done: false };
    };
    let fly_at = MIN_FLY_AT.max(ready.saturating_add(AFTER_READY));
    let intro_at = fly_at + INTRO_DELAY;
    Frame {
        open,
        bar,
        fly: ease_in_out_cubic(progress(elapsed_ms, fly_at, FLY_MS)),
        intro: ease_out_cubic(progress(elapsed_ms, intro_at, INTRO_MS)),
        done: elapsed_ms >= intro_at + INTRO_MS,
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
    fn fast_pc_takes_about_1350_ms() {
        let f = frame(0, Some(60));
        assert_eq!((f.open, f.bar, f.fly, f.intro, f.done), (0.0, 0.0, 0.0, 0.0, false));
        assert_eq!(frame(650, Some(60)).open, 1.0);
        assert_eq!(frame(800, Some(60)).bar, 1.0);
        assert_eq!(frame(800, Some(60)).fly, 0.0);
        assert_eq!(frame(1250, Some(60)).fly, 1.0);
        assert!(!frame(1349, Some(60)).done);
        let end = frame(1350, Some(60));
        assert!(end.done && end.intro == 1.0);
    }

    #[test]
    fn slow_ready_holds_bar_and_delays_flight() {
        assert_eq!(frame(2000, None).bar, 0.9);
        assert_eq!(frame(2000, None).fly, 0.0);
        assert!(!frame(9000, None).done);
        assert_eq!(frame(2100, Some(2000)).fly, 0.0);
        assert!(frame(2200, Some(2000)).fly > 0.0);
        assert!(frame(2650, Some(2000)).done);
    }

    #[test]
    fn frames_never_go_backwards() {
        for ready in [60, 2000] {
            let mut prev = frame(0, Some(ready));
            let mut t = 0;
            while !prev.done {
                t += 10;
                let f = frame(t, Some(ready));
                assert!(f.open >= prev.open, "open, ready {ready}, t {t}");
                assert!(f.bar >= prev.bar, "bar, ready {ready}, t {t}");
                assert!(f.fly >= prev.fly, "fly, ready {ready}, t {t}");
                assert!(f.intro >= prev.intro, "intro, ready {ready}, t {t}");
                prev = f;
            }
        }
    }

    #[test]
    fn splash_only_on_a_real_window_start() {
        assert!(wanted(false, false, true));
        assert!(!wanted(true, false, true) && !wanted(false, true, true) && !wanted(false, false, false));
    }

    #[test]
    fn open_is_clamped() {
        for t in [0, 1, 100, LID_FROM, 650, 10_000, u32::MAX] {
            let open = frame(t, Some(60)).open;
            assert!((0.0..=1.0).contains(&open), "open {open} at {t}");
        }
    }

    #[test]
    fn opening_from_tray_plays_splash_only_for_a_hidden_window() {
        assert!(wanted_on_open(false, true));
        assert!(!wanted_on_open(true, true), "видиме (чи згорнуте) вікно просто виходить наперед");
        assert!(!wanted_on_open(false, false), "заставку вимкнено");
    }
}
