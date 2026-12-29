//! The "paper waves" launch screen from docs/design/splash-variants: ribbons drift around the open
//! eye while Opti starts, then the ribbons, lids, iris and star fly into the menu sign one by one.
//!
//! Units are those of the eye art: the window is 1120 wide, the eye is at 0, 0.

use super::*;
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex};
use tiny_skia::{FilterQuality, Mask};

/// How long the elements fly, ms.
const FLOW: f32 = opti_core::splash::FLOW_MS as f32;
/// When the lids, the iris and the star reach the sign, as shares of `FLOW`.
const LAND: [f32; 3] = [0.6, 0.7, 0.74];

/// The window in physical pixels and the place of the menu sign in it.
#[derive(Clone, Copy, PartialEq)]
pub struct View {
    pub w: u32,
    pub h: u32,
    /// Centre and size of the sign.
    pub sign: (f32, f32, f32),
    /// The menu tile under the sign is dark.
    pub dark_tile: bool,
}

impl View {
    fn scale(&self) -> f32 {
        self.w as f32 / 1120.
    }

    fn eye(&self) -> Point {
        // Whole pixels: the first frame of the flight then matches the last one before it.
        Point::from_xy((self.w as f32 / 2.).round(), (self.h as f32 * 0.417).round())
    }

    fn base(&self) -> Transform {
        let (at, k) = (self.eye(), self.scale());
        Transform::from_translate(at.x, at.y).pre_scale(k, k)
    }
}

/// Backdrop, dark edge, pigment, light edge, accent, text; `lift` lightens the dark ink of an eye
/// made for a light backdrop.
struct Palette {
    colors: [&'static str; 6],
    lift: Option<&'static str>,
}

fn palette(i: usize, dark: bool) -> Palette {
    let (colors, lift) = match (i, dark) {
        (0, _) => (["230d1b", "200617", "be1735", "ff9c91", "ff4c56", "fff0df"], None),
        (1, false) => (["e9f6fc", "092447", "1079b7", "9eddfb", "ff956d", "102c4c"], None),
        (1, true) => (["0c1b33", "040b18", "1580c4", "aee2fb", "ff956d", "eaf6ff"], Some("aee2fb")),
        (2, false) => (["fff2df", "432234", "dd5338", "ffcd88", "ffad6e", "442435"], None),
        (2, true) => (["2a1722", "14090f", "dd5338", "ffcd88", "ffad6e", "fff0de"], Some("8fc0f5")),
        (3, _) => (["17102f", "180c35", "7040af", "cea8ff", "ffda96", "f8edff"], None),
        (4, _) => (["06282b", "03232e", "098876", "7ff3c0", "ffdb84", "e8fff0"], None),
        (_, false) => (["efefed", "101115", "585a61", "e7e8ec", "ffffff", "14151a"], None),
        (_, true) => (["141519", "08090c", "60636a", "e0e2e7", "ffffff", "f5f5f5"], Some("e0e2e7")),
    };
    Palette { colors, lift }
}

/// Colour of the text on the paper.
pub fn ink(id: &str, dark: bool) -> Option<Color> {
    Some(color(palette(index(id)?, dark).colors[5]))
}

/// Everything that is drawn: an eye with its colours.
struct Art {
    eye: Eye,
    deep: Color,
    pigment: Color,
    light: Color,
    accent: Color,
    bg: Color,
}

impl Art {
    fn new(id: &str, dark: bool) -> Option<&'static Self> {
        static CACHE: [OnceLock<Art>; 12] = [const { OnceLock::new() }; 12];
        let i = index(id)?;
        Some(CACHE[i * 2 + usize::from(dark)].get_or_init(|| {
            let p = palette(i, dark);
            let [bg, deep, pigment, light, accent, _] = p.colors.map(color);
            Self { eye: Eye::parse(i, dark, p.lift.map(color)), deep, pigment, light, accent, bg }
        }))
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoother(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * t * (t * (t * 6. - 15.) + 10.)
}

/// Slow drift. The periods have no common multiple, so the picture never repeats.
fn sway(ms: f32, seed: f32) -> f32 {
    0.5 * (ms * 0.00071 + seed).sin()
        + 0.32 * (ms * 0.00113 + seed * 2.7).sin()
        + 0.18 * (ms * 0.00197 + seed * 4.1).sin()
}

fn noise(n: f32) -> f32 {
    ((n * 12.9898 + 4.1).sin() * 43758.547).fract().abs()
}

fn faded(mut c: Color, alpha: f32) -> Color {
    c.set_alpha((c.alpha() * alpha).clamp(0., 1.));
    c
}

fn solid(c: Color) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(c), ..Paint::default() }
}

/// Evenly spaced colours along a line.
fn linear(from: (f32, f32), to: (f32, f32), colors: &[Color]) -> Paint<'static> {
    let last = (colors.len() - 1) as f32;
    let stops = colors.iter().enumerate().map(|(i, &c)| GradientStop::new(i as f32 / last, c)).collect();
    let shader = LinearGradient::new(from.into(), to.into(), stops, SpreadMode::Pad, Transform::identity());
    Paint { shader: shader.expect("ribbon gradient"), ..Paint::default() }
}

