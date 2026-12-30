//! The model on the page "Optimization". A part shines once something is applied in it. The board is shown
//! alone, the rest of the PC goes transparent; Windows is a window that floats over the PC.

use super::dye::Dyes;
pub use super::holo::Lamp;

use super::holo;
use super::layers::{Layers, Sprite};
use super::page::{self, picture, Reused, AWAY, FRAME, MOST_UNIT, SETTLE_TIME};
use super::rig::{fit, layer_names, place, Fit, Item, Rig, ZONES};
use super::view::{View, FULL};
use super::{splash, Device, Kind, Load, Part};
use crate::models::bind;
use crate::{tweakpage, ui, Bench, LivePatch, MainWindow, TweakPart};
use opti_core::i18n::t;
use opti_core::pclook::{PcLook, BOARD};
use slint::{ComponentHandle, Image, Model, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// The parts in the order of their cards, the first five as `rig::zone` numbers them, and their optimizations.
const PARTS: [(&str, &[&str]); 6] = [
    ("cpu", &["power_plan", "game_mode", "menu_delay", "animations"]),
    ("gpu", &["windowed_opt", "game_dvr", "gpu_scheduling", "transparency"]),
    (
        "ram",
        &[
            "widgets",
            "svc_rare",
            "svc_xbox",
            "svc_print",
            "svc_bluetooth",
            "svc_biometric",
            "svc_scan",
            "svc_cast",
            "svc_ai",
        ],
    ),
    ("disk", &["startup_delay", "hibernation", "delivery_opt"]),
    ("board", &["no_ducking", "sticky_keys", "mouse_accel"]),
    (
        "windows",
        &[
            "wu_no_reboot",
            "wu_no_drivers",
            "ads",
            "web_search",
            "copilot",
            "show_ext",
            "classic_menu",
            "dark_mode",
            // `tweakpage::TRACKING` and `EXTRA`: they have a list of their own.
            "diagtrack",
            "ad_id",
            "tailored",
            "activity",
            "recall",
            "typing",
            "web_langs",
            "feedback",
            "app_launches",
            "location",
            "online_speech",
            "error_reports",
            "cloud_clipboard",
            "account_info",
        ],
    ),
];
const MAINBOARD: usize = 4;
const WINDOWS: usize = 5;
/// The other view comes in, seconds; so much of the PC stays over the board.
const TURN: f32 = 0.45;
const GHOST: f32 = 0.12;
/// Room of a picture on its card, logical pixels.
const THUMB: (f32, f32) = (74.0, 46.0);

#[derive(Default)]
struct Page {
    rig: Option<Rig>,
    /// The board alone, while it is in sight.
    bare: Option<Rig>,
    parts: Vec<Part>,
    laptop: bool,
    /// Left, top, width, height of the model in the window, physical pixels.
    area: [i32; 4],
    scale: f32,
    making: u64,
    busy: bool,
    again: bool,
    stale: bool,
    /// The state of the PC, as on Home.
    score: Option<(u32, usize)>,
    chosen: usize,
    hot: Option<usize>,
    /// How much of the light of each part is on, and the lamps of the window.
    levels: [f32; 5],
    lamps: Vec<Lamp>,
    /// How far the board and the window have come, 0–1.
    turned: [f32; 2],
    time: f32,
    last: Option<Instant>,
    /// The PC, the board, what is under the window, and a buffer.
    base: Vec<[u8; 3]>,
    board: Vec<[u8; 3]>,
    under: Vec<[u8; 3]>,
    px: Vec<[u8; 3]>,
    /// The step of the window's floating that is drawn.
    floated: i32,
    scenes: [Reused; 2],
    drawn: [Vec<Reused>; 2],
    patches: Rc<VecModel<LivePatch>>,
    /// Lit and dark pictures of the parts.
    pictures: Vec<[Image; 2]>,
    cards: Rc<VecModel<TweakPart>>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
    static FRAMES: Timer = Timer::default();
    static SETTLE: Timer = Timer::default();
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with_borrow_mut(f)
}

pub fn connect(window: &MainWindow) {
    let bench = window.global::<Bench>();
    bench.on_resized(resized);
    bench.on_point(|x, y| light(at(x, y)));
    bench.on_leave(|| light(None));
    bench.on_press(|x, y| {
        if let Some(part) = at(x, y) {
            pick(part);
        }
    });
    bench.on_hover(|part| light(usize::try_from(part).ok()));
    bench.on_pick(|part| pick(part.clamp(0, WINDOWS as i32) as usize));
}

/// The optimizations of the chosen part.
pub fn tweaks() -> &'static [&'static str] {
    PARTS[with(|p| p.chosen)].1
}

