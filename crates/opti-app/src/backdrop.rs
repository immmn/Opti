//! The window backdrop of the themes from the samples: a linear gradient `bg → bg-2` and up to three
//! soft spots of light, drawn once into an image at the window's physical size.
//!
//! Drawn by Slint itself (one linear and three radial gradient rectangles) the backdrop is computed
//! again under every partial redraw: the live numbers on Home and the network graph then cost about
//! three times the CPU of the flat standard backdrop. A ready image is only copied.
//!
//! The soft shadow under the menu over the page is drawn here too (`menu_shadow`): the software
//! renderer draws no `drop-shadow`.

use crate::{MainWindow, Theme};
use opti_core::themes::{self, Palette, Rgba};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::cell::RefCell;
use std::time::Duration;

/// Direction of the gradient, as in `@linear-gradient(160deg, …)`: from the top left down.
const ANGLE_DEG: f32 = 160.0;

/// Alpha of a spot at fractions of its radius (half its box diagonal): a bell-shaped fall-off that
/// ends at 70 %, inside the box, so the spot has no visible rim.
const SPOT_STOPS: [(f32, f32); 6] = [(0.0, 1.0), (0.175, 0.82), (0.35, 0.5), (0.525, 0.2), (0.63, 0.05), (0.7, 0.0)];

/// Redraws the backdrop for the current palette at the window's current size. While the window is
/// still changing size the pending redraw of `resized` does it.
pub fn refresh(ui: &MainWindow) {
    if SETTLE.with(Timer::running) {
        return;
    }
    let size = ui.window().size();
    draw(ui, size.width, size.height);
}

thread_local! {
    /// Palette id and mode of the image the window shows now.
    static DRAWN: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
    /// Redraw once the window has stopped changing size (`resized`).
    static SETTLE: Timer = Timer::default();
}

/// How long the window keeps a size before the backdrop follows it. Dragging a window border sends
/// a new size on every mouse move, and each whole-window image costs tens of milliseconds; until
/// then the image stretches with the window.
const SETTLE_TIME: Duration = Duration::from_millis(120);

/// The window got a new size (`WindowEvent::Resized`, also after a DPI change).
pub fn resized(ui: &MainWindow, width: u32, height: u32) {
    // A minimized window reports 0 x 0: the image stays for the restore.
    if width == 0 || height == 0 {
        return;
    }
    // Nothing drawn yet (the first show, or the flat standard backdrop, which draws nothing): at once.
    if ui.global::<Theme>().get_backdrop().size().width == 0 {
        draw(ui, width, height);
        return;
    }
    SETTLE.with(|t| {
        t.start(TimerMode::SingleShot, SETTLE_TIME, || {
            if let Some(ui) = crate::ui::window() {
                refresh(&ui);
            }
        });
    });
}

/// Redraws the backdrop for the current palette at `width × height` physical pixels, unless the
/// window already shows that one (`ui::fill` runs on every refresh).
fn draw(ui: &MainWindow, width: u32, height: u32) {
    let dark = !crate::ui::light_theme();
    let palette = crate::state::app().settings().palette.clone();
    let key = (palette, dark);
    let theme = ui.global::<Theme>();
    let shown = theme.get_backdrop().size();
    if (shown.width, shown.height) == (width, height) && DRAWN.with(|d| d.borrow().as_ref() == Some(&key)) {
        return;
    }
    let palette = themes::palette(&key.0, key.1);
    let image = render(&palette, width, height).map(Image::from_rgba8).unwrap_or_default();
    theme.set_backdrop(image);
    DRAWN.with(|d| *d.borrow_mut() = Some(key));
}