fn diamond(x: f32, y: f32, r: f32) -> Path {
    let mut b = PathBuilder::new();
    b.move_to(x, y - r * 1.6);
    b.line_to(x + r, y);
    b.line_to(x, y + r * 1.6);
    b.line_to(x - r, y);
    b.close();
    b.finish().expect("spark")
}

/// The moving parts of the screen at one moment.
#[derive(Clone, Copy)]
struct Moment {
    ms: f32,
    /// How far the idle drift has set in, how close the camera is, sideways shift of the paper.
    idle: f32,
    near: f32,
    pan: f32,
}

impl Moment {
    fn new(ms: f32) -> Self {
        let idle = ease((ms - 900.) / 1600.);
        let pan = 1. - ease(ms / 1500.) + 0.5 * idle * sway(ms, 1.);
        Self { ms, idle, near: ease(ms / 1420.), pan }
    }

    fn eye_size(&self) -> f32 {
        0.68 + 0.23 * self.near + 0.02 * (self.ms * 0.0017).sin()
    }

    fn state(&self, open: f32) -> State {
        State { open, time: self.ms / 1000., gaze: (0., 0.) }
    }
}

impl Art {
    /// Ribbons behind the eye.
    fn far(&self, pm: &mut Pixmap, base: Transform, m: Moment) {
        let Moment { ms, idle, near, pan } = m;
        let ts = base
            .pre_translate(-pan * 48., -9. * pan + 9. * idle * sway(ms, 5.))
            .pre_scale(2.2 - 0.06 * near, 1.17 + 0.11 * near + 0.05 * idle * sway(ms, 2.))
            .pre_concat(Transform::from_row(1., 0.045 * pan, 0., 1., 0., 0.));
        // The cut edge of the paper, tinted from below.
        if let Some(sheet) = self.eye.ribbons.iter().find(|s| s.width == 0.) {
            let under = ts.pre_translate(-pan * 6., 7.);
            draw_path(pm, &sheet.path, &solid(faded(self.pigment, 0.62)), 0., under);
        }
        for s in &self.eye.ribbons {
            s.draw(pm, ts);
        }
    }

    /// The ribbon in front of the eye: left or right. The wave runs from the window edge to the eye.
    fn ribbon(&self, pm: &mut Pixmap, base: Transform, m: Moment, right: bool) {
        let Moment { ms, idle, near, pan } = m;
        let side = f32::from(u8::from(right));
        let wave = |k: f32, height: f32| idle * height * (ms * 0.00105 - k * 1.15 + side * 2.4).sin();
        let [a, b, c] = [wave(0., 34.), wave(1., 30.), wave(2., 9.)];
        let line = |y: f32| {
            let mut path = PathBuilder::new();
            path.move_to(-698., y);
            path.cubic_to(-458., -232. + a, -367., 105. + b, -155., 28. + c);
            path
        };
        let mut sheet = line(122.);
        sheet.cubic_to(-354., 159. + b, -470., -138. + a, -698., 218.);
        sheet.close();
        let sheet = sheet.finish().expect("ribbon");
        let mut ts = base.pre_translate(70. * pan, 12. * pan).pre_scale(1. + 0.07 * near, 1. + 0.1 * near);
        if right {
            ts = ts.pre_scale(-1., -1.);
        }
        let ts = ts.pre_translate(0., 27. * (1. - near));
        let under = ts.pre_translate(pan * 20., 18.);
        draw_path(pm, &sheet, &solid(faded(self.deep, 0.19)), 0., under);
        draw_path(pm, &sheet, &solid(self.deep), 0., under.pre_translate(-pan * 13., -10.));
        let shine = 95. * idle * sway(ms, 3. + side);
        let white = Color::WHITE;
        let silk = [self.pigment, self.light, white, self.light, self.pigment];
        draw_path(pm, &sheet, &linear((-570. + shine, 0.), (-165. + shine, 0.), &silk), 0., ts);
        draw_path(pm, &line(117.).finish().expect("edge"), &solid(self.accent), 2.4, ts);
    }

    /// Lids of the eye, `amount` open, around the see-through opening.
    fn lids(&self, pm: &mut Pixmap, ts: Transform, amount: f32) {
        let eye = &self.eye;
        let [top, bottom] = eye.edges(amount);
        // The lower edge of the cut shows even when the lids are shut.
        draw_path(pm, &bottom, &solid(faded(self.deep, 0.88)), 10., ts.pre_translate(0., 5.));
        eye.draw_lids(pm, ts, amount, &top, &bottom);
        let bevel = [self.pigment, self.light, Color::WHITE, self.light, self.pigment];
        draw_path(pm, &top, &linear((-185., 0.), (178., 36.), &bevel), 2.3, ts);
        draw_path(pm, &bottom, &eye.ink, 3., ts);
        for s in &eye.front {
            s.draw(pm, ts);
        }
    }

