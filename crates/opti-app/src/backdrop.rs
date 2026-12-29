//! The window backdrop: a gradient with two waves in the hues of the chosen eye (`sky`), drawn once into an
//! image at the window's physical size.
//!
//! Drawn by Slint itself the backdrop is computed again under every partial redraw: the live numbers on
//! Home then cost about three times the CPU. A ready image is only copied, and an RGB one (no alpha)
//! also tells the renderer that nothing under it shows.
//!
//! The glass cards (`glass.rs`) take the blurred waves behind them from here too.
//!
//! The soft shadow under the menu over the page is drawn here too (`menu_shadow`): the software
//! renderer draws no `drop-shadow`.

use crate::{MainWindow, Theme};
use slint::{ComponentHandle, Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::cell::RefCell;
use std::time::Duration;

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
    /// Eye and mode of the image the window shows now.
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
    // Nothing drawn yet (the first show): at once.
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
    let key = (eye(), dark);
    let theme = ui.global::<Theme>();
    let shown = theme.get_backdrop().size();
    if (shown.width, shown.height) == (width, height) && DRAWN.with(|d| d.borrow().as_ref() == Some(&key)) {
        return;
    }
    let image = pixels(dark, width, height).map(Image::from_rgb8).unwrap_or_default();
    theme.set_backdrop(image);
    DRAWN.with(|d| *d.borrow_mut() = Some(key));
}

/// The chosen eye: its palette, its waves.
pub fn eye() -> String {
    crate::state::app().settings().eye.clone()
}

/// The backdrop of the window in a picture of another size.
pub fn picture([w, h]: [i32; 2]) -> Vec<[u8; 3]> {
    sky(w as u32, h as u32, !crate::ui::light_theme(), [0, 0, w, h], CRISP)
}