fn pick(part: usize) {
    if with(|p| std::mem::replace(&mut p.chosen, part) != part) {
        ui::refresh();
        aim();
    }
}

fn light(part: Option<usize>) {
    if with(|p| std::mem::replace(&mut p.hot, part) != part) {
        if let Some(window) = ui::window() {
            show(&window);
        }
        aim();
    }
}

/// Shows the change at once where no timer does it.
fn aim() {
    if !FRAMES.with(Timer::running) {
        frame();
    }
}

/// The part of a device; a battery has no optimizations.
fn part_of(d: &Device) -> Option<usize> {
    match d.kind {
        Kind::Cpu { .. } => Some(0),
        Kind::Gpu { .. } => Some(1),
        Kind::Ram { .. } => Some(2),
        Kind::Disk { .. } => Some(3),
        Kind::Battery => None,
    }
}

/// The device a part stands for: the graphics card of its own rather than the integrated one, the disk with
/// Windows.
fn device_of(parts: &[Part], part: usize) -> Option<usize> {
    let best = |d: &Device| matches!(d.kind, Kind::Gpu { integrated: false, .. } | Kind::Disk { system: true, .. });
    let own = || parts.iter().enumerate().filter(|(_, p)| part_of(&p.device) == Some(part));
    own().find(|(_, p)| best(&p.device)).or_else(|| own().next()).map(|(i, _)| i)
}

fn at(x: f32, y: f32) -> Option<usize> {
    with(|p| {
        let rig = p.rig.as_ref().filter(|_| !p.stale)?;
        let (x, y) = ((x * p.scale) as i32, (y * p.scale) as i32);
        match rig.hit(x, y) {
            Some(device) => part_of(&p.parts.get(device)?.device),
            None => rig.on_board(x, y).then_some(MAINBOARD),
        }
    })
}

/// The page is left: its model is made anew next time. The chosen part stays.
pub fn forget() {
    FRAMES.with(Timer::stop);
    SETTLE.with(Timer::stop);
    with(|p| {
        let (chosen, making, busy) = (p.chosen, p.making + 1, p.busy);
        *p = Page { chosen, making, busy, again: false, ..Page::default() };
    });
    if let Some(window) = ui::window() {
        let bench = window.global::<Bench>();
        bench.set_ready(false);
        bench.set_scene(Image::default());
        bench.set_patches(Default::default());
    }
}

/// Another eye or mode: the model takes other colours and lies on another backdrop.
pub fn follow() {
    if with(|p| p.rig.is_some()) {
        make();
    }
}

fn resized(x: f32, y: f32, w: f32, h: f32) {
    let Some(window) = ui::window() else { return };
    let scale = window.window().scale_factor();
    let area = [x, y, w, h].map(|v| (v * scale).round() as i32);
    if area[2] < 40 || area[3] < 40 {
        return;
    }
    let (same, first) = with(|p| {
        let same = p.area == area && p.scale == scale;
        (p.area, p.scale) = (area, scale);
        if !same {
            p.patches.set_vec(Vec::new());
            (p.drawn, p.scenes) = Default::default();
            p.making += 1;
        }
        (same, p.rig.is_none() && !p.busy)
    });
    if same {
        return;
    }
    if first {
        make();
        return;
    }
    // While the area changes its size the old picture stretches.
    FRAMES.with(Timer::stop);
    SETTLE.with(|t| t.start(TimerMode::SingleShot, SETTLE_TIME, make));
}