/// The backdrop as pixels; `None` for a flat backdrop (the window's own `background` is enough).
fn render(p: &Palette, width: u32, height: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let parse = |hex: &str| Rgba::parse(hex).unwrap_or(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
    let (from, to) = (parse(&p.bg), parse(&p.bg_2));
    let spots: Vec<_> =
        [&p.spot1, &p.spot2, &p.spot3].into_iter().map(|s| (s, parse(&s.color))).filter(|(_, c)| c.a > 0.0).collect();
    if (from == to && spots.is_empty()) || width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as f32, height as f32);

    // The gradient line as in CSS: through the centre, long enough for the corners to hit 0 and 1.
    let (sin, cos) = ANGLE_DEG.to_radians().sin_cos();
    let (dx, dy) = (sin, -cos);
    let length = (w * sin).abs() + (h * cos).abs();

    // Each spot: a circle `size × the longer side` across its box, centred at (x, y) in window
    // fractions; kept as (centre x, centre y, radius, pixel columns, pixel rows, colour).
    let spots: Vec<_> = spots
        .into_iter()
        .map(|(spot, c)| {
            let radius = spot.size * w.max(h) * std::f32::consts::FRAC_1_SQRT_2;
            let reach = radius * SPOT_STOPS[SPOT_STOPS.len() - 1].0;
            let (cx, cy) = (spot.x * w, spot.y * h);
            let x0 = (cx - reach).floor().max(0.0) as u32;
            let x1 = ((cx + reach).ceil().max(0.0) as u32).min(width);
            let y0 = (cy - reach).floor().max(0.0) as u32;
            let y1 = ((cy + reach).ceil().max(0.0) as u32).min(height);
            (cx, cy, radius, x0..x1, y0..y1, c)
        })
        .collect();

    // Straight into the image, pixel by pixel: the gradient, then the spots over it in order.
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for (i, out) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (col, row) = (i as u32 % width, i as u32 / width);
        let (x, y) = (col as f32 + 0.5, row as f32 + 0.5);
        let t = (0.5 + ((x - w / 2.0) * dx + (y - h / 2.0) * dy) / length).clamp(0.0, 1.0);
        let mut px = [lerp(from.r, to.r, t), lerp(from.g, to.g, t), lerp(from.b, to.b, t)];
        for (cx, cy, radius, cols, rows, c) in &spots {
            if !cols.contains(&col) || !rows.contains(&row) {
                continue;
            }
            let a = c.a * spot_alpha((x - cx).hypot(y - cy) / radius);
            if a > 0.0 {
                px = [lerp(px[0], c.r, a), lerp(px[1], c.g, a), lerp(px[2], c.b, a)];
            }
        }
        *out = Rgba8Pixel { r: byte(px[0]), g: byte(px[1]), b: byte(px[2]), a: 255 };
    }
    Some(buffer)
}

/// Shadow of the menu that opens over the page (`Shell.nav-shadow`, `nav-shadow-dark` for the dark
/// themes): a blurred rounded box in black, with nine-slice edges so it stretches to any size.
/// `main.slint` places it 24 px (`SHADOW_MARGIN`) around the menu; inside the box it lies under
/// the menu.
pub fn menu_shadow(dark: bool) -> Image {
    let (buffer, edge) = shadow_pixels(if dark { SHADOW_ALPHA_DARK } else { SHADOW_ALPHA });
    let mut image = Image::from_rgba8(buffer);
    image.set_nine_slice_edges(edge, edge, edge, edge);
    image
}

/// Blurred part of the shadow outside the box, in pixels (logical pixels on screen).
const SHADOW_MARGIN: u16 = 24;
/// Corner radius of the box, close to the card radii of the themes (18–28 px).
const SHADOW_RADIUS: f32 = 20.0;
/// Spread of the blur (the standard deviation of a Gaussian) and the alpha under the box.
const SHADOW_SIGMA: f32 = 7.0;
const SHADOW_ALPHA: f32 = 0.34;
/// Black over a dark page darkens it only a little: the dark themes need more of it to be seen.
/// 0.55 is about the most the 24 px margin fades out to nothing at the image edge.
const SHADOW_ALPHA_DARK: f32 = 0.55;