    /// White of the eye, inside `hole`.
    fn white(&self, pm: &mut Pixmap, ts: Transform, hole: &Mask) {
        let rect = Rect::from_xywh(-230., -130., 460., 260.).expect("white");
        pm.fill_rect(rect, &self.eye.white, ts, Some(hole));
    }

    fn shadow(&self, pm: &mut Pixmap, ts: Transform, amount: f32, hole: &Mask) {
        let shadow = &self.eye.shadow;
        let mut paint = shadow.paint.clone();
        paint.shader.apply_opacity(0.21 * amount.min(1.));
        let path = contour(&shadow.path, &shadow.closed, amount);
        pm.fill_path(&path, &paint, FillRule::Winding, ts, Some(hole));
    }

    fn hole(&self, w: u32, h: u32, ts: Transform, amount: f32) -> Mask {
        let mut mask = Mask::new(w, h).expect("not empty");
        let [top, bottom] = self.eye.edges(amount);
        mask.fill_path(&cut(PathBuilder::new(), &top, &bottom), FillRule::EvenOdd, true, ts);
        mask
    }

    fn iris(&self, pm: &mut Pixmap, ts: Transform, m: Moment, amount: f32, part: Part) {
        let state = m.state(amount.min(1.));
        let phase = self.eye.phase(state);
        let breath = 1. + 0.024 * phase.sin();
        self.eye.draw_iris(pm, ts.pre_scale(breath, breath), state, phase, amount, part);
    }

    /// The whole eye, transparent around the lids.
    fn whole_eye(&self, pm: &mut Pixmap, base: Transform, m: Moment, open: f32) {
        let ts = base.pre_scale(m.eye_size(), m.eye_size());
        let amount = opening(self.eye.i, m.state(open));
        if amount > 0. {
            let (w, h) = (pm.width(), pm.height());
            let hole = self.hole(w, h, ts, amount);
            self.white(pm, ts, &hole);
            let mut layer = Pixmap::new(w, h).expect("same size");
            self.iris(&mut layer, ts, m, amount, Part::All);
            let paint = PixmapPaint { opacity: (amount * 10.).min(1.), ..Default::default() };
            pm.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), Some(&hole));
            self.shadow(pm, ts, amount, &hole);
        }
        self.lids(pm, ts, amount);
    }

    fn sparks(&self, pm: &mut Pixmap, base: Transform, m: Moment) {
        for i in 0..9 {
            let n = i as f32;
            let glow = (m.ms * (0.0008 + 0.00013 * n) + n * 2.1).sin().max(0.).powi(6) * m.idle;
            if glow < 0.02 {
                continue;
            }
            let a = n * 2.4 + 0.6;
            let (x, y) = (430. * a.cos() * (0.75 + 0.25 * (n * 5.).sin()), 205. * a.sin());
            let color = if i % 3 == 0 { self.accent } else { self.light };
            draw_path(pm, &diamond(x, y, 9. * glow), &solid(faded(color, glow)), 0., base);
        }
    }

    /// The screen while Opti starts: `open` is the progress of the lids.
    fn wait(&self, view: View, ms: f32, open: f32) -> Pixmap {
        let m = Moment::new(ms);
        strips(view.w, view.h, |pm, top| {
            pm.fill(self.bg);
            let base = Transform::from_translate(0., -top).pre_concat(view.base());
            self.far(pm, base, m);
            self.whole_eye(pm, base, m, open);
            self.ribbon(pm, base, m, false);
            self.ribbon(pm, base, m, true);
            self.sparks(pm, base, m);
        })
    }
}

/// A flying element, drawn once and then only moved. `x0..x1` and `-h..h` is its place in eye units.
struct Element {
    /// The same picture at 1, 1/2, 1/4 … 1/32, so a shrunk element doesn't flicker.
    mips: Vec<Pixmap>,
    /// Rows with paint in each `COLUMN` of the picture, from 0 to 1: the rest is skipped.
    painted: Vec<(f32, f32)>,
    x0: f32,
    x1: f32,
    h: f32,
}

/// Width of the pieces a flowing element bends in, eye units.
const COLUMN: f32 = 4.;

struct Elements {
    far: Element,
    left: Element,
    right: Element,
    white: Element,
    lower: Element,
    upper: Element,
    iris: Element,
    star: Element,
}

fn painted(pm: &Pixmap, columns: usize) -> Vec<(f32, f32)> {
    let mut rows = vec![(1f32, 0f32); columns];
    let h = pm.height() as f32;
    for (y, line) in pm.pixels().chunks_exact(pm.width() as usize).enumerate() {
        for (n, rows) in rows.iter_mut().enumerate() {
            let at = |n: usize| (n * line.len() / columns).min(line.len());
            if line[at(n).saturating_sub(1)..(at(n + 1) + 1).min(line.len())].iter().any(|p| p.alpha() > 0) {
                *rows = (rows.0.min(y as f32 / h), (y + 1) as f32 / h);
            }
        }
    }
    rows
}