/// The layers as this page wants them: the light brighter, what is without it darker.
fn contrast(lit: &mut Layers, off: &mut Layers) {
    let names: Vec<String> = lit.sprites.keys().filter(|n| !n.starts_with("sh_")).cloned().collect();
    for name in names {
        let (Some(on), Some(out)) = (lit.sprites.get(&name), off.sprites.get(&name)) else { continue };
        let pairs = || on.px.iter().zip(&out.px);
        let bright = |(p, q): (&[u8; 4], &[u8; 4])| {
            let up = |i: usize| (i32::from(q[i]) + (i32::from(p[i]) - i32::from(q[i])) * 5 / 4).clamp(0, 255) as u8;
            [up(0), up(1), up(2), p[3]]
        };
        let night = [4.0, 7.0, 12.0];
        let dim = |(_, q): (&[u8; 4], &[u8; 4])| {
            let a = f32::from(q[3]) / 255.0;
            let down = |i: usize| (f32::from(q[i]) * 0.38 + night[i] * 0.62 * a) as u8;
            [down(0), down(1), down(2), q[3]]
        };
        let new = |px| Sprite { px, x: on.x, y: on.y, w: on.w, h: on.h };
        let both = [new(pairs().map(bright).collect()), new(pairs().map(dim).collect())];
        let [on, out] = both.map(Arc::new);
        lit.sprites.insert(name.clone(), on);
        off.sprites.insert(name, out);
    }
}

/// Layers with all their light and with none of it.
fn both(names: Vec<String>, unit: f32, look: &PcLook) -> [Layers; 2] {
    let dyes = Dyes::load(names, unit);
    [true, false].map(|on| {
        let mut look = *look;
        look.0.iter_mut().for_each(|p| p.on = on);
        dyes.layers(&look, None)
    })
}

/// A picture without its light on a card: greyer and darker.
fn faded(s: &Sprite) -> Sprite {
    let px = s.px.iter().map(|&[r, g, b, a]| {
        let [r, g, b] = [r, g, b].map(f32::from);
        let grey = 0.213 * r + 0.715 * g + 0.072 * b;
        let [r, g, b] = [r, g, b].map(|v| ((grey + (v - grey) * 0.3) * 0.55) as u8);
        [r, g, b, a]
    });
    Sprite { px: px.collect(), ..*s }
}

fn make() {
    let look = page::look();
    let Some((no, devices, laptop, area, scale)) = with(|p| {
        if p.parts.is_empty() || p.area[2] == 0 {
            return None;
        }
        p.making += 1;
        if p.busy {
            p.again = true;
            return None;
        }
        p.busy = true;
        let devices: Vec<Device> = p.parts.iter().map(|part| part.device.clone()).collect();
        Some((p.making, devices, p.laptop, p.area, p.scale))
    }) else {
        return;
    };
    let items = place(&devices, laptop);
    let size = [area[2], area[3]];
    let fit = fitted(&items, laptop, size, (MOST_UNIT * scale).min(super::layers::K));
    let names = layer_names(&items, laptop);
    let thumbs = with(|p| [0, 1, 2, 3].map(|n| device_of(&p.parts, n).map(|d| page::thumb(&devices[d], laptop))));
    let glow = crate::backdrop::accent(true);
    let glow = [glow.red(), glow.green(), glow.blue()];
    let eye = ui::window().map(|w| w.global::<crate::Appearance>().get_eye()).unwrap_or_default();
    let load = move || {
        let missing = ["cpu", "cgpu", "ram", "nvme"];
        let shown = (0..4).map(|n| thumbs[n].unwrap_or(missing[n])).chain([if laptop { "lap" } else { "board" }]);
        let small = |name: &str| {
            let [_, _, w, h] = super::layers::frame(name);
            let unit = (THUMB.0 / w).min(THUMB.1 / h) * scale;
            let [lit, off] = both(vec![name.into()], unit, &look);
            let own = lit.get(name);
            [if name == "cpu" { super::screen::pump(own, &eye, unit) } else { own.clone() }, faded(off.get(name))]
        };
        let mut pictures: Vec<[Sprite; 2]> = shown.map(small).collect();
        pictures.push([true, false].map(|on| holo::icon([THUMB.0 * scale, THUMB.1 * scale], on.then_some(glow))));
        let [mut lit, mut off] = both(names, fit.unit, &look);
        contrast(&mut lit, &mut off);
        let _ = slint::invoke_from_event_loop(move || {
            let again = with(|p| {
                p.busy = false;
                std::mem::take(&mut p.again)
            });
            let Some(window) = ui::window() else { return };
            if again {
                make();
            } else if with(|p| p.making == no) {
                made(&window, devices, laptop, fit, [lit, off], pictures);
            }
        });
    };
    if std::thread::Builder::new().name("opti-scene".into()).spawn(load).is_err() {
        with(|p| p.busy = false);
    }
}

