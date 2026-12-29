//! The window backdrop of the themes from the samples: a linear gradient `bg → bg-2` and up to three
//! soft spots of light, drawn once into an image at the window's physical size.
//!
//! Drawn by Slint itself (one linear and three radial gradient rectangles) the backdrop is computed
//! again under every partial redraw: the live numbers on Home and the network graph then cost about
//! three times the CPU of the flat standard backdrop. A ready image is only copied, and an RGB one
//! (no alpha) also tells the renderer that nothing under it shows.
//!
//! The "Living PC" theme has two waves instead (`sky`); its glass cards (`glass.rs`) take the
//! blurred waves behind them from here too.
//!
//! The soft shadow under the menu over the page is drawn here too (`menu_shadow`): the software
//! renderer draws no `drop-shadow`.

use crate::{MainWindow, Theme};
use opti_core::themes::{self, Palette, Rgba};
use slint::{ComponentHandle, Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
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
    let image = pixels(&key.0, dark, width, height).map(Image::from_rgb8).unwrap_or_default();
    theme.set_backdrop(image);
    DRAWN.with(|d| *d.borrow_mut() = Some(key));
}

/// The backdrop of the window in a picture of another size.
pub fn picture([w, h]: [i32; 2]) -> Vec<[u8; 3]> {
    let dark = !crate::ui::light_theme();
    let palette = crate::state::app().settings().palette.clone();
    if let Some(px) = pixels(&palette, dark, w as u32, h as u32) {
        return px.as_slice().iter().map(|p| [p.r, p.g, p.b]).collect();
    }
    let flat = Rgba::parse(&themes::palette(&palette, dark).bg).map_or([0.0; 3], |c| [c.r, c.g, c.b]);
    vec![flat.map(|v| (v * 255.0).round() as u8); (w * h) as usize]
}

/// The backdrop of a theme; `None` when there is nothing to draw. An empty image instead would crash
/// the renderer, and a new window is 0 x 0 at first.
fn pixels(palette: &str, dark: bool, width: u32, height: u32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    if palette != "pc" {
        return render(&themes::palette(palette, dark), width, height);
    }
    if width == 0 || height == 0 {
        return None;
    }
    let pixels = sky(width, height, dark, [0, 0, width as i32, height as i32], CRISP);
    Some(SharedPixelBuffer::clone_from_slice(pixels.as_flattened(), width, height))
}

/// The backdrop as pixels; `None` for a flat backdrop (the window's own `background` is enough).
fn render(p: &Palette, width: u32, height: u32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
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
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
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
        *out = Rgb8Pixel { r: byte(px[0]), g: byte(px[1]), b: byte(px[2]) };
    }
    Some(buffer)
}

/// The waves are drawn in a picture of this size, stretched to the window.
const PICTURE: (f32, f32) = (1120.0, 752.0);

/// The edge of a wave: two Bézier curves end to end, with `x` only growing along them.
type Edge = [[(f32, f32); 4]; 2];

/// The top wave lies above its edge, the bottom one below.
const TOP_EDGE: Edge = [
    [(0.0, 60.0), (200.0, 0.0), (260.0, 230.0), (470.0, 190.0)],
    [(470.0, 190.0), (680.0, 150.0), (760.0, 0.0), (1120.0, 40.0)],
];
const BOTTOM_EDGE: Edge = [
    [(0.0, 640.0), (220.0, 560.0), (420.0, 740.0), (700.0, 620.0)],
    [(700.0, 620.0), (980.0, 500.0), (1000.0, 360.0), (1120.0, 330.0)],
];
/// The highest point of the bottom wave: its gradient starts there.
const BOTTOM_TOP: f32 = 330.0;

/// A colour with channels in `0.0..=255.0`, as the waves and the glass are computed.
pub type Rgb = [f32; 3];

pub const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as f32, (hex >> 8 & 0xff) as f32, (hex & 0xff) as f32]
}

/// `base` runs from the top left corner to the bottom right one, `top` from left to right, `bottom`
/// from its bottom left up to the right. The ends of the waves next to the text are also the spots
/// of the theme in `data/themes.json`, where the contrast tests see them.
struct SkyColors {
    base: [Rgb; 3],
    top: [Rgb; 2],
    bottom: [Rgb; 2],
}