fn half(pm: &Pixmap) -> Pixmap {
    let (w, h) = (pm.width().div_ceil(2), pm.height().div_ceil(2));
    let mut out = Pixmap::new(w, h).expect("not empty");
    let (src, line) = (pm.data(), pm.width() as usize * 4);
    for (y, row) in out.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        let a = y * 2 * line;
        let b = if (y as u32 * 2 + 1) < pm.height() { a + line } else { a };
        for (i, v) in row.iter_mut().enumerate() {
            let (x, c) = (i / 4 * 8, i % 4);
            let next = if x + 4 < line { x + 4 } else { x };
            let sum = [a + x, a + next, b + x, b + next].iter().map(|&p| u16::from(src[p + c])).sum::<u16>();
            *v = ((sum + 2) / 4) as u8;
        }
    }
    out
}

impl Art {
    fn elements(&self, k: f32, m: Moment) -> Elements {
        let make = |x0: f32, x1: f32, h: f32, draw: &(dyn Fn(&mut Pixmap, Transform) + Sync)| {
            let (x0, x1, h) = ((x0 * k).floor() / k, (x1 * k).ceil() / k, (h * k).ceil() / k);
            let mut pm = Pixmap::new(((x1 - x0) * k).round() as u32, (h * 2. * k).round() as u32).expect("not empty");
            draw(&mut pm, Transform::from_translate(-x0 * k, h * k).pre_scale(k, k));
            let painted = painted(&pm, ((x1 - x0) / COLUMN).round() as usize);
            let mut mips = vec![pm];
            for _ in 0..5 {
                mips.push(half(mips.last().expect("first")));
            }
            Element { mips, painted, x0, x1, h }
        };
        let size = m.eye_size();
        let lid = |pm: &mut Pixmap, base: Transform, lower: bool| {
            let ts = base.pre_scale(size, size);
            let mut layer = Pixmap::new(pm.width(), pm.height()).expect("same size");
            self.lids(&mut layer, ts, 1.);
            // The corners of the eye part the lids.
            let points = self.eye.top.points();
            let (a, b) = (points[0], points[points.len() - 1]);
            let at = |x: f32| a.y + (x - a.x) * (b.y - a.y) / (b.x - a.x);
            let end = if lower { 400. } else { -400. };
            let mut side = PathBuilder::new();
            side.move_to(-400., at(-400.));
            side.line_to(400., at(400.));
            side.line_to(400., end);
            side.line_to(-400., end);
            side.close();
            let mut mask = Mask::new(pm.width(), pm.height()).expect("same size");
            mask.fill_path(&side.finish().expect("side"), FillRule::Winding, true, ts);
            if !lower {
                let hole = self.hole(pm.width(), pm.height(), ts, 1.);
                self.shadow(pm, ts, 1., &hole);
            }
            pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&mask));
        };
        let (make, lid) = (&make, &lid);
        std::thread::scope(|scope| {
            let far = scope.spawn(|| make(-700., 700., 240., &|pm, ts| self.far(pm, ts, m)));
            let left = scope.spawn(|| make(-790., -120., 270., &|pm, ts| self.ribbon(pm, ts, m, false)));
            let right = scope.spawn(|| make(120., 790., 270., &|pm, ts| self.ribbon(pm, ts, m, true)));
            let lower = scope.spawn(move || make(-320., 320., 190., &|pm, ts| lid(pm, ts, true)));
            let upper = scope.spawn(move || make(-320., 320., 190., &|pm, ts| lid(pm, ts, false)));
            let white = scope.spawn(|| {
                make(-230., 230., 150., &|pm, ts| {
                    let ts = ts.pre_scale(size, size);
                    let hole = self.hole(pm.width(), pm.height(), ts, 1.);
                    self.white(pm, ts, &hole);
                })
            });
            let disc =
                |r: f32, part: Part| make(-r, r, r, &|pm, ts| self.iris(pm, ts.pre_scale(size, size), m, 1., part));
            let (iris, star) = (disc(115., Part::Iris), disc(90., Part::Star));
            let done = |t: std::thread::ScopedJoinHandle<Element>| t.join().expect("element");
            Elements {
                far: done(far),
                left: done(left),
                right: done(right),
                white: done(white),
                lower: done(lower),
                upper: done(upper),
                iris,
                star,
            }
        })
    }
}

/// A piece of an element on its way: which part of the picture goes where.
struct Quad<'a> {
    picture: &'a Pixmap,
    /// From the screen to the picture.
    back: Transform,
    /// Columns and rows of the picture that this piece shows.
    x: (f32, f32),
    y: (f32, f32),
    alpha: f32,
    /// Pieces of one flight overlap without adding up.
    flight: u8,
    rows: (f32, f32),
    masked: bool,
}

#[derive(Default)]
struct Scene<'a> {
    quads: Vec<Quad<'a>>,
    flights: u8,
}

/// Where a flying element is and how it is turned, by its progress.
struct Track {
    at: Box<dyn Fn(f32) -> Point>,
    /// Counted from the start, so a full turn doesn't jump.
    lean: Vec<f32>,
}

