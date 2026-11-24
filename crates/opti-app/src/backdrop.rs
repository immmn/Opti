//! The window backdrop of the themes from the samples: a linear gradient `bg → bg-2` and up to three
//! soft spots of light, drawn once into an image at the window's physical size.
//!
//! Drawn by Slint itself (one linear and three radial gradient rectangles) the backdrop is computed
//! again under every partial redraw: the live numbers on Home and the network graph then cost about
//! three times the CPU of the flat standard backdrop. A ready image is only copied.

use crate::{MainWindow, Theme};
use opti_core::themes::{self, Palette, Rgba};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;

/// Direction of the gradient, as in `@linear-gradient(160deg, …)`: from the top left down.
const ANGLE_DEG: f32 = 160.0;

/// Alpha of a spot at fractions of its radius (half its box diagonal): a bell-shaped fall-off that
/// ends at 70 %, inside the box, so the spot has no visible rim.
const SPOT_STOPS: [(f32, f32); 6] = [(0.0, 1.0), (0.175, 0.82), (0.35, 0.5), (0.525, 0.2), (0.63, 0.05), (0.7, 0.0)];

/// Redraws the backdrop for the current palette at the window's current size.
pub fn refresh(ui: &MainWindow) {
    let size = ui.window().size();
    draw(ui, size.width, size.height);
}

thread_local! {
    /// Palette id and mode of the image the window shows now.
    static DRAWN: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
}

/// Redraws the backdrop for the current palette at `width × height` physical pixels, unless the
/// window already shows that one (`ui::fill` runs on every refresh).
pub fn draw(ui: &MainWindow, width: u32, height: u32) {
    let settings = crate::state::app().settings().clone();
    let key = (settings.palette.clone(), settings.theme != "light");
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
    let mut pixels = vec![[0.0f32; 3]; (width * height) as usize];

    // The gradient line as in CSS: through the centre, long enough for the corners to hit 0 and 1.
    let (sin, cos) = ANGLE_DEG.to_radians().sin_cos();
    let (dx, dy) = (sin, -cos);
    let length = (w * sin).abs() + (h * cos).abs();
    for (i, px) in pixels.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % width) as f32 + 0.5, (i as u32 / width) as f32 + 0.5);
        let t = (0.5 + ((x - w / 2.0) * dx + (y - h / 2.0) * dy) / length).clamp(0.0, 1.0);
        *px = [lerp(from.r, to.r, t), lerp(from.g, to.g, t), lerp(from.b, to.b, t)];
    }

    // Each spot: a circle `size × the longer side` across its box, centred at (x, y) in window fractions.
    for (spot, c) in spots {
        let box_size = spot.size * w.max(h);
        let radius = box_size * std::f32::consts::FRAC_1_SQRT_2;
        let reach = radius * SPOT_STOPS[SPOT_STOPS.len() - 1].0;
        let (cx, cy) = (spot.x * w, spot.y * h);
        let x0 = (cx - reach).floor().max(0.0) as u32;
        let x1 = ((cx + reach).ceil().max(0.0) as u32).min(width);
        let y0 = (cy - reach).floor().max(0.0) as u32;
        let y1 = ((cy + reach).ceil().max(0.0) as u32).min(height);
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy)) / radius;
                let a = c.a * spot_alpha(d);
                if a > 0.0 {
                    let px = &mut pixels[(y * width + x) as usize];
                    *px = [lerp(px[0], c.r, a), lerp(px[1], c.g, a), lerp(px[2], c.b, a)];
                }
            }
        }
    }

    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for (out, px) in buffer.make_mut_slice().iter_mut().zip(&pixels) {
        *out = Rgba8Pixel { r: byte(px[0]), g: byte(px[1]), b: byte(px[2]), a: 255 };
    }
    Some(buffer)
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
    fn spot_fades_out_inside_its_box() {
        assert_eq!(spot_alpha(0.0), 1.0);
        assert!((spot_alpha(0.35) - 0.5).abs() < 1e-6);
        assert_eq!(spot_alpha(0.7), 0.0);
        assert_eq!(spot_alpha(2.0), 0.0);
        // The box half-side is 1/√2 ≈ 0.707 radii: past the last stop, so no straight edge shows.
        assert_eq!(spot_alpha(std::f32::consts::FRAC_1_SQRT_2), 0.0);
    }
}