fn made(
    window: &MainWindow,
    devices: Vec<Device>,
    laptop: bool,
    fit: Fit,
    [lit, off]: [Layers; 2],
    pictures: Vec<[Sprite; 2]>,
) {
    let motion = window.global::<crate::Theme>().get_motion();
    with(|p| {
        p.pictures = pictures.into_iter().map(|two| two.map(|s| picture(&s))).collect();
        let sky = page::sky(window, p.area);
        let mut rig = Rig::new(devices, laptop, fit, Arc::new(lit), sky, None, motion);
        rig.set_off(Arc::new(off));
        rig.set_strip();
        rig.set_levels(p.levels);
        rig.choose(device_of(&p.parts, p.chosen));
        rig.settle(3.0);
        p.turned = views(p.chosen);
        (p.rig, p.bare, p.stale, p.last) = (Some(rig), None, false, None);
        p.lamps.clear();
    });
    show(window);
    frame();
    window.global::<Bench>().set_ready(true);
    run();
}

/// The PC in the picture, lower and smaller where the window over it would not fit.
pub fn fitted(items: &[Item], laptop: bool, size: [i32; 2], most: f32) -> Fit {
    // Free pixels above the PC until the window fits.
    let free = |above: i32| fit(items, laptop, size, [size[0], size[1] - above], most).lower(above);
    (0..size[1] / 2).map(free).find(|f| holo::over(f, laptop) == 0).unwrap_or_else(|| free(0))
}

/// How far the board alone and the window have to come.
fn views(chosen: usize) -> [f32; 2] {
    [MAINBOARD, WINDOWS].map(|n| f32::from(u8::from(chosen == n)))
}

fn run() {
    let there = with(|p| p.rig.is_some());
    let Some(window) = ui::window().filter(|_| there && ui::shown("tweaks") && !splash::covers()) else { return };
    if !window.global::<crate::Theme>().get_motion() || !ui::in_sight(&window) {
        FRAMES.with(Timer::stop);
        return;
    }
    FRAMES.with(|t| {
        if !t.running() {
            with(|p| p.last = None);
            t.start(TimerMode::Repeated, FRAME, || {
                if ui::shown("tweaks") {
                    tick();
                } else {
                    FRAMES.with(Timer::stop);
                }
            });
        }
    });
}

fn tick() {
    if with(|p| !p.moving() || p.last.is_none_or(|last| last.elapsed() >= FRAME)) {
        frame();
    }
    let every = if ui::focused() { FRAME } else { AWAY };
    FRAMES.with(|t| {
        if t.running() && t.interval() != every {
            t.set_interval(every);
        }
    });
}