impl Track {
    fn new(at: impl Fn(f32) -> Point + 'static) -> Self {
        const N: usize = 160;
        let mut lean = Vec::<f32>::with_capacity(N + 1);
        for i in 0..=N {
            let step = |i: usize| at(i as f32 / N as f32);
            let d = step(i.saturating_sub(1)) - step((i + 1).min(N));
            let mut a = d.y.atan2(d.x);
            if let Some(last) = lean.last() {
                a += TAU * ((last - a) / TAU).round();
            }
            lean.push(a);
        }
        Self { at: Box::new(at), lean }
    }

    fn lean(&self, u: f32) -> f32 {
        let v = u * (self.lean.len() - 1) as f32;
        let i = (v as usize).min(self.lean.len() - 2);
        mix(self.lean[i], self.lean[i + 1], v - i as f32)
    }
}

/// How an element flows: the end nearer to the sign leaves first and pulls the rest.
struct Stream<'a> {
    start: f32,
    stretch: f32,
    dur: f32,
    track: &'a Track,
    neck: f32,
    fade: fn(f32) -> f32,
}

/// A cut across a flowing element: its middle, the direction and size of one unit across it.
#[derive(Clone, Copy)]
struct Edge {
    at: Point,
    normal: Point,
    u: f32,
}

/// How the iris and the star fly whole, with ghosts behind.
struct Flight<'a> {
    start: f32,
    dur: f32,
    track: &'a Track,
    roll: f32,
    ghosts: u8,
    grow: f32,
}

/// Size of the elements at the start and at the sign, in pixels per eye unit.
struct Shrink {
    k: f32,
    tiny: f32,
}

impl Shrink {
    /// Pixels in one eye unit after the share `u` of the way.
    fn size(&self, u: f32) -> f32 {
        mix(self.k, self.tiny, ease(u))
    }
}

fn picture(e: &Element, size: f32, k: f32) -> (&Pixmap, f32) {
    let level = ((k / size.max(1e-3)).log2().round().max(0.) as usize).min(e.mips.len() - 1);
    (&e.mips[level], k / (1 << level) as f32)
}

impl<'a> Scene<'a> {
    fn stream(&mut self, e: &'a Element, t: f32, way: &Shrink, s: Stream) {
        self.flights += 1;
        let count = e.painted.len() as f32;
        let w = (e.x1 - e.x0) / count;
        let edge = |i: f32| {
            let u = smoother((t - s.start - s.stretch * i / count) / s.dur);
            let (x, size, p) = (e.x0 + i * w, way.size(u), (s.track.at)(u));
            let lean = (PI * u).sin().max(0.).powf(0.6);
            let (sin, cos) = (s.track.lean(u) * lean).sin_cos();
            // The ends grow thin on the move, as a drop does.
            let taper = ease(i.min(count - i) / count / 0.4);
            let tall = size * (1. - s.neck * lean) * mix(1., taper, (lean * 1.3).min(1.));
            let at = Point::from_xy(p.x + x * size * cos, p.y + x * size * sin);
            Edge { at, normal: Point::from_xy(-sin * tall, cos * tall), u }
        };
        let mut last = edge(0.);
        for i in 0..e.painted.len() {
            let next = edge(i as f32 + 1.);
            let tail = &e.painted[i..(i + 12).min(e.painted.len())];
            let shown = tail.iter().fold((1f32, 0f32), |a, b| (a.0.min(b.0), a.1.max(b.1)));
            if shown.0 >= shown.1 {
                last = next;
                continue;
            }
            let gap = next.at - last.at;
            // A stretched or quickly turning piece is bent finely, or its edges turn into steps.
            let turn = next.normal - last.normal;
            let swing = turn.x.hypot(turn.y) * e.h * (1. - 2. * shown.0).abs().max((2. * shown.1 - 1.).abs());
            let parts = (gap.x.hypot(gap.y) / 2.5).max(swing).ceil().clamp(1., 24.);
            for n in 0..parts as usize {
                let from = i as f32 + n as f32 / parts;
                let end = if n + 1 == parts as usize { next } else { edge(i as f32 + (n + 1) as f32 / parts) };
                let start = std::mem::replace(&mut last, end);
                let wide = w / parts;
                let d = Point::from_xy((end.at.x - start.at.x) / wide, (end.at.y - start.at.y) / wide);
                let normal = Point::from_xy((start.normal.x + end.normal.x) / 2., (start.normal.y + end.normal.y) / 2.);
                // Where the ribbon runs along its own cut, it is thinner than the cut.
                let tall = (d.x * normal.y - d.y * normal.x).abs() / d.x.hypot(d.y).max(1e-3);
                // A tail thinner than a pixel fades instead of breaking into dots.
                let thin = (tall / way.k * (1 << (e.mips.len() - 1)) as f32).min(1.);
                let alpha = (1. - ease((start.u - 0.88) / 0.12)) * (s.fade)(start.u) * thin;
                if start.u >= 1. || alpha <= 0.004 {
                    continue;
                }
                // A piece goes under the next one, so no gap opens between them on a bend.
                let over = (1. + 1.2 / (d.x.hypot(d.y) * wide).max(0.1)).min(12.).min((count - from) * parts);
                let (picture, k) = picture(e, tall, way.k);
                let column = from * w * k;
                // Picture pixels to eye units along the piece, then to the screen.
                let ts = Transform::from_row(d.x, d.y, normal.x, normal.y, start.at.x, start.at.y)
                    .pre_scale(1. / k, 1. / k)
                    .pre_translate(-column, -e.h * k);
                self.push(picture, ts, (column, column + over * wide * k), shown, alpha, false);
            }
        }
    }