const DAY: SkyColors = SkyColors {
    base: [rgb(0xbfe3f7), rgb(0xe9f3f8), rgb(0xffd9c2)],
    top: [rgb(0x7cc6ee), rgb(0xd9eefa)],
    bottom: [rgb(0xffe0c9), rgb(0xffab86)],
};
const NIGHT: SkyColors = SkyColors {
    base: [rgb(0x143a80), rgb(0x0d2454), rgb(0x1a1c48)],
    top: [rgb(0x2a68bd), rgb(0x123371)],
    bottom: [rgb(0x2b2450), rgb(0xa04a52)],
};
/// Where the middle colour of `base` sits.
const BASE_MIDDLE: f32 = 0.55;

/// `soft` of the backdrop itself: the edges are only antialiased.
pub const CRISP: f32 = 1.5;

/// The "Living PC" backdrop of a `width × height` window, one column of numbers per pixel column.
pub struct Sky {
    colors: &'static SkyColors,
    height: f32,
    columns: Vec<Column>,
}

/// `top` and `bottom` are the edges in window pixels; `*_step` is how fast a wave fades in per pixel
/// down the column: slower where its edge is steep, so the transition is as wide across the edge.
struct Column {
    u: f32,
    top: f32,
    top_step: f32,
    top_color: Rgb,
    bottom: f32,
    bottom_step: f32,
}

impl Sky {
    /// `count` columns from pixel `x`. The edges of the waves take `soft` pixels to change from one
    /// colour to the other: wide edges look blurred, with no blur to compute (the gradients between
    /// them are as good as the same after one). Outside the window its border pixels repeat.
    pub fn new(width: u32, height: u32, dark: bool, x: i32, count: u32, soft: f32) -> Sky {
        let colors = if dark { &NIGHT } else { &DAY };
        let (w, h) = (width as f32, height as f32);
        let (sx, sy) = (w / PICTURE.0, h / PICTURE.1);
        let column = |i: i32| {
            let u = ((x + i).clamp(0, width as i32 - 1) as f32 + 0.5) / w;
            let edge = |edge: &Edge| {
                let (y, slope) = edge_at(edge, u * PICTURE.0);
                (y * sy, 1.0 / (soft * (slope * sy / sx).hypot(1.0)))
            };
            let ((top, top_step), (bottom, bottom_step)) = (edge(&TOP_EDGE), edge(&BOTTOM_EDGE));
            Column { u, top, top_step, top_color: mix(colors.top[0], colors.top[1], u), bottom, bottom_step }
        };
        Sky { colors, height: h, columns: (0..count as i32).map(column).collect() }
    }

    /// The pixel of a column (counted from the first one) in row `y` of the window.
    #[inline]
    pub fn at(&self, column: usize, y: i32) -> Rgb {
        let c = &self.columns[column];
        let y = (y as f32).clamp(0.0, self.height - 1.0) + 0.5;
        let v = y / self.height;
        let t = (c.u + v) * 0.5;
        let [from, middle, to] = self.colors.base;
        let mut px = if t < BASE_MIDDLE {
            mix(from, middle, t / BASE_MIDDLE)
        } else {
            mix(middle, to, (t - BASE_MIDDLE) / (1.0 - BASE_MIDDLE))
        };
        let top = smooth(0.5 + (c.top - y) * c.top_step);
        if top > 0.0 {
            px = mix(px, c.top_color, top);
        }
        let bottom = smooth(0.5 + (y - c.bottom) * c.bottom_step);
        if bottom > 0.0 {
            const START: f32 = BOTTOM_TOP / PICTURE.1;
            let down = ((v - START) / (1.0 - START)).max(0.0);
            px = mix(px, mix(self.colors.bottom[0], self.colors.bottom[1], (c.u + 1.0 - down) * 0.5), bottom);
        }
        px
    }
}

/// Pixels of the rectangle `area` (x, y, width, height in physical pixels) of the "Living PC"
/// backdrop of a `width × height` window; see `Sky::new` for `soft`.
pub fn sky(width: u32, height: u32, dark: bool, area: [i32; 4], soft: f32) -> Vec<[u8; 3]> {
    let [x, y, w, h] = area;
    let (w, h) = (w.max(0), h.max(0));
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let sky = Sky::new(width, height, dark, x, w as u32, soft);
    let mut pixels = Vec::with_capacity(w as usize * h as usize);
    for y in y..y + h {
        pixels.extend((0..w).map(|i| {
            let noise = grain(x + i, y);
            sky.at(i as usize, y).map(|v| (v + 0.5 + noise) as u8)
        }));
    }
    pixels
}