/// The window is drawing a frame: while something moves the next one begins right after it (`page::drawn`).
pub fn drawn() {
    if FRAMES.with(Timer::running) && with(|p| p.moving()) {
        let _ = slint::invoke_from_event_loop(frame);
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// `a` and `b` of `k` parts out of 256, into `a`.
fn mix(a: &mut [[u8; 3]], b: &[[u8; 3]], k: u32) {
    for (a, b) in a.iter_mut().zip(b) {
        for i in 0..3 {
            a[i] = ((u32::from(a[i]) * (FULL - k) + u32::from(b[i]) * k) >> 8) as u8;
        }
    }
}

/// The PC darker and greyer, its backdrop as it is: `own` — the PC on black, `k` — how much of 256.
fn dim(px: &mut [[u8; 3]], own: &[[u8; 3]], k: i32) {
    for (d, c) in px.iter_mut().zip(own).filter(|(_, c)| **c != [0; 3]) {
        let [r, g, b] = c.map(i32::from);
        let grey = (55 * r + 183 * g + 18 * b) >> 8;
        for i in 0..3 {
            let v = i32::from(c[i]);
            // Half as bright, 0.55 of the colour.
            let dark = (grey * 256 + (v - grey) * 141) >> 9;
            d[i] = (i32::from(d[i]) + (((dark - v) * k) >> 8)).clamp(0, 255) as u8;
        }
    }
}

impl Page {
    fn moving(&self) -> bool {
        self.turned != views(self.chosen) || self.rig.as_ref().is_some_and(Rig::moving)
    }

    fn loads(&self) -> Vec<Load> {
        let level = |p: &Part| part_of(&p.device).map_or(0.0, |n| ((self.levels[n] - 0.6) / 0.4).max(0.0));
        self.parts.iter().map(|p| Load { level: level(p), ..p.load() }).collect()
    }

    /// Draws the picture under the window: the PC, or the board with the PC left over it.
    fn compose(&mut self) {
        let Some(rig) = &mut self.rig else { return };
        let [board, window] = self.turned.map(ease);
        self.under.clone_from(&self.base);
        if window > 0.0 {
            rig.draw_on_black(&mut self.px);
            dim(&mut self.under, &self.px, (window * 256.0) as i32);
        }
        if board > 0.0 {
            mix(&mut self.under, &self.board, ((1.0 - GHOST) * board * FULL as f32) as u32);
        }
    }

    /// The lamps go on and off, the window floats: whether it has to be drawn again.
    fn float(&mut self, dt: f32, motion: bool) -> bool {
        let marks = tweakpage::lamps(PARTS[WINDOWS].1);
        let known = self.lamps.len() == marks.len() && motion;
        let mut new = !known;
        if known {
            for (lamp, mark) in self.lamps.iter_mut().zip(marks) {
                let goal = mark.on;
                let on = if lamp.on < goal { (lamp.on + dt * 2.0).min(goal) } else { (lamp.on - dt * 2.0).max(goal) };
                new |= on != lamp.on || lamp.marked != mark.marked;
                *lamp = Lamp { on, ..mark };
            }
        } else {
            self.lamps = marks;
        }
        // Up and down by 3.5 pixels of the sketch in ten seconds, by quarters of a pixel.
        let step = if motion { (-(self.time * std::f32::consts::TAU / 10.0).cos() * 14.0).round() as i32 } else { 0 };
        new | (std::mem::replace(&mut self.floated, step) != step)
    }

    fn frame(&mut self, bench: &Bench, rim: [u8; 3], glow: holo::Colors, eye: &str, motion: bool) {
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.1));
        let loads = self.loads();
        let (device, hot) = (device_of(&self.parts, self.chosen), self.hot.and_then(|h| device_of(&self.parts, h)));
        let Some(rig) = self.rig.as_mut().filter(|_| !self.stale) else { return };
        if rig.fit.size != [self.area[2], self.area[3]] {
            return;
        }
        self.time += dt;
        let (goal, before) = (views(self.chosen), self.turned);
        for (now, goal) in self.turned.iter_mut().zip(goal) {
            let step = dt / TURN;
            *now = if motion { goal.clamp(*now - step, *now + step) } else { goal };
        }
        rig.set_motion(motion);
        rig.set_eye(eye);
        rig.set_rim(rim);
        rig.set_score(self.score);
        rig.light_part((self.hot == Some(MAINBOARD)).then_some(BOARD));
        rig.choose(device);
        rig.light(hot);
        rig.set_levels(self.levels);
        rig.fill_strip(loads_of(self.levels[MAINBOARD]));
        // Behind the board or the window the PC stands still.
        let away = self.turned.contains(&1.0) && before == self.turned;
        if !away || rig.refilled(&loads) {
            rig.set_loads(loads);
        }
        let turning = before != self.turned;
        let mut whole = turning;
        let mut again = false;
        if !away || rig.unsettled() {
            again = rig.step(dt);
            // Under the other view all of it is one picture.
            if again || self.turned != [0.0; 2] {
                rig.draw(&mut self.base);
                again = true;
            }
        }
        whole |= again;
        if self.turned[0] > 0.0 {
            let board = self.bare.get_or_insert_with(|| {
                let mut board = rig.bare(glow.glow);
                board.set_eye(eye);
                board.set_levels([self.levels[MAINBOARD]; 5]);
                // The pulses are on their way already.
                (0..90).for_each(|_| {
                    board.step(0.03);
                });
                board
            });
            board.set_motion(motion);
            board.set_score(self.score);
            board.set_levels([self.levels[MAINBOARD]; 5]);
            board.fill_strip(loads_of(self.levels[MAINBOARD]));
            let stale = board.step(dt);
            if stale || whole {
                board.draw(&mut self.board);
                whole = true;
            }
        } else {
            self.bare = None;
        }
        let window = self.turned[1] > 0.0;
        let floats = window && self.float(dt, motion);
        let size = [self.area[2], self.area[3]];
        if whole {
            self.compose();
            let fit = self.rig.as_ref().map(|r| r.fit);
            self.px.clone_from(&self.under);
            if let Some(fit) = fit.filter(|_| window) {
                self.draw_window(fit, glow, [0, 0, size[0], size[1]]);
            }
            self.scenes.swap(0, 1);
            bench.set_scene(self.scenes[0].fill(&self.px, size));
        }
        let mut patches = Vec::new();
        if motion && !(whole && self.turned != [0.0; 2]) && !self.rig.as_ref().is_some_and(Rig::restless) {
            let areas = match (&self.rig, &self.bare) {
                (Some(rig), _) if window && floats => vec![holo::area(&rig.fit, self.laptop)],
                (_, _) if window => {
                    // The window stands as it was drawn.
                    return;
                }
                (_, Some(board)) => board.overlays().to_vec(),
                (Some(rig), None) => rig.overlays().to_vec(),
                (None, None) => Vec::new(),
            };
            self.drawn.swap(0, 1);
            self.drawn[0].resize_with(areas.len(), Reused::default);
            for (n, area) in areas.into_iter().enumerate() {
                let [x, y, w, h] = [area[0], area[1], area[2] - area[0], area[3] - area[1]];
                self.patch(area, window, glow);
                let source = self.drawn[0][n].fill(&self.px, [w, h]);
                patches.push(LivePatch { source, x, y, w, h });
            }
        }
        if patches.len() == self.patches.row_count() {
            patches.into_iter().enumerate().for_each(|(i, patch)| self.patches.set_row_data(i, patch));
        } else {
            self.patches.set_vec(patches);
        }
        if bench.get_patches().row_count() != self.patches.row_count() {
            bench.set_patches(self.patches.clone().into());
        }
    }

    /// A part of the scene as it is now, into `px`.
    fn patch(&mut self, area: [i32; 4], window: bool, glow: holo::Colors) {
        let (width, line) = ((area[2] - area[0]) as usize, self.area[2]);
        let rows = |y: i32| {
            let from = (y * line + area[0]) as usize;
            from..from + width
        };
        self.px.resize(width * (area[3] - area[1]) as usize, [0; 3]);
        if let (Some(board), false) = (&self.bare, window) {
            board.draw_overlay(area, &mut self.px);
            for (y, row) in (area[1]..area[3]).zip(self.px.chunks_exact_mut(width)) {
                mix(row, &self.base[rows(y)], (GHOST * FULL as f32).round() as u32);
            }
        } else if let Some(rig) = &self.rig {
            if window {
                for (y, row) in (area[1]..area[3]).zip(self.px.chunks_exact_mut(width)) {
                    row.copy_from_slice(&self.under[rows(y)]);
                }
                let fit = rig.fit;
                self.draw_window(fit, glow, area);
            } else {
                rig.draw_overlay(area, &mut self.px);
            }
        }
    }

    /// The window over the PC; `px` is `area` of the scene.
    fn draw_window(&mut self, fit: Fit, glow: holo::Colors, area: [i32; 4]) {
        let come = ease(self.turned[1]);
        let s = holo::draw(&fit, self.laptop, &self.lamps, self.floated as f32 / 4.0 + (1.0 - come) * 14.0, glow);
        View { area, px: &mut self.px }.over(&s, [0, 0], come);
    }
}