    fn fly(&mut self, e: &'a Element, t: f32, way: &Shrink, f: &Flight, masked: bool) {
        for g in (0..=f.ghosts).rev() {
            let u = smoother((t - f.start - f32::from(g) * 0.022) / f.dur);
            if u >= 1. || g > 0 && u <= 0. {
                continue;
            }
            self.flights += 1;
            let ghost = if g > 0 { 0.2 * (1. - f32::from(g) / f32::from(f.ghosts + 1)) } else { 1. };
            let alpha = ghost * (1. - ease((u - 0.9) / 0.1));
            let (p, size) = ((f.track.at)(u), way.size(u) * (1. + f.grow * (PI * u).sin()));
            let (picture, k) = picture(e, size, way.k);
            let ts = Transform::from_translate(p.x, p.y)
                .pre_concat(Transform::from_rotate((f.roll * u).to_degrees()))
                .pre_scale(size / k, size / k)
                .pre_translate(e.x0 * k, -e.h * k);
            self.push(picture, ts, (0., picture.width() as f32), (0., 1.), alpha, masked);
        }
    }

    /// `x` is the shown part of the picture in its pixels, `y` — in shares of its height.
    fn push(&mut self, picture: &'a Pixmap, ts: Transform, x: (f32, f32), y: (f32, f32), alpha: f32, masked: bool) {
        let Some(back) = ts.invert() else { return };
        let h = picture.height() as f32;
        let y = ((y.0 * h - 1.).max(0.), (y.1 * h + 1.).min(h));
        let mut corners = [(x.0, y.0), (x.1, y.0), (x.0, y.1), (x.1, y.1)].map(Point::from);
        ts.map_points(&mut corners);
        let rows = corners.iter().fold((f32::MAX, f32::MIN), |r, p| (r.0.min(p.y), r.1.max(p.y)));
        self.quads.push(Quad { picture, back, x, y, alpha, flight: self.flights, rows, masked });
    }

    /// Paints the rows of a picture `w` wide that start at `top`; `mask` covers the same rows.
    fn paint(&self, out: &mut [u8], w: usize, top: usize, mask: Option<&Mask>) {
        // The last flight that painted a pixel, and how much of the pixel it covered.
        let mut taken = vec![(0u8, 0u8); out.len() / 4];
        let height = taken.len() / w;
        for q in &self.quads {
            let first = (q.rows.0 - top as f32).floor().clamp(0., height as f32) as usize;
            let last = (q.rows.1 - top as f32).ceil().clamp(0., height as f32) as usize;
            let (pw, ph) = (q.picture.width() as i32, q.picture.height() as i32);
            let src = q.picture.pixels();
            let alpha = (q.alpha * 256.) as u32;
            for y in first..last {
                let line = (top + y) as f32 + 0.5;
                // Along the row the place in the picture is u0 + x * sx, v0 + x * ky.
                let (u0, v0) = (q.back.kx * line + q.back.tx, q.back.sy * line + q.back.ty);
                let (mut a, mut b) = (0f32, w as f32);
                for (at, step, (lo, hi)) in [(u0, q.back.sx, q.x), (v0, q.back.ky, q.y)] {
                    if step.abs() < 1e-6 {
                        if at < lo || at >= hi {
                            b = -1.;
                        }
                        continue;
                    }
                    let (p, r) = ((lo - at) / step, (hi - at) / step);
                    a = a.max(p.min(r));
                    b = b.min(p.max(r));
                }
                if b <= a {
                    continue;
                }
                let (x0, x1) = ((a - 0.5).ceil().max(0.) as usize, ((b - 0.5).ceil().max(0.) as usize).min(w));
                for x in x0..x1 {
                    let i = y * w + x;
                    let covered = if taken[i].0 == q.flight { u32::from(taken[i].1) } else { 0 };
                    if covered == 255 {
                        continue;
                    }
                    let mut alpha = alpha;
                    if let Some(mask) = mask.filter(|_| q.masked) {
                        alpha = alpha * u32::from(mask.data()[i]) / 255;
                    }
                    let px = x as f32 + 0.5;
                    let (u, v) = (u0 + px * q.back.sx - 0.5, v0 + px * q.back.ky - 0.5);
                    let (iu, iv) = (u.floor(), v.floor());
                    let (fu, fv) = (((u - iu) * 256.) as u32, ((v - iv) * 256.) as u32);
                    let (iu, iv) = (iu as i32, iv as i32);
                    let texel = |x: i32, y: i32| src[(y.clamp(0, ph - 1) * pw + x.clamp(0, pw - 1)) as usize];
                    let [a, b, c, d] = [texel(iu, iv), texel(iu + 1, iv), texel(iu, iv + 1), texel(iu + 1, iv + 1)];
                    if (a.alpha() | b.alpha() | c.alpha() | d.alpha()) == 0 || alpha == 0 {
                        continue;
                    }
                    let blend = |a: u8, b: u8, c: u8, d: u8| {
                        let top = u32::from(a) * (256 - fu) + u32::from(b) * fu;
                        let low = u32::from(c) * (256 - fu) + u32::from(d) * fu;
                        (((top * (256 - fv) + low * fv) >> 16) * alpha) >> 8
                    };
                    let sa = blend(a.alpha(), b.alpha(), c.alpha(), d.alpha());
                    if sa <= covered {
                        continue;
                    }
                    taken[i] = (q.flight, sa as u8);
                    let add = [
                        blend(a.red(), b.red(), c.red(), d.red()),
                        blend(a.green(), b.green(), c.green(), d.green()),
                        blend(a.blue(), b.blue(), c.blue(), d.blue()),
                        sa,
                    ];
                    // Where pieces of a flight overlap, the pixel gets the larger cover, not the sum.
                    let rest = (sa - covered) * 255 / (255 - covered);
                    let (add, sa) = (add.map(|v| v * rest / sa), rest);
                    for (old, add) in out[i * 4..i * 4 + 4].iter_mut().zip(add) {
                        *old = (add + (u32::from(*old) * (255 - sa) + 127) / 255).min(255) as u8;
                    }
                }
            }
        }
    }
}