/// Height and slope of a wave edge at `x`, all in the units of `PICTURE`.
fn edge_at(edge: &Edge, x: f32) -> (f32, f32) {
    let [a, b, c, d] = if x < edge[0][3].0 { edge[0] } else { edge[1] };
    let point = |a: f32, b: f32, c: f32, d: f32, t: f32| {
        let s = 1.0 - t;
        s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
    };
    let speed = |a: f32, b: f32, c: f32, d: f32, t: f32| {
        let s = 1.0 - t;
        3.0 * (s * s * (b - a) + 2.0 * s * t * (c - b) + t * t * (d - c))
    };
    // `x` only grows with `t`: halving finds it, to a thousandth of a pixel after 20 steps.
    let (mut from, mut to) = (0.0, 1.0);
    for _ in 0..20 {
        let t = (from + to) / 2.0;
        if point(a.0, b.0, c.0, d.0, t) < x {
            from = t;
        } else {
            to = t;
        }
    }
    let t = (from + to) / 2.0;
    (point(a.1, b.1, c.1, d.1, t), speed(a.1, b.1, c.1, d.1, t) / speed(a.0, b.0, c.0, d.0, t))
}

/// Less than half a colour step of noise (-0.5..0.5, the same for a pixel every time), added before
/// rounding: a gradient a few steps long would otherwise show as bands.
#[inline]
pub fn grain(x: i32, y: i32) -> f32 {
    // Interleaved gradient noise: neighbouring pixels differ, so it averages out in a few of them.
    // The part over the whole number is taken by hand: `fract` calls a function on plain x86-64.
    let part = |v: f32| v - v as i32 as f32;
    part(52.982_918 * part(0.067_110_56 * x.max(0) as f32 + 0.005_837_15 * y.max(0) as f32)) - 0.5
}

#[inline]
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

/// Smoothstep: 0 up to `t` = 0, 1 from `t` = 1. As the edge of something blurred it is close to a
/// Gaussian, but ends at a finite distance and needs no `exp`.
#[inline]
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
        let hex = |c: Rgb8Pixel| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
        // The corners lie at the ends of the gradient line.
        assert_eq!(hex(px(0, 0)), p.bg);
        assert_eq!(hex(px(199, 99)), p.bg_2);
    }

    #[test]
    fn wave_edges_follow_their_curves() {
        for edge in [&TOP_EDGE, &BOTTOM_EDGE] {
            for (x, y) in [edge[0][0], edge[0][3], edge[1][3]] {
                assert!((edge_at(edge, x).0 - y).abs() < 0.01, "{x} {y}");
            }
            // One smooth line: no step or kink where the two curves meet.
            let join = edge[0][3].0;
            let (left, right) = (edge_at(edge, join - 0.01), edge_at(edge, join + 0.01));
            assert!((left.0 - right.0).abs() < 0.02 && (left.1 - right.1).abs() < 0.01);
        }
        let highest = (0..1120).map(|x| edge_at(&BOTTOM_EDGE, x as f32).0).fold(f32::MAX, f32::min);
        assert!((highest - BOTTOM_TOP).abs() < 1.0);
    }

    #[test]
    fn a_part_of_the_sky_is_the_same_as_in_the_whole() {
        let (w, h) = (1400, 777);
        for soft in [CRISP, 83.0] {
            let whole = sky(w, h, true, [0, 0, w as i32, h as i32], soft);
            assert_eq!(whole.len(), (w * h) as usize);
            let [x, y, cols, rows] = [1031, 401, 337, 376];
            let part = sky(w, h, true, [x, y, cols, rows], soft);
            for (i, line) in part.chunks(cols as usize).enumerate() {
                let start = (y as usize + i) * w as usize + x as usize;
                assert_eq!(line, &whole[start..start + cols as usize], "row {i}");
            }
        }
        assert!(sky(0, 0, false, [0, 0, 0, 0], CRISP).is_empty());
    }

    #[test]
    fn sky_has_the_colours_the_contrast_tests_check() {
        for (dark, colors) in [(false, &DAY), (true, &NIGHT)] {
            let p = themes::palette("pc", dark);
            let shown = [colors.base[0], colors.base[2], colors.top[0], colors.bottom[1]];
            for (hex, color) in [&p.bg, &p.bg_2, &p.spot1.color, &p.spot2.color].into_iter().zip(shown) {
                assert_eq!(*hex, format!("#{:02x}{:02x}{:02x}", color[0] as u8, color[1] as u8, color[2] as u8));
            }
        }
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

    #[test]
    fn a_window_without_a_size_has_no_backdrop() {
        for id in themes::THEMES {
            assert!(pixels(id, false, 0, 0).is_none(), "{id}");
        }
        assert!(pixels("pc", false, 40, 30).is_some());
    }
}
