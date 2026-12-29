//! The launch screen: the eye wakes up on the pump's screen, then the camera draws back to the whole PC.
//! With the live Home open it stops exactly on Home's own model, which goes on from there.
//!
//! Two pictures are enough: a close-up rendered once (`docs/design/ui-variants/3d/near.py`) and the model
//! itself in a larger size, alive. Each frame is one of them, or both, seen from the camera's place.

use super::colors::saved;
use super::layers::{iso, unwebp, K};
use super::page::{self, Reused};
use super::rig::{fit, layer_names, place, Fit, Rig};
use super::screen::{self, CORNERS};
use super::view::{cross, View};
use super::{dye, sample, Device, Load};
use crate::backdrop;
use crate::ui;
use opti_core::pclook::PcLook;
use slint::Image;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// The close-up: the scene point in its middle and its width, scene units.
const NEAR_AT: [f32; 3] = [7.625, 5.5, 2.7];
const NEAR_WIDTH: f32 = 13.0;
/// The camera starts with this much of the scene across the window.
const START_WIDTH: f32 = 5.4;
/// The window this start is made for is so much wider than high.
const SHAPE: f32 = 1.49;
/// With so much of the scene across the window the close-up begins to give way to the model, and in so much
/// more of it the model is all there is.
const FADE_FROM: f32 = 9.5;
const FADE_OVER: f32 = 3.0;
/// The eye is not drawn larger than this, pixels per scene unit: it would cost more than it shows.
const EYE_UNIT: f32 = 260.0;
/// The eye of the model opens 0.9 s after its birth (`screen::eye`), this one sooner.
const EYE_AHEAD: f32 = 0.75;
/// The model takes its next step after so long, seconds.
const STEP: f32 = 1.0 / 70.0;
/// The backdrop behind the close-up is so much smaller than the window: nothing in it is sharp there.
const COARSE: i32 = 4;
/// Home not heard of by then is not waited for, seconds: the camera draws back to a usual PC.
const PATIENCE: f32 = 3.0;

/// The close-up in one of its sizes, its colours multiplied by alpha.
struct Level {
    size: [usize; 2],
    /// Pixels per scene unit.
    unit: f32,
    px: Vec<[u8; 4]>,
}

impl Level {
    fn half(&self) -> Level {
        let ([w, h], line) = (self.size.map(|v| v / 2), self.size[0]);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let (top, low) = (&self.px[y * 2 * line..], &self.px[(y * 2 + 1) * line..]);
            px.extend((0..w).map(|x| {
                let four = [top[x * 2], top[x * 2 + 1], low[x * 2], low[x * 2 + 1]];
                [0, 1, 2, 3].map(|c| ((four.iter().map(|p| u16::from(p[c])).sum::<u16>() + 2) / 4) as u8)
            }));
        }
        Level { size: [w, h], unit: self.unit / 2.0, px }
    }
}

/// A picture of the eye.
struct Eye {
    size: [usize; 2],
    px: Vec<[u8; 3]>,
}

impl Eye {
    fn new(id: &str, time: f32, unit: f32) -> Eye {
        let pm = screen::eye(id, time + EYE_AHEAD, unit);
        let px = pm.data().chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
        Eye { size: [pm.width(), pm.height()].map(|v| v as usize), px }
    }
}

/// The PC the camera draws back to, as the window will show it.
pub struct Model {
    pub devices: Vec<Device>,
    pub loads: Vec<Load>,
    pub score: Option<(u32, usize)>,
    pub look: PcLook,
    pub fit: Fit,
    /// The device whose part is raised.
    pub chosen: Option<usize>,
}

/// The model in a picture `grown` times larger than the window.
struct Far {
    rig: Rig,
    px: Vec<[u8; 3]>,
    /// A copy of the picture to show while the next one is drawn.
    out: Vec<[u8; 3]>,
    size: [i32; 2],
    grown: f32,
    /// The time of its last step.
    at: Option<f32>,
}

/// What the model is made for.
#[derive(Clone, Copy, PartialEq)]
struct Goal {
    window: [i32; 2],
    /// It is Home's own model.
    home: bool,
}

