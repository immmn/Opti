//! The pictures of the dial: what stands still is one picture each, what moves is drawn into small
//! ones of its own, so the window redraws only them. Sizes are those of the sketch
//! (`docs/design/knob-variants`) times `Place::unit`; the parts themselves are rendered in Blender.

use super::liquid::{Channel, Layer, Liquid, Rgb, Seg, CAPSULE};
use crate::livepc::layers::{resize, unwebp, Raw, Sprite, K};
use std::f32::consts::{FRAC_PI_4, PI, TAU};
use tiny_skia::{FillRule, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

type Point = [f32; 2];
/// Colour multiplied by alpha, 0–255.
type Ink = [f32; 4];

/// Where everything stands on the page, logical pixels from the stage's corner.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Place {
    pub unit: f32,
    pub knob: Point,
    /// The middle of the capsule's glass.
    pub cell: Point,
    /// Left, width and height of a card; the next one is `card_step` lower.
    pub cards: f32,
    pub card_w: f32,
    pub card_h: f32,
    pub card_step: f32,
    /// The side of a vessel's square and its left edge; it is in the middle of its card.
    pub vessel: f32,
    pub vessel_x: f32,
}

const RING: f32 = 160.0;
/// From the knob's middle to the capsule and from it to the cards.
const TO_CELL: f32 = 248.0;
const TO_CARDS: f32 = 108.0;
const CARD_GAP: f32 = 10.0;
/// The cards are at least this wide.
const CARD_W: f32 = 400.0;
/// The largest unit: the parts are rendered for it at 200 %.
const MOST: f32 = 1.5;
/// Pixels of the sketch in a unit of the capsule's model; the glass and the picture in it.
const CELL: f32 = 14.4;
const PICTURE: [f32; 2] = [10.4, 23.0];
const GLASS: Point = [4.65, 11.2];
/// Left, top, right, bottom of the inside of the glass in the picture.
const INSIDE: [f32; 4] = [2.0, 5.5, 7.3, 16.9];
/// Tubes leave the capsule so far below its middle.
const MOUTHS: [f32; 3] = [-2.7, 0.0, 2.7];
/// The side of a port's picture; from its middle to the end of the flange; from there back to the end of the tube.
const PORT: f32 = 27.0;
const PORT_END: f32 = 9.5;
const PORT_IN: f32 = 17.0;
/// Room for the shadow around the parts, as in `app_assets.py`.
const PADS: [f32; 2] = [50.0, 44.0];

impl Place {
    pub fn of(w: f32, h: f32) -> Place {
        let mut unit = MOST;
        loop {
            let place = Place::at(unit, w, h);
            let low = (0.707 * RING * unit + 67.0).max(185.0 * unit);
            if unit <= 0.4 || (place.card_w >= CARD_W && RING * unit + 73.0 + low <= h) {
                return place;
            }
            unit -= 0.01;
        }
    }

    fn at(unit: f32, w: f32, h: f32) -> Place {
        let ring = RING * unit;
        let above = ring + 73.0;
        let below = (0.707 * ring + 67.0).max(185.0 * unit);
        let knob = [ring + 90.0, above + ((h - above - below) / 2.0).max(0.0)];
        // Beside the name at the end of the scale.
        let cell = knob[0] + (TO_CELL * unit).max(0.707 * (ring + 59.0) + 26.0 + 62.0 * unit);
        let cards = (cell + TO_CARDS * unit).round();
        let card_h = ((h - 2.0 * CARD_GAP) / 3.0).floor();
        Place {
            unit,
            knob,
            cell: [cell, knob[1] - 17.0 * unit],
            cards,
            card_w: w - cards,
            card_h,
            card_step: card_h + CARD_GAP,
            vessel: (98.0 * unit).min(card_h - 20.0),
            vessel_x: cards + 26.0 * unit,
        }
    }

    /// Room for that name: up to the edge of the page and, on the right, to the capsule.
    pub fn mark_room(&self, n: usize, of: usize) -> f32 {
        let x = self.mark(n, of)[0];
        let right = self.cell[0] - GLASS[0] * CELL * self.unit - x;
        2.0 * (x + 4.0).min(if x > self.knob[0] + 1.0 { right } else { 70.0 }).min(70.0)
    }

    /// Where the name of a mark stands: 0 — off, then the scenes.
    pub fn mark(&self, n: usize, of: usize) -> Point {
        let a = angle(n as f32, of);
        polar(self.knob, a, RING * self.unit + 48.0 + 16.0 * a.sin().abs())
    }

    fn inlet(&self, n: usize) -> Point {
        let top = self.card_step * n as f32 + (self.card_h - self.vessel) / 2.0;
        let [x, y] = SHAPES[n].inlet;
        [self.vessel_x + x * self.vessel / GRID, top + y * self.vessel / GRID]
    }

    /// The knob's scale value a point of the stage is at.
    pub fn value(&self, [x, y]: Point, of: usize) -> f32 {
        let mut a = (x - self.knob[0]).atan2(self.knob[1] - y);
        if a > 3.0 * FRAC_PI_4 {
            a -= TAU;
        }
        (a + 3.0 * FRAC_PI_4) / PI * (of - 1).max(1) as f32
    }

    /// Half the side of the knob's picture.
    pub fn half(&self) -> f32 {
        133.0 * self.unit
    }
}

/// The scale takes half a turn, from "off" at the bottom left.
fn angle(at: f32, of: usize) -> f32 {
    -3.0 * FRAC_PI_4 + PI * at / (of - 1).max(1) as f32
}