/// How much of a level strip the light of a part fills.
fn loads_of(level: f32) -> f32 {
    ((level - 0.6) / 0.4).max(0.0)
}

fn frame() {
    let Some(window) = ui::window() else { return };
    let (motion, eye) = (window.global::<crate::Theme>().get_motion(), window.global::<crate::Appearance>().get_eye());
    let of = |c: slint::Color| [c.red(), c.green(), c.blue()];
    let deep = of(ui::slint_color(&opti_core::themes::palette(&eye, true).bg_2));
    let glow = holo::Colors { glow: of(crate::backdrop::accent(true)), deep };
    let rim = of(crate::backdrop::accent(!ui::light_theme()));
    with(|p| p.frame(&window.global(), rim, glow, &eye, motion));
}

/// New readings.
pub fn fill(window: &MainWindow, parts: &[Part], score: (u32, usize)) {
    if parts.is_empty() {
        return;
    }
    let new = with(|p| {
        let new = p.parts.len() != parts.len() || p.parts.iter().zip(parts).any(|(a, b)| a.device != b.device);
        p.stale |= new;
        p.parts = parts.to_vec();
        p.score = Some(score);
        p.laptop = parts.iter().any(|part| part.device.kind == Kind::Battery);
        new
    });
    if new {
        make();
    }
    show(window);
    if window.global::<crate::Theme>().get_motion() {
        run();
    } else {
        FRAMES.with(Timer::stop);
        frame();
    }
}