#[derive(Default)]
struct Show {
    nearing: Option<JoinHandle<Vec<Level>>>,
    near: Vec<Level>,
    goal: Option<Goal>,
    going: Option<JoinHandle<Far>>,
    far: Option<Far>,
    /// The model while its next step is drawn, and the last picture of it with its size and `grown`.
    stepping: Option<JoinHandle<Far>>,
    seen: Option<(Vec<[u8; 3]>, [i32; 2], f32)>,
    /// Where the camera stops, and the backdrop of the window for what the close-up leaves open.
    end: Option<Camera>,
    sky: (Vec<[u8; 3]>, [i32; 2]),
    looking: Option<JoinHandle<Eye>>,
    eye: Option<Eye>,
    ready: Option<u32>,
    /// Home's model has gone on from this one.
    handed: bool,
    px: Vec<[u8; 3]>,
    shown: [Reused; 2],
}

thread_local! {
    static SHOW: RefCell<Option<Show>> = const { RefCell::new(None) };
}

/// Begins a launch screen: its close-up is unpacked while the window is being made.
pub fn begin() {
    let look = saved().0;
    let nearing = std::thread::Builder::new().name("opti-near".into()).spawn(move || near(&look)).ok();
    SHOW.set(Some(Show { nearing, ..Show::default() }));
}

/// The launch screen is over: its pictures are dropped.
pub fn end() {
    SHOW.set(None);
}

/// Nobody sees Home yet.
pub fn covers() -> bool {
    SHOW.with_borrow(|s| s.as_ref().is_some_and(|s| !s.handed))
}

/// When the PC to draw back to was there (and Home's own model, if the camera stops on it); `now` is the
/// time since the start, ms.
pub fn ready_at(now: u32) -> Option<u32> {
    let home = page::with(|p| p.rig.is_some());
    SHOW.with_borrow_mut(|s| {
        let s = s.as_mut()?;
        if s.ready.is_none() && (s.far.is_some() || s.stepping.is_some()) && s.goal.is_some_and(|g| home || !g.home) {
            s.ready = Some(now);
        }
        s.ready
    })
}

/// Home's model goes on from where this one is, once.
pub fn hand_over() {
    let first = SHOW.with_borrow_mut(|s| s.as_mut().is_some_and(|s| !std::mem::replace(&mut s.handed, true)));
    if first {
        let far = SHOW.with_borrow_mut(|s| {
            let s = s.as_mut().filter(|s| s.goal.is_some_and(|g| g.home))?;
            s.stepped(true);
            s.far.take()
        });
        page::arrive(far.as_ref().map(|f| &f.rig));
        // It is still seen while Home shows through.
        SHOW.with_borrow_mut(|s| s.as_mut().zip(far).map(|(s, far)| s.far = Some(far)));
    }
}