fn polar([x, y]: Point, a: f32, r: f32) -> Point {
    [x + r * a.sin(), y - r * a.cos()]
}

pub const GRID: f32 = 24.0;

/// An outline of an icon in a grid of 24: where the liquid may stand and where the tube's port ends, a little
/// behind the glass.
struct Shape {
    outline: &'static [Point],
    /// The edges of the cube.
    edges: &'static [&'static [Point]],
    bottom: f32,
    top: f32,
    inlet: Point,
}

const SHAPES: [Shape; 3] = [
    Shape { outline: &NOTE, edges: &[], bottom: 22.0, top: 2.6, inlet: [4.6, 18.9] },
    Shape {
        outline: &[[13.6, 1.8], [4.4, 13.2], [10.4, 13.2], [9.3, 22.3], [20.0, 9.4], [13.6, 9.4]],
        edges: &[],
        bottom: 22.3,
        top: 1.8,
        // Under the wing, where the edge is straight.
        inlet: [10.6, 16.7],
    },
    Shape {
        outline: &[[12.0, 2.0], [20.6, 6.8], [20.6, 17.2], [12.0, 22.0], [3.4, 17.2], [3.4, 6.8]],
        edges: &[&[[3.6, 6.9], [12.0, 11.7], [20.4, 6.9]], &[[12.0, 11.7], [12.0, 21.7]]],
        bottom: 22.0,
        top: 2.0,
        inlet: [3.9, 12.0],
    },
];

#[rustfmt::skip]
const NOTE: [Point; 50] = [
    [8.00, 5.40], [20.60, 2.60], [20.60, 16.40], [20.53, 17.10], [20.28, 17.77], [19.86, 18.37], [19.28, 18.88],
    [18.58, 19.27], [17.80, 19.52], [16.97, 19.61], [16.13, 19.54], [15.34, 19.32], [14.62, 18.95], [14.03, 18.46],
    [13.58, 17.86], [13.30, 17.20], [13.20, 16.51], [13.30, 15.81], [13.58, 15.15], [14.03, 14.55], [14.63, 14.06],
    [15.34, 13.70], [16.14, 13.47], [16.97, 13.41], [17.80, 13.50], [17.80, 8.10], [10.80, 9.70], [10.80, 18.80],
    [10.73, 19.50], [10.48, 20.17], [10.06, 20.77], [9.48, 21.28], [8.78, 21.67], [8.00, 21.92], [7.17, 22.01],
    [6.33, 21.94], [5.54, 21.72], [4.82, 21.35], [4.23, 20.86], [3.78, 20.26], [3.50, 19.60], [3.40, 18.91],
    [3.50, 18.21], [3.78, 17.55], [4.23, 16.95], [4.83, 16.46], [5.54, 16.10], [6.34, 15.87], [7.17, 15.81],
    [8.00, 15.90],
];

/// What the parts are painted with.
#[derive(Clone, Copy, PartialEq)]
pub struct Paints {
    pub dark: bool,
    /// Text on the backdrop: the rims of the marks.
    pub text: Rgb,
}

/// A colour and its alpha.
type Tone = (Rgb, f32);

impl Paints {
    fn rim(&self) -> Tone {
        if self.dark {
            ([255; 3], 0.36)
        } else {
            ([0x2a, 0x4a, 0x68], 0.27)
        }
    }
    fn empty(&self) -> Tone {
        (if self.dark { [0x0d, 0x21, 0x36] } else { [0xf2, 0xf8, 0xfc] }, 1.0)
    }
    fn shade(&self) -> Tone {
        if self.dark {
            ([0; 3], 0.22)
        } else {
            ([0x12, 0x30, 0x4c], 0.14)
        }
    }
    fn shine(&self) -> Tone {
        ([255; 3], if self.dark { 0.44 } else { 0.85 })
    }
    fn mark(&self) -> Tone {
        (if self.dark { [0x17, 0x29, 0x3d] } else { [0xfb, 0xfd, 0xff] }, 1.0)
    }
}

/// Lays a colour over what is there; `k` — how much of the pixel it covers.
fn over(under: &mut Ink, (color, alpha): Tone, k: f32) {
    let a = alpha * k.clamp(0.0, 1.0);
    if a > 0.0 {
        for i in 0..3 {
            under[i] = under[i] * (1.0 - a) + f32::from(color[i]) * a;
        }
        under[3] = under[3] * (1.0 - a) + 255.0 * a;
    }
}

fn lay(under: &mut Ink, top: [u8; 4]) {
    let keep = 1.0 - f32::from(top[3]) / 255.0;
    for i in 0..4 {
        under[i] = under[i] * keep + f32::from(top[i]);
    }
}

fn bytes(v: Ink) -> [u8; 4] {
    v.map(|v| (v + 0.5).clamp(0.0, 255.0) as u8)
}

fn ink(v: [u8; 4]) -> Ink {
    v.map(f32::from)
}

/// A picture of its own that is drawn again and again.
#[derive(Default)]
pub struct Piece {
    /// Its corner and size on the stage, physical pixels.
    pub area: [i32; 4],
    pub px: Vec<[u8; 4]>,
}

impl Piece {
    fn around([x0, y0]: Point, [x1, y1]: Point) -> Piece {
        let (x, y) = (x0.floor() as i32, y0.floor() as i32);
        let (w, h) = ((x1.ceil() as i32 - x).max(1), (y1.ceil() as i32 - y).max(1));
        Piece { area: [x, y, w, h], px: vec![[0; 4]; (w * h) as usize] }
    }