/// The shadow image and its nine-slice edge: a corner holds the margin and the rounded corner,
/// the middle (4 px) is the flat inside of the box.
fn shadow_pixels(alpha: f32) -> (SharedPixelBuffer<Rgba8Pixel>, u16) {
    let edge = SHADOW_MARGIN + SHADOW_RADIUS as u16 + 4;
    let size = 2 * u32::from(edge) + 4;
    let half = size as f32 / 2.0 - f32::from(SHADOW_MARGIN);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % size) as f32 + 0.5 - size as f32 / 2.0;
        let y = (i as u32 / size) as f32 + 0.5 - size as f32 / 2.0;
        // Signed distance to the rounded box (negative inside).
        let (qx, qy) = (x.abs() - (half - SHADOW_RADIUS), y.abs() - (half - SHADOW_RADIUS));
        let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - SHADOW_RADIUS;
        // A Gaussian blur of the box edge: the logistic curve close to the normal distribution.
        let a = alpha / (1.0 + (1.702 * d / SHADOW_SIGMA).exp());
        *px = Rgba8Pixel { r: 0, g: 0, b: 0, a: (a * 255.0).round() as u8 };
    }
    (buffer, edge)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Spot alpha (0..=1 of the spot colour's own alpha) at `d` radii from its centre.
fn spot_alpha(d: f32) -> f32 {
    SPOT_STOPS
        .windows(2)
        .find(|pair| d < pair[1].0)
        .map_or(0.0, |pair| lerp(pair[0].1, pair[1].1, (d - pair[0].0) / (pair[1].0 - pair[0].0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_backdrop_draws_nothing() {
        assert!(render(&themes::palette("standard", true), 100, 80).is_none());
        assert!(render(&themes::palette("standard", false), 100, 80).is_none());
        assert!(render(&themes::palette("glass", false), 0, 80).is_none());
    }

    #[test]
    fn gradient_runs_from_bg_to_bg_2() {
        let mut p = themes::palette("glass", true);
        for spot in [&mut p.spot1, &mut p.spot2, &mut p.spot3] {
            spot.color = "#00000000".into();
        }
        let image = render(&p, 200, 100).expect("drawn");
        let px = |x: usize, y: usize| image.as_slice()[y * 200 + x];
        let hex = |c: Rgba8Pixel| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
        // The corners lie at the ends of the gradient line.
        assert_eq!(hex(px(0, 0)), p.bg);
        assert_eq!(hex(px(199, 99)), p.bg_2);
        assert!(image.as_slice().iter().all(|c| c.a == 255));
    }

    #[test]
    fn shadow_fades_out_at_the_image_edge() {
        for full in [SHADOW_ALPHA, SHADOW_ALPHA_DARK] {
            shadow_fades_out(full);
        }
    }

    fn shadow_fades_out(full: f32) {
        let (image, edge) = shadow_pixels(full);
        let size = image.width() as usize;
        assert_eq!((size, image.height() as usize), (2 * usize::from(edge) + 4, size));
        let alpha = |x: usize, y: usize| image.as_slice()[y * size + x].a;
        // Nothing at the outer edge, so the stretched edges show no line; full under the box.
        assert!((0..size).all(|i| alpha(i, 0) == 0 && alpha(0, i) == 0 && alpha(size - 1, i) == 0));
        assert!(alpha(size / 2, size / 2).abs_diff((full * 255.0).round() as u8) <= 1);
        // The middle rows and columns, stretched by nine-slice, are the same along their length
        // (deep under the box the blur leaves at most a rounding step).
        let middle = usize::from(edge)..size - usize::from(edge);
        assert!(middle.clone().all(|x| (0..size).all(|y| alpha(x, y).abs_diff(alpha(size / 2, y)) <= 1)));
        assert!(middle.clone().all(|y| (0..size).all(|x| alpha(x, y).abs_diff(alpha(x, size / 2)) <= 1)));
    }

    #[test]
    fn spot_fades_out_inside_its_box() {
        assert_eq!(spot_alpha(0.0), 1.0);
        assert!((spot_alpha(0.35) - 0.5).abs() < 1e-6);
        assert_eq!(spot_alpha(0.7), 0.0);
        assert_eq!(spot_alpha(2.0), 0.0);
        // The box half-side is 1/√2 ≈ 0.707 radii: past the last stop, so no straight edge shows.
        assert_eq!(spot_alpha(std::f32::consts::FRAC_1_SQRT_2), 0.0);
    }
}