/// `None` when there is nothing to draw. An empty image instead would crash the renderer, and a new
/// window is 0 x 0 at first.
fn pixels(dark: bool, width: u32, height: u32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    if width == 0 || height == 0 {
        return None;
    }
    let pixels = sky(width, height, dark, [0, 0, width as i32, height as i32], CRISP);
    Some(SharedPixelBuffer::clone_from_slice(pixels.as_flattened(), width, height))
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
/// from its bottom left up to the right. The ends of the waves next to the text are also the waves
/// of the palettes in `data/themes.json`, where the contrast tests see them.
#[derive(Clone, Copy)]
struct SkyColors {
    base: [Rgb; 3],
    top: [Rgb; 2],
    bottom: [Rgb; 2],
}

/// What an eye gives the window besides its palette in `data/themes.json`: the waves, the colour of lines, bars
/// and links by day and by night, the shadow of the glass. Made by `docs/design/eye-variants/eyethemes.py`.
struct Air {
    id: &'static str,
    day: SkyColors,
    night: SkyColors,
    accent: [u32; 2],
    shade: Rgb,
}

const AIRS: [Air; 7] = [
    Air {
        id: "opti",
        day: SkyColors {
            base: [rgb(0xcfdafb), rgb(0xeef0fd), rgb(0xdfdcfb)],
            top: [rgb(0x93a4f7), rgb(0xdfe3fe)],
            bottom: [rgb(0xdfe0fd), rgb(0xa9b2f8)],
        },
        night: SkyColors {
            base: [rgb(0x3b3aa8), rgb(0x1b1750), rgb(0x0a0820)],
            top: [rgb(0x5259d6), rgb(0x2f2a92)],
            bottom: [rgb(0x1c1758), rgb(0x080618)],
        },
        accent: [0x5a49d6, 0xa99cff],
        shade: rgb(0x3c3a6f),
    },
    Air {
        id: "flower",
        day: SkyColors {
            base: [rgb(0xf8d0d2), rgb(0xfcecec), rgb(0xf6d6d9)],
            top: [rgb(0xf0838e), rgb(0xfbdde0)],
            bottom: [rgb(0xf9d5d9), rgb(0xee929c)],
        },
        night: SkyColors {
            base: [rgb(0x96182f), rgb(0x3d0a18), rgb(0x140308)],
            top: [rgb(0xc62a43), rgb(0x86152c)],
            bottom: [rgb(0x460c1b), rgb(0x0e0205)],
        },
        accent: [0xc21f3c, 0xff8f92],
        shade: rgb(0x682c34),
    },
    Air {
        id: "tide",
        day: SkyColors {
            base: [rgb(0xbfe3f7), rgb(0xe9f3f8), rgb(0xd3e8f6)],
            top: [rgb(0x74c0ee), rgb(0xd9eefa)],
            bottom: [rgb(0xd5ebf8), rgb(0x8accf0)],
        },
        night: SkyColors {
            base: [rgb(0x14619f), rgb(0x0a2b50), rgb(0x04101f)],
            top: [rgb(0x1c71b8), rgb(0x125a98)],
            bottom: [rgb(0x0b3058), rgb(0x030b16)],
        },
        accent: [0x0f7ad1, 0x5fb4ff],
        shade: rgb(0x1b4568),
    },
    Air {
        id: "dawn",
        day: SkyColors {
            base: [rgb(0xffe6c0), rgb(0xfff5e8), rgb(0xffe0c4)],
            top: [rgb(0xffb85c), rgb(0xffeacb)],
            bottom: [rgb(0xffe3bd), rgb(0xffbf74)],
        },
        night: SkyColors {
            base: [rgb(0xa94a16), rgb(0x451a09), rgb(0x170803)],
            top: [rgb(0xb8531a), rgb(0x9c4213)],
            bottom: [rgb(0x4f1f0c), rgb(0x100502)],
        },
        accent: [0xb8480b, 0xffb36b],
        shade: rgb(0x682f12),
    },
    Air {
        id: "eclipse",
        day: SkyColors {
            base: [rgb(0xd8caf8), rgb(0xf1ecfc), rgb(0xe4daf9)],
            top: [rgb(0xb299ef), rgb(0xe8dffb)],
            bottom: [rgb(0xe3d7fa), rgb(0xbfa8f2)],
        },
        night: SkyColors {
            base: [rgb(0x4f2a9e), rgb(0x210f4a), rgb(0x0b051b)],
            top: [rgb(0x7a47dc), rgb(0x472590)],
            bottom: [rgb(0x26124f), rgb(0x080314)],
        },
        accent: [0x6a35c9, 0xc4a2ff],
        shade: rgb(0x48356e),
    },
    Air {
        id: "wings",
        day: SkyColors {
            base: [rgb(0xbfebd9), rgb(0xebf8f2), rgb(0xd2f0e4)],
            top: [rgb(0x76d3b1), rgb(0xd6f3e6)],
            bottom: [rgb(0xcdf0e1), rgb(0x8adbbd)],
        },
        night: SkyColors {
            base: [rgb(0x0c6b50), rgb(0x063326), rgb(0x02110d)],
            top: [rgb(0x0e7858), rgb(0x0a6349)],
            bottom: [rgb(0x083a2c), rgb(0x010c09)],
        },
        accent: [0x0a7558, 0x62dfaf],
        shade: rgb(0x014f3a),
    },
    Air {
        id: "shutter",
        day: SkyColors {
            base: [rgb(0xe2e3e7), rgb(0xf5f5f7), rgb(0xe4e5e9)],
            top: [rgb(0xbcbfc7), rgb(0xe8e9ed)],
            bottom: [rgb(0xe0e1e6), rgb(0xb9bcc5)],
        },
        night: SkyColors {
            base: [rgb(0x4d5059), rgb(0x212328), rgb(0x0b0c0e)],
            top: [rgb(0x6d717c), rgb(0x474a53)],
            bottom: [rgb(0x292b31), rgb(0x070809)],
        },
        accent: [0x3a3d45, 0xd9dbe2],
        shade: rgb(0x404247),
    },
];

/// That of the eye of this moment.
fn air() -> &'static Air {
    let eye = eye();
    AIRS.iter().find(|a| a.id == eye).unwrap_or(&AIRS[0])
}

pub fn accent(dark: bool) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | air().accent[usize::from(dark)])
}

pub fn shade() -> Rgb {
    air().shade
}

/// Where the middle colour of `base` sits.
const BASE_MIDDLE: f32 = 0.55;

/// `soft` of the backdrop itself: the edges are only antialiased.
pub const CRISP: f32 = 1.5;

/// The backdrop of a `width × height` window, one column of numbers per pixel column.
pub struct Sky {
    colors: SkyColors,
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
        let colors = if dark { air().night } else { air().day };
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

/// Pixels of the rectangle `area` (x, y, width, height in physical pixels) of the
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

#[cfg(test)]
mod tests {
    use super::*;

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
        for (i, air) in AIRS.iter().enumerate() {
            assert_eq!(air.id, opti_core::settings::EYES[i]);
            for (dark, colors) in [(false, &air.day), (true, &air.night)] {
                let p = opti_core::themes::palette(air.id, dark);
                let shown = [colors.base[0], colors.base[2], colors.top[0], colors.bottom[1]];
                for (hex, color) in [&p.bg, &p.bg_2, &p.wave_1, &p.wave_2].into_iter().zip(shown) {
                    assert_eq!(*hex, format!("#{:02x}{:02x}{:02x}", color[0] as u8, color[1] as u8, color[2] as u8));
                }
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
    fn a_window_without_a_size_has_no_backdrop() {
        assert!(pixels(false, 0, 0).is_none());
        assert!(pixels(false, 40, 30).is_some());
    }
}