    /// The middle of a pixel on the stage.
    fn middle(&self, i: usize) -> Point {
        let w = self.area[2] as usize;
        [self.area[0] as f32 + (i % w) as f32 + 0.5, self.area[1] as f32 + (i / w) as f32 + 0.5]
    }

    /// A soft white disc.
    fn bubble(&mut self, [x, y]: Point, r: f32, alpha: f32) {
        let [left, top, w, h] = self.area;
        let (x, y) = (x - left as f32, y - top as f32);
        let range = |c: f32, most: i32| (c - r - 1.0).floor().max(0.0) as i32..((c + r + 1.0).ceil() as i32).min(most);
        for row in range(y, h) {
            for col in range(x, w) {
                let d = (col as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                let p = &mut self.px[(row * w + col) as usize];
                // Only over what is there: a bubble does not leave its tube.
                let k = (r - d + 0.5).clamp(0.0, 1.0) * f32::from(p[3]) / 255.0;
                if k > 0.0 {
                    let mut v = ink(*p);
                    over(&mut v, ([255; 3], alpha), k);
                    *p = bytes(v);
                }
            }
        }
    }
}

/// For every pixel of a piece: how far the line is, and which part of its length is the nearest.
/// Farther than `reach` it is not looked at.
fn field(piece: &Piece, line: &[Point], reach: f32) -> Vec<(f32, f32)> {
    let mut found = vec![(f32::MAX, 0.0); piece.px.len()];
    let [left, top, w, h] = piece.area;
    let parts = (line.len() - 1) as f32;
    for (n, pair) in line.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]].map(|[x, y]| [x - left as f32, y - top as f32]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let square = (dx * dx + dy * dy).max(1e-6);
        let range = |i: usize, most: i32| {
            let low = (a[i].min(b[i]) - reach).floor().max(0.0) as i32;
            low..((a[i].max(b[i]) + reach).ceil() as i32).min(most)
        };
        for row in range(1, h) {
            for col in range(0, w) {
                let (x, y) = (col as f32 + 0.5 - a[0], row as f32 + 0.5 - a[1]);
                let k = ((x * dx + y * dy) / square).clamp(0.0, 1.0);
                let d = (x - dx * k).hypot(y - dy * k);
                let best = &mut found[(row * w + col) as usize];
                if d < best.0 {
                    *best = (d, (n as f32 + k) / parts);
                }
            }
        }
    }
    found
}