/// How brightly a part shines: the first applied optimization is seen well, all the recommended ones give the
/// rest.
fn level(part: usize) -> f32 {
    let (any, share) = tweakpage::share(PARTS[part].1);
    if any {
        0.6 + 0.4 * share
    } else {
        0.0
    }
}

/// The cards and the light of the parts.
pub fn show(window: &MainWindow) {
    let bench = window.global::<Bench>();
    let levels: Vec<f32> = (0..PARTS.len()).map(level).collect();
    with(|p| {
        p.levels.copy_from_slice(&levels[..ZONES]);
        let name = |n: usize| match device_of(&p.parts, n) {
            Some(d) if n == 3 => page::title(&p.parts, d),
            _ => {
                t(["home.cpu", "home.gpu", "home.ram", "tweaks.part.disk", "tweaks.part.board", "tweaks.part.windows"]
                    [n])
            }
        };
        let cards = PARTS.iter().enumerate().map(|(n, (id, _))| {
            let [lit, dark] = p.pictures.get(n).cloned().unwrap_or_default();
            let about = t(&format!("tweaks.about.{id}"));
            TweakPart { name: name(n).into(), about: about.into(), lit, dark, level: levels[n], hot: p.hot == Some(n) }
        });
        bind(&p.cards, cards.collect(), || bench.get_parts(), |v| bench.set_parts(v));
        bench.set_chosen(p.chosen as i32);
        bench.set_hot(p.hot.is_some());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livepc::tests::pc;
    use opti_core::system::history::History;
    use opti_core::tweaks::catalog::TWEAKS;

    #[test]
    fn every_optimization_belongs_to_one_part() {
        for tweak in TWEAKS {
            let own = PARTS.iter().filter(|(_, ids)| ids.contains(&tweak.id)).count();
            assert_eq!(own, 1, "{}", tweak.id);
        }
        assert_eq!(PARTS.iter().map(|(_, ids)| ids.len()).sum::<usize>(), TWEAKS.len());
    }

    fn page(kit: &str) -> Page {
        let (devices, laptop) = pc(kit);
        let part = |device| Part {
            device,
            history: History::new(4),
            temperature: None,
            fan: None,
            space: (1, 4),
            plugged: None,
            at: None,
        };
        let items = place(&devices, laptop);
        let size = [400, 300];
        let fit = fit(&items, laptop, size, size, 22.0);
        let [mut lit, mut off] = both(layer_names(&items, laptop), fit.unit, &PcLook::default());
        contrast(&mut lit, &mut off);
        let mut rig = Rig::new(devices.clone(), laptop, fit, Arc::new(lit), vec![[200; 3]; 400 * 300], None, false);
        rig.set_off(Arc::new(off));
        rig.set_strip();
        rig.set_levels([0.0; 5]);
        rig.settle(3.0);
        Page { rig: Some(rig), parts: devices.into_iter().map(part).collect(), laptop, ..Page::default() }
    }

    impl Page {
        /// The model once its light has settled at `levels`.
        fn lit(&mut self, levels: [f32; 5]) -> Vec<[u8; 3]> {
            let rig = self.rig.as_mut().expect("made");
            rig.set_levels(levels);
            for _ in 0..100 {
                rig.step(0.05);
            }
            let mut px = Vec::new();
            rig.draw(&mut px);
            px
        }
    }

    fn sum(px: &[[u8; 3]]) -> u64 {
        px.as_flattened().iter().map(|v| u64::from(*v)).sum()
    }

    #[test]
    fn a_part_shines_by_what_is_applied_in_it() {
        for kit in ["my", "note"] {
            let mut p = page(kit);
            let dark = sum(&p.lit([0.0; 5]));
            for n in 0..5 {
                let mut levels = [0.0; 5];
                levels[n] = 0.6;
                let some = sum(&p.lit(levels));
                levels[n] = 1.0;
                let all = sum(&p.lit(levels));
                assert!(dark < some && some < all, "{kit} {n}: {dark} {some} {all}");
            }
        }
    }

    #[test]
    fn the_board_alone_has_its_traces_only_when_lit() {
        for kit in ["my", "note"] {
            let p = page(kit);
            let shown = |level: f32| {
                let mut board = p.rig.as_ref().expect("made").bare([90, 200, 255]);
                board.set_levels([level; 5]);
                (0..60).for_each(|_| {
                    board.step(0.03);
                });
                let mut px = Vec::new();
                board.draw(&mut px);
                sum(&px)
            };
            assert!(shown(1.0) > shown(0.0), "{kit}");
        }
    }

    #[test]
    fn dimming_leaves_the_backdrop() {
        let mut px = [[200; 3], [180, 100, 40]];
        dim(&mut px, &[[0; 3], [180, 100, 40]], 256);
        assert_eq!(px[0], [200; 3]);
        assert!(px[1].iter().zip([180, 100, 40]).all(|(a, b)| *a < b));
    }

    #[test]
    fn the_part_of_a_kind_is_the_main_device() {
        for (kit, part, layer) in [("gpus", 1, "gpu"), ("igpu", 1, "cgpu"), ("note", 3, "lnvme")] {
            let p = page(kit);
            let d = device_of(&p.parts, part).expect("there is one");
            assert_eq!(page::thumb(&p.parts[d].device, p.laptop), layer, "{kit}");
        }
    }
}