/// The close-up in sizes, each half of the one before. It lies in the file in strips: threads unpack them
/// together, and the first frame need not wait. Each strip has the maps of its colours.
fn near(look: &PcLook) -> Vec<Level> {
    let (sizes, mut rest) = include_bytes!("../../assets/pc/near.bin").split_at(64);
    let mut next = |n: &[u8]| {
        let (file, after) = rest.split_at(u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize);
        rest = after;
        file
    };
    let strips = sizes.chunks_exact(8).map(|n| [next(&n[..4]), next(&n[4..])]);
    let unpack = |[strip, maps]: [&[u8]; 2]| {
        let (w, h, mut raw) = unwebp(strip)?;
        if !look.is_default() {
            let maps: Vec<u8> = unwebp(maps)?.2.chunks_exact(4).map(|p| p[0]).collect();
            dye::close_up(&mut raw, w, &maps, look);
        }
        let px = raw.chunks_exact(4).map(|p| {
            let by = |v: u8| ((u16::from(v) * u16::from(p[3]) + 127) / 255) as u8;
            [by(p[0]), by(p[1]), by(p[2]), p[3]]
        });
        let whole = Level { size: [w, h], unit: w as f32 / NEAR_WIDTH, px: px.collect() };
        let half = whole.half();
        let quarter = half.half();
        Some([whole, half, quarter])
    };
    let parts: Vec<_> = std::thread::scope(|scope| {
        let unpack = &unpack;
        let threads: Vec<_> = strips.map(|s| scope.spawn(move || unpack(s))).collect();
        threads.into_iter().filter_map(|t| t.join().ok()?).collect()
    });
    let join = |mut all: Level, next: Level| {
        all.size[1] += next.size[1];
        all.px.extend(next.px);
        all
    };
    let mut levels = parts.into_iter();
    let Some(first) = levels.next() else { return Vec::new() };
    levels.fold(first, |[a, b, c], [d, e, f]| [join(a, d), join(b, e), join(c, f)]).into()
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The sway of a camera held in hand: periods without a common measure, so it never repeats.
fn sway(t: f32, seed: f32) -> f32 {
    0.5 * (t * 0.71 + seed).sin() + 0.32 * (t * 1.13 + seed * 2.7).sin() + 0.18 * (t * 1.97 + seed * 4.1).sin()
}

/// Where the camera is: the scene point in the middle of the window and pixels per scene unit.
#[derive(Clone, Copy, Debug)]
struct Camera {
    at: [f32; 2],
    unit: f32,
}

impl Camera {
    /// The one that sees a picture as it is.
    fn of(fit: &Fit) -> Camera {
        let at = [0, 1].map(|i| (fit.size[i] as f32 / 2.0 - fit.origin()[i] as f32) / fit.unit);
        Camera { at, unit: fit.unit }
    }

    /// `end` — where it stops; `pull` — how far on its way there it is.
    fn new(window: [i32; 2], end: Camera, time: f32, pull: f32) -> Camera {
        let idle = smooth((time - 0.9) / 1.6) * (1.0 - pull);
        let start = start(window) / (1.0 + 0.06 * idle * sway(time, 2.0));
        let unit = start * (end.unit / start).powf(pull);
        // One point of the scene keeps its place on screen while the rest closes in on it.
        let full = start / end.unit - 1.0;
        let pass = if full.abs() < 0.01 { pull } else { (start / unit - 1.0) / full };
        let from = iso(NEAR_AT[0], NEAR_AT[1], NEAR_AT[2]);
        let drift = [0.16 * idle * sway(time, 4.0), 0.1 * idle * sway(time, 7.0)];
        Camera { at: [0, 1].map(|i| from[i] + drift[i] + (end.at[i] - from[i]) * pass), unit }
    }

    /// Where the middle of pixel `n` is, to the right or down (`i`) in the scene.
    fn sees(&self, window: [i32; 2], i: usize, n: i32) -> f32 {
        self.at[i] + (n as f32 + 0.5 - window[i] as f32 / 2.0) / self.unit
    }

    /// Where a point of the scene is in the window.
    fn shows(&self, window: [i32; 2], i: usize, q: f32) -> f32 {
        (q - self.at[i]) * self.unit + window[i] as f32 / 2.0
    }
}

/// Pixels per scene unit at the start: the screen of the pump fills the window, its corners are cut off.
fn start([w, h]: [i32; 2]) -> f32 {
    (w as f32).min(h as f32 * SHAPE) / START_WIDTH
}

/// The model of a usual PC in the middle of the window: any page but the live Home opens after it.
fn usual(window: [i32; 2]) -> Model {
    let devices = sample("my").expect("a known PC").0;
    let mut items = place(&devices, false);
    // Nothing rises here.
    items.iter_mut().for_each(|i| i.up = 0.0);
    let loads = vec![Load { level: 0.15, fan: 0.3, busy: 1.0 }; devices.len()];
    // With some room around it.
    let room = window.map(|v| v * 9 / 10);
    let corner = [0, 1].map(|i| (window[i] - room[i]) / 2);
    let fit = fit(&items, false, room, room, K).in_window(window, corner, false);
    Model { devices, loads, score: Some((100, 0)), look: saved().0, fit, chosen: None }
}

impl Far {
    fn new(m: Model) -> Far {
        // The largest the layers go: they are looked at from nearer than Home does.
        let grown = (K / m.fit.unit).clamp(1.0, 2.0);
        let fit = m.fit.times(grown);
        let size = fit.size;
        let sky = backdrop::picture(size);
        let layers = Arc::new(dye::load(layer_names(&place(&m.devices, false), false), fit.unit, &m.look));
        let mut rig = Rig::new(m.devices, false, fit, layers, sky, None, true);
        rig.set_loads(m.loads);
        rig.set_score(m.score);
        rig.choose(m.chosen);
        Far { rig, px: Vec::new(), out: Vec::new(), size, grown, at: None }
    }

    /// Brings the picture up to `time`.
    fn step(&mut self, time: f32, eye: &str) {
        self.rig.set_eye(eye);
        let Some(at) = self.at else {
            self.rig.settle(time + EYE_AHEAD);
            self.rig.step(0.0);
            self.rig.draw(&mut self.px);
            self.at = Some(time);
            return;
        };
        self.at = Some(time);
        if self.rig.step((time - at).min(0.1)) {
            self.rig.draw(&mut self.px);
            return;
        }
        let line = self.size[0];
        let mut part = Vec::new();
        for &area in self.rig.overlays() {
            let width = area[2] - area[0];
            part.resize((width * (area[3] - area[1])) as usize, [0; 3]);
            self.rig.draw_overlay(area, &mut part);
            for (y, row) in (area[1]..).zip(part.chunks_exact(width as usize)) {
                let from = (y * line + area[0]) as usize;
                self.px[from..from + row.len()].copy_from_slice(row);
            }
        }
    }

    /// Whether it is time for its next step.
    fn due(&self, time: f32) -> bool {
        self.at.is_none_or(|at| time - at >= STEP)
    }
}

/// For each pixel of a line of the window, the pixel before its place in a picture and how far it is on to
/// the next one, 0–256.
fn places(count: i32, last: usize, at: impl Fn(i32) -> f32) -> Vec<(usize, u16)> {
    let place = |n| {
        let v = (at(n) - 0.5).clamp(0.0, last as f32 - 1.001);
        (v as usize, (v.fract() * 256.0) as u16)
    };
    (0..count).map(place).collect()
}

/// A colour between four pixels. In 16 bits: the compiler counts all channels at once then.
#[inline]
fn between<const N: usize>(rows: [&[[u8; N]]; 2], (x, fx): (usize, u16), fy: u16) -> [u16; N] {
    let ([a, b], [c, d]) = ([rows[0][x], rows[0][x + 1]], [rows[1][x], rows[1][x + 1]]);
    let mut out = [0; N];
    for i in 0..N {
        let top = (u16::from(a[i]) * (256 - fx) + u16::from(b[i]) * fx) >> 8;
        let low = (u16::from(c[i]) * (256 - fx) + u16::from(d[i]) * fx) >> 8;
        out[i] = (top * (256 - fy) + low * fy) >> 8;
    }
    out
}

/// A line of a picture `wide` pixels across at the height `(y, fy)`, only where `xs` need it: whole lines are
/// mixed many pixels at a time.
fn line<const N: usize>(
    out: &mut Vec<[u8; N]>,
    px: &[[u8; N]],
    wide: usize,
    (y, fy): (usize, u16),
    xs: &[(usize, u16)],
) {
    out.resize(wide, [0; N]);
    let (Some(first), Some(last)) = (xs.first(), xs.last()) else { return };
    let part = first.0..last.0 + 2;
    let [a, b] = [y, y + 1].map(|y| px[y * wide..][part.clone()].as_flattened());
    for ((out, a), b) in out[part].as_flattened_mut().iter_mut().zip(a).zip(b) {
        *out = ((u16::from(*a) * (256 - fy) + u16::from(*b) * fy) >> 8) as u8;
    }
}

/// A colour between two pixels of a line.
#[inline]
fn on_line<const N: usize>(line: &[[u8; N]], (x, fx): (usize, u16)) -> [u16; N] {
    let (a, b) = (line[x], line[x + 1]);
    let mut out = [0; N];
    for i in 0..N {
        out[i] = (u16::from(a[i]) * (256 - fx) + u16::from(b[i]) * fx) >> 8;
    }
    out
}

/// Lays the eye on the pump's dark screen with these corners. As `screen::shine`, only for a large screen
/// with nothing in front of it: in whole numbers, row by row.
fn show_eye(view: &mut View, eye: &Eye, [o, a, b]: [[f32; 2]; 3]) {
    let [x0, y0, x1, y1] = cross(view.area, screen::bounds([o, a, b]));
    let (ax, ay, bx, by) = (a[0] - o[0], a[1] - o[1], b[0] - o[0], b[1] - o[1]);
    let area = ax * by - ay * bx;
    let size = eye.size.map(|v| v as f32);
    // How far a step to the right goes in the picture, and how much of it a pixel of the window is.
    let (du, dv) = (by / area * size[0], -ay / area * size[1]);
    let side = [size[0] / ax.hypot(ay), size[1] / bx.hypot(by)];
    let (px, wide) = (&eye.px, eye.size[0]);
    let width = (view.area[2] - view.area[0]) as usize;
    for y in y0..y1 {
        let (left, down) = (x0 as f32 + 0.5 - o[0], y as f32 + 0.5 - o[1]);
        let (u, v) = ((left * by - down * bx) / area * size[0], (down * ax - left * ay) / area * size[1]);
        // The pixels of the row that have any of the picture: half a pixel further than its sides.
        let (mut from, mut to) = (0.0f32, (x1 - x0) as f32);
        for (at, step, size, side) in [(u, du, size[0], side[0]), (v, dv, size[1], side[1])] {
            let (p, q) = ((-side * 0.5 - at) / step, (size + side * 0.5 - at) / step);
            (from, to) = (from.max(p.min(q)), to.min(p.max(q)));
        }
        let row = (y - view.area[1]) as usize * width;
        for n in from.ceil().max(0.0) as i32..=(to.floor() as i32).min(x1 - x0 - 1) {
            let (u, v) = (u + du * n as f32, v + dv * n as f32);
            let edge = (u.min(size[0] - u) / side[0]).min(v.min(size[1] - v) / side[1]) + 0.5;
            let [x, y] = [(u, size[0]), (v, size[1])].map(|(at, size)| {
                let at = (at - 0.5).clamp(0.0, size - 1.001);
                (at as usize, (at.fract() * 256.0) as u16)
            });
            let c = between([&px[y.0 * wide..], &px[(y.0 + 1) * wide..]], x, y.1);
            let k = (edge.clamp(0.0, 1.0) * 256.0) as u16;
            let d = &mut view.px[row + (x0 - view.area[0] + n) as usize];
            *d = [0, 1, 2].map(|i| (u16::from(d[i]) + ((c[i] * k) >> 8)).min(255) as u8);
        }
    }
}

/// The launch screen `time` seconds after its start, the camera `pull` of the way back.
pub fn picture(window: [i32; 2], eye: &str, time: f32, pull: f32) -> Image {
    if window[0] < 2 || window[1] < 2 {
        return Image::default();
    }
    let home = page::with(|p| p.model());
    SHOW.with_borrow_mut(|s| {
        let Some(s) = s else { return Image::default() };
        if let Some(near) = s.nearing.take() {
            s.near = near.join().unwrap_or_default();
        }
        s.aim(window, home, time, pull);
        s.draw(window, eye, time, pull);
        s.shown.swap(0, 1);
        s.shown[0].fill(&s.px, window)
    })
}

impl Show {
    /// Has the model made for this window; `home` — the one Home shows, if it is known by now.
    fn aim(&mut self, window: [i32; 2], home: Option<Model>, time: f32, pull: f32) {
        if let Some(far) = self.going.take_if(|g| g.is_finished()) {
            self.far = far.join().ok();
        }
        let live = ui::home_shown() && page::shown();
        let goal = Goal { window, home: live && home.is_some() };
        // On its way the camera does not change its mind, unless the window has changed its size.
        let same = self.goal.is_some_and(|g| g == goal || pull > 0.0 && g.window == window);
        if self.end.is_none() || self.goal.is_none_or(|g| g.window != window) {
            self.end = Some(Camera::of(&usual(window).fit));
            let size = window.map(|v| v / COARSE + 2);
            self.sky = (backdrop::picture(size), size);
        }
        if same || self.going.is_some() || live && home.is_none() && time < PATIENCE {
            return;
        }
        let model = home.filter(|_| live).unwrap_or_else(|| usual(window));
        self.end = Some(Camera::of(&model.fit));
        self.stepped(true);
        (self.goal, self.far, self.seen) = (Some(goal), None, None);
        self.going = std::thread::Builder::new().name("opti-far".into()).spawn(move || Far::new(model)).ok();
    }

    /// Takes the model back from the thread that draws its step; `wait` — even if that takes some time.
    fn stepped(&mut self, wait: bool) {
        let Some(mut far) = self.stepping.take_if(|s| wait || s.is_finished()).and_then(|s| s.join().ok()) else {
            return;
        };
        let old = self.seen.take().map_or_else(Vec::new, |s| s.0);
        self.seen = Some((std::mem::replace(&mut far.out, old), far.size, far.grown));
        self.far = Some(far);
    }

    /// Has the model drawn at `time` on another thread; only its first picture is waited for.
    fn step(&mut self, time: f32, eye: &str, needed: bool) {
        self.stepped(false);
        if let Some(mut far) = self.far.take_if(|f| f.due(time)) {
            let id = eye.to_string();
            let draw = move || {
                far.step(time, &id);
                far.out.clone_from(&far.px);
                far
            };
            self.stepping = std::thread::Builder::new().name("opti-step".into()).spawn(draw).ok();
        }
        if needed && self.seen.is_none() {
            self.stepped(true);
        }
    }

    /// The next picture of the eye is drawn on another thread; only the first one is waited for.
    fn look(&mut self, eye: &str, time: f32, unit: f32) {
        if let Some(done) = self.looking.take_if(|l| l.is_finished()) {
            self.eye = done.join().ok().or(self.eye.take());
        }
        if self.looking.is_none() && self.eye.is_some() {
            let id = eye.to_string();
            let draw = move || Eye::new(&id, time, unit);
            self.looking = std::thread::Builder::new().name("opti-eye".into()).spawn(draw).ok();
        }
        self.eye.get_or_insert_with(|| Eye::new(eye, time, unit));
    }

    fn draw(&mut self, window: [i32; 2], eye: &str, time: f32, pull: f32) {
        let end = self.end.expect("aimed");
        let camera = Camera::new(window, end, time, pull);
        let across = (window[0] as f32).max(window[1] as f32 * SHAPE) / camera.unit;
        let mut share = smooth((across - FADE_FROM) / FADE_OVER);
        if share > 0.0 && self.goal.is_some_and(|g| g.window == window) {
            // The close-up does not reach the edges any more: the model is waited for, if it is late.
            self.far = self.going.take().and_then(|g| g.join().ok()).or(self.far.take());
        }
        if pull > 0.0 {
            self.step(time, eye, share > 0.0);
        }
        if self.seen.is_none() {
            share = 0.0;
        }
        // The eye keeps to a few sizes: what stands still in it is drawn once for each.
        let mut unit = start(window).min(EYE_UNIT);
        while unit > camera.unit * 2.0 {
            unit /= 2.0;
        }
        if share < 1.0 {
            self.look(eye, time, unit);
        }
        let mut px = std::mem::take(&mut self.px);
        px.resize((window[0] * window[1]) as usize, [0; 3]);
        let near = self.near.iter().rev().find(|l| l.unit >= camera.unit).or(self.near.first());
        let near = near.filter(|_| share < 1.0).map(|l| {
            let mid = iso(NEAR_AT[0], NEAR_AT[1], NEAR_AT[2]);
            let [x, y] = [0, 1].map(|i| {
                let half = l.size[i] as f32 / 2.0;
                places(window[i], l.size[i], |n| (camera.sees(window, i, n) - mid[i]) * l.unit + half)
            });
            (l, x, y)
        });
        // Where each pixel is in the window once the camera stands.
        let there = |i: usize, n: i32| end.shows(window, i, camera.sees(window, i, n));
        let far = self.seen.as_ref().filter(|_| share > 0.0).map(|(far, size, grown)| {
            let [x, y] = [0, 1].map(|i| places(window[i], size[i] as usize, |n| there(i, n) * grown));
            (far, size[0] as usize, x, y)
        });
        let (sky, wide) = (&self.sky.0, self.sky.1[0] as usize);
        let [left, down] = [0, 1].map(|i| {
            let part = self.sky.1[i] as f32 / window[i] as f32;
            places(window[i], self.sky.1[i] as usize, |n| there(i, n) * part)
        });
        let corners = CORNERS.map(|[x, y, z]| {
            let q = iso(x, y, z);
            [camera.shows(window, 0, q[0]), camera.shows(window, 1, q[1])]
        });
        let eye = self.eye.as_ref();
        let whole = (share * 256.0) as u16;
        let strip = |view: &mut View| {
            let (top, across) = (view.area[1], window[0] as usize);
            let (mut over, mut under) = (Vec::new(), Vec::new());
            if let Some((l, xs, ys)) = &near {
                for (y, row) in (top..).zip(view.px.chunks_exact_mut(across)) {
                    line(&mut over, &l.px, l.size[0], ys[y as usize], xs);
                    line(&mut under, sky, wide, down[y as usize], &left);
                    for ((d, at), left) in row.iter_mut().zip(xs).zip(&left) {
                        let [r, g, b, a] = on_line(&over, *at);
                        *d = [r, g, b].map(|c| c as u8);
                        if a < 255 {
                            let sky = on_line(&under, *left);
                            *d = [0, 1, 2].map(|i| (u16::from(d[i]) + ((sky[i] * (256 - a)) >> 8)).min(255) as u8);
                        }
                    }
                }
                if let Some(eye) = eye {
                    show_eye(view, eye, corners);
                }
            }
            let Some((far, wide, xs, ys)) = &far else { return };
            for (y, row) in (top..).zip(view.px.chunks_exact_mut(across)) {
                line(&mut under, far, *wide, ys[y as usize], xs);
                for (d, at) in row.iter_mut().zip(xs) {
                    let c = on_line(&under, *at);
                    *d = [0, 1, 2].map(|i| ((u16::from(d[i]) * (256 - whole) + c[i] * whole) >> 8) as u8);
                }
            }
        };
        // Threads take the next strip as they finish one: those with the eye take longer.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 12));
        let rows = 24;
        let strips = Mutex::new((0..).zip(px.chunks_mut((window[0] * rows) as usize)));
        let next = || strips.lock().ok()?.next();
        let work = || {
            while let Some((n, px)) = next() {
                let top = n * rows;
                strip(&mut View { area: [0, top, window[0], top + px.len() as i32 / window[0]], px });
            }
        };
        std::thread::scope(|scope| {
            (1..threads).for_each(|_| drop(scope.spawn(work)));
            work();
        });
        self.px = px;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_close_up_comes_in_three_sizes() {
        let levels = near(&PcLook::default());
        assert_eq!(levels.len(), 3);
        for l in &levels {
            assert_eq!(l.px.len(), l.size[0] * l.size[1]);
            assert!((l.unit - l.size[0] as f32 / NEAR_WIDTH).abs() < 0.01);
            assert!(l.px.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])), "multiplied by alpha");
        }
        let red = near(&opti_core::pclook::of_eye("flower"));
        assert_eq!(red[2].size, levels[2].size);
        assert!(red[2].px != levels[2].px);
        assert!(red[2].px.iter().zip(&levels[2].px).all(|(a, b)| a[3] == b[3]), "the same shape");
    }

    #[test]
    fn the_camera_goes_from_the_pump_to_the_end_exactly() {
        for window in [[980, 600], [1120, 751], [1920, 1040], [3840, 2080]] {
            let end = Camera::of(&usual(window).fit);
            let first = Camera::new(window, end, 0.0, 0.0);
            let near = iso(NEAR_AT[0], NEAR_AT[1], NEAR_AT[2]);
            assert_eq!(first.at, near);
            // The eye is in the middle, and most of the screen around it is in sight.
            let [_, a, b] = CORNERS.map(|[x, y, z]| iso(x, y, z));
            for i in 0..2 {
                let (mid, size) = (first.shows(window, i, (a[i] + b[i]) / 2.0), window[i] as f32);
                assert!((mid / size - 0.5).abs() < 0.12, "{window:?}: {mid}");
            }
            let last = Camera::new(window, end, 9.0, 1.0);
            assert!((last.unit - end.unit).abs() < 0.001 && (0..2).all(|i| (last.at[i] - end.at[i]).abs() < 0.001));
            let units: Vec<f32> = (0..=20).map(|n| Camera::new(window, end, 9.0, n as f32 / 20.0).unit).collect();
            assert!(units.windows(2).all(|u| u[1] < u[0]), "it only draws back");
        }
    }

    #[test]
    fn a_line_is_what_lies_between_two() {
        let px = [[0u8, 100], [40, 100], [80, 100], [100, 200], [140, 200], [180, 200]];
        let xs = [(0, 128), (1, 0)];
        let mut out = Vec::new();
        line(&mut out, &px, 3, (0, 128), &xs);
        assert_eq!(out, [[50, 150], [90, 150], [130, 150]]);
        assert_eq!(xs.map(|x| on_line(&out, x)), [[70, 150], [90, 150]]);
    }
}