/// A line in steps of the same length.
fn even(at: impl Fn(f32) -> Point) -> (Vec<Point>, f32) {
    const FINE: usize = 256;
    let fine: Vec<Point> = (0..=FINE).map(|i| at(i as f32 / FINE as f32)).collect();
    let mut far = vec![0.0];
    for w in fine.windows(2) {
        far.push(far[far.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let length = far[FINE];
    let steps = ((length / 3.0) as usize).clamp(8, FINE);
    let mut n = 0;
    let line = (0..=steps).map(|i| {
        let goal = length * i as f32 / steps as f32;
        while n + 1 < FINE && far[n + 1] < goal {
            n += 1;
        }
        let k = ((goal - far[n]) / (far[n + 1] - far[n]).max(1e-6)).clamp(0.0, 1.0);
        [0, 1].map(|c| fine[n][c] + (fine[n + 1][c] - fine[n][c]) * k)
    });
    (line.collect(), length)
}

fn bezier([a, b, c, d]: [Point; 4]) -> impl Fn(f32) -> Point {
    move |t| {
        let s = 1.0 - t;
        [0, 1].map(|i| s * s * s * a[i] + 3.0 * s * s * t * b[i] + 3.0 * s * t * t * c[i] + t * t * t * d[i])
    }
}

struct Dot {
    at: usize,
    /// Part of the tube's length, and how much of the pixel the liquid can fill.
    along: f32,
    wet: f32,
    under: Ink,
    over: [u8; 4],
}

/// A glass tube the liquid runs through.
pub struct Tube {
    pub piece: Piece,
    dots: Vec<Dot>,
    line: Vec<Point>,
    length: f32,
    width: f32,
}

impl Tube {
    /// `width` — physical pixels; `u` — a pixel of the sketch.
    fn new(at: impl Fn(f32) -> Point, width: f32, u: f32, paints: &Paints, marks: &[Point]) -> Tube {
        let (line, length) = even(at);
        let reach = width / 2.0 + 2.0 * u + 1.0;
        let edge = |i: usize, f: fn(f32, f32) -> f32, from: f32| line.iter().map(|p| p[i]).fold(from, f);
        let low = [0, 1].map(|i| edge(i, f32::min, f32::MAX) - reach);
        let high = [0, 1].map(|i| edge(i, f32::max, f32::MIN) + reach);
        let piece = Piece::around(low, high);
        let moved = |k: Point| line.iter().map(|p| [p[0] + k[0] * width, p[1] + k[1] * width]).collect::<Vec<_>>();
        let own = field(&piece, &line, reach);
        let shade = field(&piece, &moved([0.16, 0.22]), reach);
        let shine = field(&piece, &moved([-0.15, -0.2]), reach);
        let stroke = |d: f32, width: f32| (width / 2.0 - d + 0.5).clamp(0.0, 1.0);
        let dots = own.iter().enumerate().filter(|(_, (d, _))| *d < reach).map(|(at, &(d, along))| {
            let (mut under, mut top) = ([0.0; 4], [0.0; 4]);
            over(&mut under, paints.rim(), stroke(d, width + 2.5 * u));
            over(&mut under, paints.empty(), stroke(d, width));
            over(&mut top, paints.shade(), stroke(shade[at].0, width * 0.16));
            over(&mut top, paints.shine(), stroke(shine[at].0, width * 0.14));
            let [x, y] = piece.middle(at);
            for m in marks {
                let far = (x - m[0]).hypot(y - m[1]);
                over(&mut top, (paints.text, 1.0), 5.5 * u - far + 0.5);
                over(&mut top, paints.mark(), 3.5 * u - far + 0.5);
            }
            Dot { at, along, wet: stroke(d, width - 5.0 * u), under, over: bytes(top) }
        });
        let dots = dots.collect();
        Tube { piece, dots, line, length, width }
    }

    /// `run` — how far the bubbles have gone.
    pub fn draw(&mut self, segs: &[Seg], run: f32) {
        let end = |v: f32| (v * self.length).clamp(-1.0, self.length + 1.0);
        let segs: Vec<(Rgb, f32, f32)> = segs.iter().map(|s| (s.color, end(s.from), end(s.to))).collect();
        for dot in &self.dots {
            let mut v = dot.under;
            if dot.wet > 0.0 {
                let x = dot.along * self.length;
                for &(color, from, to) in &segs {
                    // The very ends are round: the liquid goes up to them.
                    let after = if from <= 0.0 { 1.0 } else { x - from + 0.5 };
                    let before = if to >= self.length { 1.0 } else { to - x + 0.5 };
                    if to > 0.0 {
                        over(&mut v, (color, 1.0), dot.wet * after.clamp(0.0, 1.0) * before.clamp(0.0, 1.0));
                    }
                }
            }
            lay(&mut v, dot.over);
            self.piece.px[dot.at] = bytes(v);
        }
        let end = segs.iter().map(|s| s.2).fold(0.0, f32::max) / self.length;
        for (i, r) in [2.3f32, 1.6, 2.0, 1.3].into_iter().enumerate() {
            let t = (i as f32 * 0.27 + 0.1 + run).rem_euclid(1.0);
            if t < end - 0.02 {
                let n = t * (self.line.len() - 1) as f32;
                let (a, b) = (self.line[n as usize], self.line[(n as usize + 1).min(self.line.len() - 1)]);
                let side = if i % 2 == 0 { -1.0 } else { 1.0 } * self.width / 9.0;
                let at = [0, 1].map(|c| a[c] + (b[c] - a[c]) * n.fract() + side);
                let alpha = 0.75 * (t * 8.0).min((end - t) * 8.0).clamp(0.0, 1.0);
                self.piece.bubble(at, r * self.width / 18.0, alpha);
            }
        }
    }
}

/// A surface for every column of a vessel: two waves, stronger while the liquid is stirred.
fn wave(columns: usize, top: f32, phase: f32, height: f32) -> Vec<f32> {
    let at = |i: usize| {
        let u = (i as f32 + 0.5) / columns as f32 * TAU;
        top + ((u + phase).sin() + (u * 1.7 - phase * 1.3).sin() * 0.45) * height
    };
    (0..columns).map(at).collect()
}

/// The liquid of a vessel at a pixel: its layers one over another and light on the surface.
struct Pool {
    layers: Vec<(Rgb, Vec<f32>)>,
    light: f32,
    alpha: f32,
}

impl Pool {
    /// `y` gives the row a level stands at.
    fn new(c: &Channel, columns: usize, y: impl Fn(f32) -> f32, stir: [f32; 2], light: (f32, f32)) -> Pool {
        let height = if c.level > 0.01 { stir[0] + c.slosh * stir[1] } else { 0.0 };
        let layer = |(k, l): (usize, &Layer)| {
            let top = y(if k == 0 { c.level } else { l.height });
            (l.color, wave(columns, top, c.phase + k as f32 * 2.0, height))
        };
        let layers = if c.level > 0.0 { c.layers.iter().enumerate().map(layer).collect() } else { Vec::new() };
        Pool { layers, light: light.0, alpha: light.1 }
    }

    fn paint(&self, v: &mut Ink, column: usize, row: usize, mask: f32) {
        let y = row as f32 + 0.5;
        for (color, tops) in &self.layers {
            over(v, (*color, 1.0), (y - tops[column] + 0.5).clamp(0.0, 1.0) * mask);
        }
        if let Some((_, tops)) = self.layers.first() {
            let deep = y - tops[column];
            let k = (deep + 0.5).clamp(0.0, 1.0) * (self.light - deep + 0.5).clamp(0.0, 1.0);
            over(v, ([255; 3], self.alpha), k * mask);
        }
    }
}

/// The shape of an icon, of glass.
pub struct Vessel {
    pub piece: Piece,
    n: usize,
    /// The grid's top left corner in the piece and its step.
    at: Point,
    step: f32,
    mask: Vec<u8>,
    empty: Tone,
    over: Vec<[u8; 4]>,
}

impl Vessel {
    fn new(n: usize, [x, y]: Point, side: f32, paints: &Paints) -> Vessel {
        let step = side / GRID;
        let piece = Piece::around([x - 1.0, y - 1.0], [x + side + 1.0, y + side + 1.0]);
        let at = [x - piece.area[0] as f32, y - piece.area[1] as f32];
        let [_, _, w, h] = piece.area;
        let count = (w * h) as usize;
        let mask = shape(n, [w, h], at, step, None);
        let part = |width: f32| shape(n, [w, h], at, step, Some(width));
        let line = if paints.dark { 0.4 } else { 0.55 };
        let (rim, glint) = (part(line), part(0.7));
        let edges = edges(n, [w, h], at, step, line);
        let shift = (0.75 * step).round() as i32;
        let shine = paints.shine();
        let draw = |i: usize| {
            let mut v = [0.0; 4];
            let own = f32::from(mask[i]) / 255.0;
            over(&mut v, paints.rim(), f32::from(edges[i]) / 255.0 * own);
            // Light along the left edges, inside the glass.
            let (col, row) = (i as i32 % w - shift, i as i32 / w - shift);
            if col >= 0 && row >= 0 {
                let k = f32::from(glint[(row * w + col) as usize]) / 255.0;
                over(&mut v, (shine.0, shine.1 * 0.75), k * own);
            }
            over(&mut v, paints.rim(), f32::from(rim[i]) / 255.0);
            bytes(v)
        };
        let over = (0..count).map(draw).collect();
        Vessel { piece, n, at, step, mask, empty: paints.empty(), over }
    }

    /// The part of a sprite that stands behind the glass is not seen.
    fn cover(&self, mut s: Sprite) -> Sprite {
        let [left, top, w, h] = self.piece.area;
        for (i, p) in s.px.iter_mut().enumerate() {
            let (x, y) = (s.x + i as i32 % s.w - left, s.y + i as i32 / s.w - top);
            if (0..w).contains(&x) && (0..h).contains(&y) {
                let seen = 255 - u32::from(self.mask[(y * w + x) as usize]);
                *p = p.map(|v| (u32::from(v) * seen / 255) as u8);
            }
        }
        s
    }

    pub fn draw(&mut self, c: &Channel) {
        let w = self.piece.area[2] as usize;
        let Shape { bottom, top, .. } = SHAPES[self.n];
        let y = |level: f32| self.at[1] + (bottom + (top - bottom) * level) * self.step;
        let stir = [0.16 * self.step, 1.1 * self.step];
        let pool = Pool::new(c, w, y, stir, (0.9 * self.step, 0.38));
        for (i, p) in self.piece.px.iter_mut().enumerate() {
            if self.mask[i] == 0 && self.over[i][3] == 0 {
                continue;
            }
            let mut v = [0.0; 4];
            if self.mask[i] > 0 {
                over(&mut v, self.empty, 1.0);
                pool.paint(&mut v, i % w, i / w, 1.0);
                let mask = f32::from(self.mask[i]) / 255.0;
                v = v.map(|c| c * mask);
            }
            lay(&mut v, self.over[i]);
            *p = bytes(v);
        }
    }
}

fn path(points: &[Point], closed: bool) -> Option<tiny_skia::Path> {
    let mut b = PathBuilder::new();
    for (i, [x, y]) in points.iter().enumerate() {
        if i == 0 {
            b.move_to(*x, *y);
        } else {
            b.line_to(*x, *y);
        }
    }
    if closed {
        b.close();
    }
    b.finish()
}

fn drawn(size: [i32; 2], draw: impl FnOnce(&mut Pixmap, &Paint)) -> Vec<u8> {
    let Some(mut map) = Pixmap::new(size[0] as u32, size[1] as u32) else { return Vec::new() };
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    draw(&mut map, &paint);
    map.pixels().iter().map(|p| p.alpha()).collect()
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_join: LineJoin::Round, ..Stroke::default() }
}

/// How much of every pixel an icon covers, or a line of this width along its outline.
fn shape(n: usize, size: [i32; 2], at: Point, step: f32, line: Option<f32>) -> Vec<u8> {
    let to = Transform::from_row(step, 0.0, 0.0, step, at[0], at[1]);
    drawn(size, |map, paint| {
        let Some(path) = path(SHAPES[n].outline, true) else { return };
        match line {
            Some(width) => map.stroke_path(&path, paint, &stroke(width), to, None),
            None => map.fill_path(&path, paint, FillRule::Winding, to, None),
        }
    })
}

fn edges(n: usize, size: [i32; 2], at: Point, step: f32, line: f32) -> Vec<u8> {
    let to = Transform::from_row(step, 0.0, 0.0, step, at[0], at[1]);
    drawn(size, |map, paint| {
        for path in SHAPES[n].edges.iter().filter_map(|edge| path(edge, false)) {
            map.stroke_path(&path, paint, &stroke(line), to, None);
        }
    })
}

/// The inside of the capsule's glass: what is behind it, the liquid and the glass in front.
pub struct Glass {
    pub piece: Piece,
    /// The picture's corner in the piece and a unit of the model, physical pixels.
    at: Point,
    step: f32,
    back: Vec<[u8; 4]>,
    front: Vec<[u8; 4]>,
}

impl Glass {
    fn new(corner: Point, step: f32, back: &Sprite, front: &Sprite) -> Glass {
        let [x0, y0, x1, y1] = INSIDE;
        let on = |x: f32, y: f32| [corner[0] + x * step, corner[1] + y * step];
        let piece = Piece::around(on(x0, y0), on(x1, y1));
        let [left, top, w, h] = piece.area;
        let crop = |s: &Sprite| {
            let row = |y: i32| (0..w).map(move |x| (x + left, y + top));
            let at = |(x, y): (i32, i32)| {
                let (x, y) = (x - s.x, y - s.y);
                let known = (0..s.w).contains(&x) && (0..s.h).contains(&y);
                if known {
                    s.px[(y * s.w + x) as usize]
                } else {
                    [0; 4]
                }
            };
            (0..h).flat_map(row).map(at).collect::<Vec<_>>()
        };
        let at = [corner[0] - left as f32, corner[1] - top as f32];
        let (back, front) = (crop(back), crop(front));
        Glass { piece, at, step, back, front }
    }

    pub fn draw(&mut self, c: &Channel) {
        let w = self.piece.area[2] as usize;
        let [x0, y0, x1, y1] = INSIDE;
        let place = |x: f32, y: f32| [self.at[0] + x * self.step, self.at[1] + y * self.step];
        let y = |level: f32| self.at[1] + (y1 + (y0 - y1) * level) * self.step;
        let stir = [0.03 * self.step, 0.3 * self.step];
        let pool = Pool::new(c, w, y, stir, (0.22 * self.step, 0.42));
        for (i, p) in self.piece.px.iter_mut().enumerate() {
            let mut v = ink(self.back[i]);
            pool.paint(&mut v, i % w, i / w, 1.0);
            *p = bytes(v);
        }
        let ([left, _], surface) = (place(0.0, 0.0), y(c.level) + 0.35 * self.step);
        let (stage_x, stage_y) = (self.piece.area[0] as f32, self.piece.area[1] as f32);
        for (i, r) in [0.13f32, 0.09, 0.16, 0.1, 0.12].into_iter().enumerate() {
            let n = i as f32;
            let t = (n * 0.37 + c.phase * 0.06 * (1.0 + (n % 2.0) * 0.4)).fract();
            let up = place(0.0, 16.7 + (y0 - 16.7) * t)[1];
            if c.level > 0.0 && up > surface {
                let x = left + (2.8 + (n * 1.7) % 3.8 + (t * 14.0 + n).sin() * 0.16) * self.step;
                let alpha = 0.6 * (t * 9.0).min((up - surface) / self.step * 2.0).clamp(0.0, 1.0);
                self.piece.bubble([stage_x + x, stage_y + up], r * self.step, alpha);
            }
        }
        // The glass is round: dark at the sides, two lines of light on the left.
        let night: Rgb = [0x04, 0x12, 0x1f];
        let stops =
            [(0.0, night, 0.5), (0.2, night, 0.06), (0.45, [255; 3], 0.1), (0.78, night, 0.04), (1.0, night, 0.46)];
        let shade = |k: f32| {
            let n = stops.windows(2).position(|s| k <= s[1].0).unwrap_or(stops.len() - 2);
            let (a, b) = (stops[n], stops[n + 1]);
            let t = ((k - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            (
                [0, 1, 2].map(|i| (f32::from(a.1[i]) + (f32::from(b.1[i]) - f32::from(a.1[i])) * t) as u8),
                a.2 + (b.2 - a.2) * t,
            )
        };
        let shades: Vec<Tone> =
            (0..w).map(|x| shade(((x as f32 + 0.5 - self.at[0]) / self.step - x0) / (x1 - x0))).collect();
        for (i, p) in self.piece.px.iter_mut().enumerate() {
            let mut v = ink(*p);
            over(&mut v, shades[i % w], 1.0);
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            for (at, end) in [(2.75, 16.2), (3.2, 12.6)] {
                let [line, from] = place(at, 6.2);
                let d = (x - line).hypot(y - y.clamp(from, place(at, end)[1]));
                over(&mut v, ([255; 3], 0.5), 0.12 * self.step - d + 0.5);
            }
            lay(&mut v, self.front[i]);
            *p = bytes(v);
        }
    }
}

/// The mark on the knob, lit with the scene's colour.
pub struct Needle {
    pub piece: Piece,
    middle: Point,
    u: f32,
}

impl Needle {
    fn new(middle: Point, u: f32) -> Needle {
        let r = 80.0 * u;
        let piece = Piece::around([middle[0] - r, middle[1] - r], [middle[0] + r, middle[1] + r]);
        Needle { piece, middle, u }
    }

    pub fn draw(&mut self, a: f32, color: Rgb) {
        let u = self.u;
        let [from, to] = [35.5 * u, 72.5 * u].map(|r| polar(self.middle, a, r));
        let line = field(&self.piece, &[from, to], 8.0 * u);
        for (p, (d, _)) in self.piece.px.iter_mut().zip(line) {
            let mut v = [0.0; 4];
            if d < 8.0 * u {
                over(&mut v, ([0x0b, 0x23, 0x38], 0.4), 6.0 * u - d + 0.5);
                over(&mut v, (color, 1.0), 4.5 * u - d + 0.5);
                // Cut into the metal: its edge is darker.
                over(&mut v, ([0; 3], 0.2), (d - 3.2 * u + 0.5).clamp(0.0, 1.0) * (4.5 * u - d + 0.5).clamp(0.0, 1.0));
            }
            *p = bytes(v);
        }
    }
}

/// The rendered parts, unpacked.
pub struct Raws([Raw; 5]);

impl Raws {
    pub fn load() -> Option<Raws> {
        let files: [&[u8]; 5] = [
            include_bytes!("../../assets/dial/knob.webp"),
            include_bytes!("../../assets/dial/cellb.webp"),
            include_bytes!("../../assets/dial/cellf.webp"),
            include_bytes!("../../assets/dial/collar.webp"),
            include_bytes!("../../assets/dial/port.webp"),
        ];
        let [a, b, c, d, e] = files.map(unwebp);
        Some(Raws([a?, b?, c?, d?, e?]))
    }
}

/// A part `w` × `h` physical pixels with its corner at a point of the stage.
fn part(raw: &Raw, [x, y]: Point, [w, h]: Point) -> Sprite {
    resize(raw, [x, y, w, h].map(|v| v.round() as i32), K)
}

/// The same turned around its middle.
fn turned(s: &Sprite, a: f32) -> Sprite {
    let (cx, cy) = (s.x as f32 + s.w as f32 / 2.0, s.y as f32 + s.h as f32 / 2.0);
    let (sin, cos) = a.sin_cos();
    let at = |i: i32| {
        let (x, y) = ((s.x + i % s.w) as f32 + 0.5 - cx, (s.y + i / s.w) as f32 + 0.5 - cy);
        s.sample(cx + x * cos + y * sin, cy - x * sin + y * cos)
    };
    Sprite { px: (0..s.w * s.h).map(at).collect(), ..*s }
}

/// All the pictures of the stage at one size.
pub struct Art {
    pub place: Place,
    /// What lies over the tubes and never changes.
    pub still: Vec<Sprite>,
    ring: Tube,
    /// To the vessels, and the last one from the knob to the capsule.
    tubes: [Tube; 4],
    vessels: [Vessel; 3],
    glass: Glass,
    needle: Needle,
    marks: usize,
}

impl Art {
    /// `marks` — how many places the knob has.
    pub fn new(raws: &Raws, place: Place, scale: f32, marks: usize, paints: &Paints) -> Art {
        let u = place.unit * scale;
        let far = |p: Point| p.map(|v| v * scale);
        let (knob, cell) = (far(place.knob), far(place.cell));
        let on = |x: f32, y: f32| [cell[0] + x * CELL * u, cell[1] + y * CELL * u];
        let inlets = [0, 1, 2].map(|n| far(place.inlet(n)));
        let ring = |t: f32| polar(knob, angle(t, 2), RING * u);
        let dots: Vec<Point> = (0..marks).map(|n| polar(knob, angle(n as f32, marks), RING * u)).collect();
        let tube = |points: [Point; 4]| Tube::new(bezier(points), 18.0 * u, u, paints, &[]);
        let out = |n: usize| {
            let ([x0, y0], [end, y1]) = (on(5.0, MOUTHS[n]), inlets[n]);
            let x1 = end - PORT_IN * u;
            let k = (x1 - x0) * 0.55;
            tube([[x0, y0], [x0 + k, y0], [x1 - k, y1], [x1, y1]])
        };
        let start = polar(knob, 3.0 * FRAC_PI_4, 126.0 * u);
        let feed = tube([
            start,
            [start[0] + 66.0 * u, start[1] + 66.0 * u],
            [cell[0], cell[1] + 262.0 * u],
            [cell[0], cell[1] + 153.0 * u],
        ]);

        let Raws([knob_raw, back, front, collar, port]) = raws;
        let around = |raw: &Raw, m: Point, w: f32| {
            let h = w * raw.1 as f32 / raw.0 as f32;
            part(raw, [m[0] - w / 2.0, m[1] - h / 2.0], [w, h])
        };
        let corner = on(-GLASS[0], -GLASS[1]);
        let size = PICTURE.map(|v| v * CELL * u);
        let pad = PADS[1] * u;
        let back = part(back, corner.map(|v| v - pad), size.map(|v| v + 2.0 * pad));
        let front = part(front, corner, size);
        let glass = Glass::new(corner, CELL * u, &back, &front);
        let vessels = [0, 1, 2].map(|n| {
            let top = place.card_step * n as f32 + (place.card_h - place.vessel) / 2.0;
            Vessel::new(n, far([place.vessel_x, top]), place.vessel * scale, paints)
        });
        let mut still = vec![turned(&around(collar, polar(knob, 3.0 * FRAC_PI_4, 138.0 * u), 40.0 * u), FRAC_PI_4)];
        still.extend([0, 1, 2].map(|n| {
            let [x, y] = inlets[n];
            vessels[n].cover(around(port, [x - PORT_END * u, y], PORT * u))
        }));
        still.push(around(knob_raw, knob, 2.0 * (133.0 + PADS[0]) * u));
        still.extend([back, front]);
        Art {
            place,
            still,
            ring: Tube::new(ring, 20.0 * u, u, paints, &dots),
            tubes: [out(0), out(1), out(2), feed],
            vessels,
            glass,
            needle: Needle::new(knob, u),
            marks,
        }
    }

    pub fn marks(&self) -> usize {
        self.marks
    }

    /// Draws one of the moving pictures; the last two lie over the parts, the others under them.
    pub fn draw(&mut self, n: usize, l: &Liquid, lamp: Rgb) -> &Piece {
        let run = |c: &Channel| c.run + l.clock * 0.035;
        match n {
            0..=3 => {
                let c = &l.channels[n];
                self.tubes[n].draw(&c.segs, run(c));
                &self.tubes[n].piece
            }
            4..=6 => {
                self.vessels[n - 4].draw(&l.channels[n - 4]);
                &self.vessels[n - 4].piece
            }
            7 => {
                let to = l.at / (self.marks - 1).max(1) as f32;
                let seg = Seg { color: lamp, from: 0.0, to: to.clamp(0.0, 1.0) };
                self.ring.draw(if l.at > 0.0 { std::slice::from_ref(&seg) } else { &[] }, l.clock * 0.035);
                &self.ring.piece
            }
            8 => {
                self.needle.draw(angle(l.at, self.marks), mix([0xf7, 0xfb, 0xff], lamp, l.at.clamp(0.0, 1.0)));
                &self.needle.piece
            }
            _ => {
                self.glass.draw(&l.channels[CAPSULE]);
                &self.glass.piece
            }
        }
    }
}

/// The moving pictures in `Art::draw`, and how many of them lie under the still parts.
pub const PIECES: usize = 10;
pub const UNDER: usize = 8;

fn lab(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.4122 * r + 0.5363 * g + 0.0515 * b).cbrt();
    let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
    let s = (0.0883 * r + 0.2817 * g + 0.63 * b).cbrt();
    [0.2105 * l + 0.7936 * m - 0.0041 * s, 1.978 * l - 2.4286 * m + 0.4506 * s, 0.026 * l + 0.7828 * m - 0.8088 * s]
}

/// Between two colours without the grey in the middle that plain RGB gives (OKLab).
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    if t <= 0.0 || a == b {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let (a, b) = (lab(a), lab(b));
    let [l, m, s] = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let cube = |v: f32| v * v * v;
    let (x, y, z) =
        (cube(l + 0.3963 * m + 0.2158 * s), cube(l - 0.1056 * m - 0.0639 * s), cube(l - 0.0895 * m - 1.2915 * s));
    [4.0767 * x - 3.3077 * y + 0.231 * z, -1.2685 * x + 2.6098 * y - 0.3413 * z, -0.0042 * x - 0.7034 * y + 1.7076 * z]
        .map(|v| {
            let v = v.clamp(0.0, 1.0);
            let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (v * 255.0 + 0.5) as u8
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_any_window() {
        for (w, h) in
            [(884.0, 332.0), (1016.0, 452.0), (1016.0, 479.0), (1400.0, 600.0), (1816.0, 812.0), (2400.0, 1200.0)]
        {
            let p = Place::of(w, h);
            let ring = RING * p.unit;
            assert!(p.card_w >= CARD_W, "{w}×{h}: {p:?}");
            assert!((p.cards + p.card_w - w).abs() < 0.01 && p.card_h * 3.0 + 20.0 <= h);
            assert!(p.knob[1] - ring - 72.0 >= 0.0, "{w}×{h}: the upper name is on the stage");
            let (low, feed) = (p.mark(0, 5)[1] + 25.0, p.cell[1] + 200.0 * p.unit);
            assert!(low <= h && feed <= h + 1.0, "{w}×{h}: {low} {feed}");
            // The last name and the plate of the capsule do not touch.
            assert!(p.mark(4, 5)[0] + 24.0 <= p.cell[0] - 4.2 * CELL * p.unit, "{w}×{h}");
        }
    }

    #[test]
    fn a_point_on_the_scale_gives_its_mark() {
        let p = Place::of(1016.0, 452.0);
        for n in 0..5 {
            assert!((p.value(p.mark(n, 5), 5) - n as f32).abs() < 0.01, "{n}");
        }
    }

    #[test]
    fn a_tube_fills_up_to_the_end_of_its_liquid() {
        let paints = Paints { dark: false, text: [0; 3] };
        let mut tube = Tube::new(|t| [10.0 + 100.0 * t, 20.0], 18.0, 1.0, &paints, &[]);
        let red = [255, 0, 0];
        tube.draw(&[Seg { color: red, from: 0.0, to: 0.5 }], 0.0);
        let [left, top, w, _] = tube.piece.area;
        let at = |x: i32| tube.piece.px[((24 - top) * w + x - left) as usize];
        assert!(at(30)[0] > 200 && at(30)[1] < 40, "{:?}", at(30));
        assert!(at(80)[1] > 200, "{:?}", at(80));
        assert!((tube.length - 100.0).abs() < 0.1);
    }

    #[test]
    fn vessels_and_the_capsule_show_their_level() {
        let raws = Raws::load().expect("built into the exe");
        let paints = Paints { dark: false, text: [0; 3] };
        let mut art = Art::new(&raws, Place::of(1016.0, 452.0), 1.0, 5, &paints);
        let mut l = Liquid::default();
        let blue = |piece: &Piece| piece.px.iter().filter(|p| p[2] > 180 && p[0] < 90).count();
        let empty: Vec<usize> = (0..PIECES).map(|n| blue(art.draw(n, &l, [0x2b, 0x86, 0xf5]))).collect();
        l.set(Some((0, [0x2b, 0x86, 0xf5])), [0.93, 0.5, 0.0]);
        l.settle();
        let full: Vec<usize> = (0..PIECES).map(|n| blue(art.draw(n, &l, [0x2b, 0x86, 0xf5]))).collect();
        for n in [0, 1, 3, 4, 5, 7, 8, 9] {
            assert!(full[n] > empty[n] + 100, "{n}: {} {}", empty[n], full[n]);
        }
        for n in [2, 6] {
            assert_eq!(full[n], empty[n], "{n} stays empty");
        }
    }

    #[test]
    fn colours_mix_without_grey() {
        let (a, b) = ([0x2b, 0x86, 0xf5], [0x12, 0xa8, 0x8f]);
        assert_eq!((mix(a, b, 0.0), mix(a, b, 1.0)), (a, b));
        let near = mix(a, b, 0.001);
        assert!((0..3).all(|i| near[i].abs_diff(a[i]) <= 2), "{near:?}");
    }
}