/// Elements of the flight that goes on, with what they were drawn for.
type Packed = Option<(View, usize, bool, u32, Arc<Elements>)>;
static PACKED: Mutex<Packed> = Mutex::new(None);

/// Frees the pictures once the launch screen is over.
pub fn forget() {
    *PACKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The launch screen `ms` after its start; `open` is the progress of the lids. `leave` counts from
/// the moment the eye leaves for the sign, `None` while Opti starts. Premultiplied RGBA.
pub fn frame(id: &str, dark: bool, view: View, ms: f32, open: f32, leave: Option<f32>) -> Option<Pixmap> {
    let art = Art::new(id, dark)?;
    let Some(leave) = leave else {
        return Some(art.wait(view, ms, open));
    };
    // The flight starts from the picture that was on screen last.
    let from = (ms - leave).max(0.);
    let key = (view, art.eye.i, dark, from as u32);
    let mut packed = PACKED.lock().unwrap_or_else(|e| e.into_inner());
    let parts = match packed.as_ref().filter(|p| (p.0, p.1, p.2, p.3) == key) {
        Some(p) => p.4.clone(),
        None => {
            let parts = Arc::new(art.elements(view.scale(), Moment::new(from)));
            *packed = Some((key.0, key.1, key.2, key.3, parts.clone()));
            parts
        }
    };
    drop(packed);
    Some(art.leave(view, &parts, Moment::new(from), leave))
}

impl Art {
    fn leave(&self, view: View, parts: &Elements, m: Moment, leave: f32) -> Pixmap {
        let t = leave / FLOW;
        let (eye, k) = (view.eye(), view.scale());
        let (sx, sy, size) = view.sign;
        let way = Shrink { k, tiny: size / 560. };
        // Down and to the left, then up to the sign.
        let river = move |u: f32| {
            let v = 1. - u;
            let at = |a: f32, b: f32, c: f32, d: f32| {
                v * v * v * a + 3. * v * v * u * b + 3. * v * u * u * c + u * u * u * d
            };
            Point::from_xy(at(eye.x, eye.x - 210. * k, sx + 148. * k, sx), at(eye.y, eye.y + 192. * k, sy - 2. * k, sy))
        };
        let orbit = |radius: f32, from: f32, turns: f32| {
            Track::new(move |u| {
                let (p, a) = (river(u), from + TAU * turns * u);
                let d = radius * k * (PI * u).sin().powi(2) * (1. - 0.35 * u);
                Point::from_xy(p.x + d * a.cos(), p.y + d * 0.75 * a.sin())
            })
        };
        let straight = Track::new(river);
        let ways = [
            orbit(170., 0., 1.),
            orbit(120., 1.6, -1.25),
            orbit(210., 0., 1.1),
            orbit(120., 4.7, -1.25),
            orbit(200., PI, 1.1),
        ];
        let stream = |start, stretch, dur, track, neck, fade| Stream { start, stretch, dur, track, neck, fade };
        let core = |roll, ghosts, grow| Flight { start: 0.1, dur: 0.72, track: &straight, roll, ghosts, grow };
        let stay: fn(f32) -> f32 = |_| 1.;
        let mut scene = Scene::default();
        scene.stream(&parts.far, t, &way, stream(0., 0.3, 0.55, &ways[0], 0.6, |u| 1. - 0.4 * u));
        scene.stream(&parts.white, t, &way, stream(0.08, 0.1, 0.5, &straight, 0.4, |u| 1. - ease(u / 0.45)));
        scene.fly(&parts.iris, t, &way, &core(-11., 5, 0.), true);
        scene.fly(&parts.star, t, &way, &core(5., 0, 0.25), true);
        scene.stream(&parts.lower, t, &way, stream(0.04, 0.26, 0.6, &ways[1], 0.35, stay));
        scene.stream(&parts.upper, t, &way, stream(0.04, 0.26, 0.6, &ways[3], 0.35, stay));
        scene.stream(&parts.right, t, &way, stream(0.06, 0.26, 0.56, &ways[2], 0.4, stay));
        scene.stream(&parts.left, t, &way, stream(0., 0.22, 0.5, &ways[4], 0.4, stay));
        // The lids cover the iris until they are out of its way: the opening grows.
        let hole = (t < 0.24).then(|| m.eye_size() * (1. + 3. * ease(t / 0.24)));

        let mut pm = Pixmap::new(view.w, view.h).expect("not empty");
        // The window shows from under the paper early on: it is ready to use.
        let shade = 1. - ease((ease(leave / 500.) - 0.25) / 0.56);
        let w = view.w as usize;
        // Most of the paint is in the middle of the window, so each thread takes thin bands all over it.
        const ROWS: usize = 24;
        let threads = view.h.div_ceil(band(view.w, view.h)) as usize;
        let mut work = Vec::new();
        work.resize_with(threads, Vec::new);
        for (n, out) in pm.data_mut().chunks_mut(w * ROWS * 4).enumerate() {
            work[n % threads].push((n * ROWS, out));
        }
        let paint = |bands: Vec<(usize, &mut [u8])>| {
            for (top, out) in bands {
                let mask = hole.map(|size| {
                    let base = Transform::from_translate(0., -(top as f32)).pre_concat(view.base());
                    self.hole(view.w, (out.len() / 4 / w) as u32, base.pre_scale(size, size), 1.)
                });
                let c = faded(self.bg, shade).premultiply().to_color_u8();
                for p in out.chunks_exact_mut(4) {
                    p.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
                }
                scene.paint(out, w, top, mask.as_ref());
            }
        };
        std::thread::scope(|scope| {
            for bands in work {
                scope.spawn(|| paint(bands));
            }
        });
        for i in 1..=14 {
            let n = i as f32;
            let u = smoother((t - 0.1 - n * 0.018) / 0.72);
            if !(0.01..0.99).contains(&u) {
                continue;
            }
            let (p, a, off) = (river(u), n * 2.4, 16. * noise(n + 9.) * (1. - u) * k);
            let spark = diamond(p.x + off * a.cos(), p.y + off * a.sin(), (3. + 5. * noise(n)) * (1. - n / 18.) * k);
            let color = if i % 3 == 0 { self.accent } else { self.light };
            draw_path(&mut pm, &spark, &solid(faded(color, 0.9 * (1. - n / 15.))), 0., Transform::identity());
        }
        self.arrive(&mut pm, view, t);
        pm
    }

    /// The sign takes shape in the same order: lids, iris, star. The star lights it up.
    fn arrive(&self, pm: &mut Pixmap, view: View, t: f32) {
        let (x, y, size) = view.sign;
        let at = Transform::from_translate(x, y);
        let k = size / 42.;
        let flash = ((t - LAND[2]) * FLOW / 420.).clamp(0., 1.);
        if flash > 0. && flash < 1. {
            let gone = 1. - flash;
            let ring = PathBuilder::from_circle(0., 0., (14. + 62. * smoother(flash)) * k).expect("ring");
            draw_path(pm, &ring, &solid(faded(self.accent, 0.8 * gone)), 3. * k * gone, at);
            let glow = [faded(Color::WHITE, gone), faded(self.light, 0.)];
            let stops = glow.iter().enumerate().map(|(i, &c)| GradientStop::new(i as f32, c)).collect();
            let zero = Point::zero();
            let shader = RadialGradient::new(zero, 0., zero, 30. * k, stops, SpreadMode::Pad, Transform::identity());
            let disc = PathBuilder::from_circle(0., 0., 30. * k).expect("glow");
            if let Some(shader) = shader {
                draw_path(pm, &disc, &Paint { shader, ..Paint::default() }, 0., at);
            }
            for i in 0..8 {
                let (sin, cos) = (TAU * i as f32 / 8. + 0.3).sin_cos();
                let d = (20. + 46. * ease(flash)) * k;
                let color = if i % 2 == 0 { self.accent } else { self.light };
                draw_path(pm, &diamond(d * cos, d * sin, 4.5 * gone * k), &solid(color), 0., at);
            }
        }
        let grow = 1. + 0.22 * (PI * flash).sin() * (1. - flash);
        let side = size.round().max(1.) as u32;
        let ts = at.pre_scale(grow, grow).pre_translate(-(side as f32) / 2., -(side as f32) / 2.);
        for (stage, land) in LAND.into_iter().enumerate() {
            let opacity = ease((t - land + 0.06) / 0.08);
            if opacity > 0. {
                let picture = sign::stage(self.eye.i, side, view.dark_tile, stage);
                let quality = if flash > 0. && flash < 1. { FilterQuality::Bilinear } else { FilterQuality::Nearest };
                pm.draw_pixmap(
                    0,
                    0,
                    picture.as_ref(),
                    &PixmapPaint { opacity, quality, ..Default::default() },
                    ts,
                    None,
                );
            }
        }
    }
}
