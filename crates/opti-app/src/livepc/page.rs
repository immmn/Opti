//! The live Home in the window: the model's frames, the device cards, the details of the chosen one.

use super::dye::{self, Dyes};
use super::layers::{Layers, Sprite};
use super::rig::{fit, layer_names, place, Fit, Item, Rig};
use super::{colors, splash, Device, Kind, Part};
use crate::models::bind;
use crate::{chart, tweakpage, ui, FactRow, LiveCard, LiveChip, LiveHome, LivePatch, LiveTweak, MainWindow};
use opti_core::i18n::{t, tv};
use opti_core::pclook::PcLook;
use opti_core::system::format::{bytes, short_gpu};
use opti_win::hardware::Bus;
use slint::{ComponentHandle, Image, Model, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 60 frames per second: fans and pulses need no more. Parts on their way go at the monitor's rate (`drawn`).
pub const FRAME: Duration = Duration::from_micros(16_666);
/// 30 while the user works in another window: games slow down the same way.
pub const AWAY: Duration = Duration::from_micros(33_333);
/// The area keeps its size this long before the model is made anew for it; until then it stretches.
pub const SETTLE_TIME: Duration = Duration::from_millis(120);
/// The largest scene unit, logical pixels: a bigger model would cost more than it shows.
pub const MOST_UNIT: f32 = 36.0;
/// The chart in the details, logical pixels.
const CHART: (f64, f64) = (242.0, 58.0);
/// Room of a part's picture on its card, logical pixels.
const THUMB: (f32, f32) = (70.0, 60.0);
/// More cards than this do not fit in a row: the most numerous kind becomes one card.
const MOST_CARDS: usize = 6;

/// What the details on the right are about.
#[derive(Default, Clone, PartialEq)]
enum Choice {
    /// Nothing: there are no details, the model has the whole width.
    #[default]
    Nothing,
    /// The state of the whole PC.
    State,
    Part(String),
}

#[derive(Default)]
pub struct Page {
    pub rig: Option<Rig>,
    pub parts: Vec<Part>,
    pub laptop: bool,
    /// The colours of the model: those wanted and those it has.
    pub look: PcLook,
    dyed: PcLook,
    /// The user has chosen the look: it does not follow the eye.
    pub own: bool,
    pub colors: colors::Panel,
    /// The state of the PC, 0–100, and how good it is: 0 — fine, 1 — so-so, 2 — bad.
    score: Option<(u32, usize)>,
    /// Left, top, width, height of the model in the window, physical pixels.
    area: [i32; 4],
    pub scale: f32,
    /// The width the open details leave to the model, and the height the panel of colours does.
    room: [i32; 2],
    /// The number of the model wanted now: one that began for something else is dropped.
    making: u64,
    /// A model is being made; `again` — another one is wanted after it.
    busy: bool,
    again: bool,
    /// The layers with their light out are being made.
    darkening: bool,
    /// The model was made for other devices: nothing is drawn or found on it until the new one comes.
    stale: bool,
    choice: Choice,
    hot: Option<String>,
    last: Option<Instant>,
    /// The last frame is not on screen yet.
    waits: bool,
    /// When the last reading was taken and when it came here, and how often they come.
    sampled_at: Option<Instant>,
    wave_from: Option<Instant>,
    every: Duration,
    /// The top of a disk's chart, bytes per second, and the time of the last wave.
    top: f64,
    waved_at: Option<Instant>,
    thumbs: HashMap<&'static str, Image>,
    /// The picture of the pump for its card with a dark screen, its scene unit, and the eye put on it.
    pump: Option<(Layers, f32)>,
    pump_eye: String,
    patches: Rc<VecModel<LivePatch>>,
    /// The pixels of the last two sets of patches: the older one is free to draw the next frame in, which is
    /// cheaper than new memory every time.
    drawn: [Vec<Reused>; 2],
    /// The same for the whole scene.
    scenes: [Reused; 2],
    px: Vec<[u8; 3]>,
    /// The model cut out of its picture, for the time the window changes its size, and how it fitted there.
    ghost: Option<(Image, Fit)>,
    cards: Rc<VecModel<LiveCard>>,
    chips: Rc<VecModel<LiveChip>>,
    facts: Rc<VecModel<FactRow>>,
    tweaks: Rc<VecModel<LiveTweak>>,
}

/// The pixels of a picture. Its memory serves again once Slint has let go of the picture.
pub struct Reused(SharedPixelBuffer<Rgb8Pixel>);

impl Default for Reused {
    fn default() -> Self {
        Reused(SharedPixelBuffer::new(0, 0))
    }
}

impl Reused {
    pub fn fill(&mut self, px: &[[u8; 3]], [w, h]: [i32; 2]) -> Image {
        if [self.0.width(), self.0.height()] != [w as u32, h as u32] {
            self.0 = SharedPixelBuffer::new(w as u32, h as u32);
        }
        self.0.make_mut_bytes().copy_from_slice(px.as_flattened());
        Image::from_rgb8(self.0.clone())
    }
}

impl Page {
    fn moving(&self) -> bool {
        self.rig.as_ref().is_some_and(Rig::moving)
    }

    pub fn close_details(&mut self) {
        (self.choice, self.hot) = (Choice::Nothing, None);
    }

    /// The model as it will stand in the window, for the launch screen; a notebook's opens after a usual PC.
    pub fn model(&self) -> Option<splash::Model> {
        if self.parts.is_empty() || self.area[2] == 0 || self.laptop {
            return None;
        }
        let devices: Vec<Device> = self.parts.iter().map(|part| part.device.clone()).collect();
        let [x, y, ..] = self.area;
        let own = self.fit(&place(&devices, false));
        let window = ui::window()?.window().size();
        let aside = self.choice != Choice::Nothing;
        Some(splash::Model {
            loads: self.parts.iter().map(Part::load).collect(),
            score: self.score,
            look: self.look,
            fit: own.in_window([window.width as i32, window.height as i32], [x, y], aside),
            chosen: self.chosen(),
            devices,
        })
    }

    /// The size and the place of the model in its area.
    fn fit(&self, items: &[Item]) -> Fit {
        let room = [self.room[0], if self.colors.open { self.room[1] } else { self.area[3] }];
        let most = (MOST_UNIT * self.scale).min(super::layers::K);
        fit(items, self.laptop, [self.area[2], self.area[3]], room, most)
    }

    /// The size of the window changes: the model keeps its shape and goes to where it will stand.
    fn haunt(&mut self, live: &LiveHome) {
        let devices: Vec<Device> = self.parts.iter().map(|part| part.device.clone()).collect();
        let fit = self.fit(&place(&devices, self.laptop));
        let Some(rig) = &mut self.rig else { return };
        let (image, old) = self.ghost.get_or_insert_with(|| {
            let size = rig.fit.size;
            let on = |shade: u8| {
                let sky = rig.set_sky(vec![[shade; 3]; (size[0] * size[1]) as usize]);
                let mut px = Vec::new();
                rig.draw(&mut px);
                rig.set_sky(sky);
                px
            };
            (cut_out(on, size), rig.fit)
        });
        let aside = self.choice != Choice::Nothing || self.colors.part.is_some();
        let [x, y, w, h] = fit.carry(old, aside);
        live.set_ghost(LivePatch { source: image.clone(), x, y, w, h });
    }

    fn chosen(&self) -> Option<usize> {
        let Choice::Part(id) = &self.choice else { return None };
        self.parts.iter().position(|part| part.device.id == *id)
    }

    /// Puts the eye on the pump of the processor's card.
    fn light_pump(&mut self, eye: &str) {
        let Some((layers, unit)) = self.pump.as_ref().filter(|_| self.pump_eye != eye) else { return };
        self.thumbs.insert("cpu", picture(&super::screen::pump(layers.get("cpu"), eye, *unit)));
        self.pump_eye = eye.into();
    }
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
    static FRAMES: Timer = Timer::default();
    static SETTLE: Timer = Timer::default();
}

pub fn with<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with_borrow_mut(f)
}

pub fn connect(window: &MainWindow) {
    let live = window.global::<LiveHome>();
    live.on_resized(resized);
    live.on_point(|x, y| if coloring() { colors::point(x, y) } else { light(at(x, y)) });
    live.on_leave(|| if coloring() { colors::hover(None) } else { light(None) });
    live.on_press(|x, y| {
        if coloring() {
            colors::press(x, y);
        } else {
            toggle(at(x, y).map_or(Choice::Nothing, Choice::Part));
        }
    });
    live.on_faded(|| {
        if let Some(window) = ui::window() {
            window.global::<LiveHome>().set_before(Image::default());
        }
    });
    colors::connect(window);
    super::bench::connect(window);
    live.on_hover(|device| light(id_of(device)));
    live.on_pick(|device| toggle(id_of(device).map_or(Choice::State, Choice::Part)));
    live.on_close(|| toggle(Choice::Nothing));
    live.on_apply(|| {
        if let Some(ids) = with(|p| p.chosen().map(|c| tweaks_of(&p.parts[c].device))) {
            tweakpage::apply_only(ids);
        }
    });
    // `pixel` — the length of a physical pixel; the window size makes the glass follow the backdrop.
    window.global::<crate::Frost>().on_plate(|x, y, w, h, radius, window_w, window_h, pixel, _eye, dark| {
        let scale = 1.0 / pixel;
        let window = [window_w, window_h].map(|v| (v * scale).round() as u32);
        crate::glass::plate((window[0], window[1]), [x, y, w, h].map(|v| v * scale), radius, scale, dark)
    });
}

/// The colours of the PC, whether Home is open or not.
pub fn look() -> PcLook {
    let saved = colors::saved().0;
    with(|p| if p.rig.is_some() { p.look } else { saved })
}

/// The colours the user has chosen; until then the PC follows the eye. After a change of the eye `look` is
/// still that of the old one for a moment.
pub fn own_look() -> Option<PcLook> {
    let (saved, own) = colors::saved();
    with(|p| if p.rig.is_some() { p.own.then_some(p.look) } else { own.then_some(saved) })
}

/// Another eye or mode: a new backdrop lies under the model. The PC takes the colours of the eye, unless it has
/// some of the user's own.
pub fn follow() {
    let (look, own) = colors::saved();
    let there = with(|p| {
        if !own {
            p.look = look;
        }
        p.rig.is_some()
    });
    if there {
        make();
    }
    super::bench::follow();
}

/// The launch screen gives way to Home: the model goes on from the one there.
pub fn arrive(from: Option<&Rig>) {
    with(|p| {
        if let (Some(rig), Some(from)) = (p.rig.as_mut(), from) {
            rig.go_on(from);
        }
    });
    if from.is_some() {
        // Home shows through at once: the same moment has to be on it.
        frame();
    }
    run();
}

/// Another Home is shown now: the model stands still.
pub fn rest() {
    FRAMES.with(Timer::stop);
}

/// The window is gone: so is everything made for it. The choice stays.
pub fn forget() {
    colors::save();
    super::bench::forget();
    FRAMES.with(Timer::stop);
    SETTLE.with(Timer::stop);
    with(|p| {
        let (choice, making, busy) = (std::mem::take(&mut p.choice), p.making + 1, p.busy);
        *p = Page { choice, making, busy, ..Page::default() };
    });
}

/// The colours are being chosen: the model answers for them.
fn coloring() -> bool {
    with(|p| p.colors.open)
}

fn id_of(device: i32) -> Option<String> {
    with(|p| usize::try_from(device).ok().and_then(|i| p.parts.get(i)).map(|part| part.device.id.clone()))
}

fn at(x: f32, y: f32) -> Option<String> {
    with(|p| {
        let device = p.rig.as_ref().filter(|_| !p.stale)?.hit((x * p.scale) as i32, (y * p.scale) as i32)?;
        Some(p.parts.get(device)?.device.id.clone())
    })
}

fn light(id: Option<String>) {
    if with(|p| std::mem::replace(&mut p.hot, id.clone()) != id) {
        aim();
    }
}

/// Shows these details; the ones shown already are closed.
fn toggle(choice: Choice) {
    colors::toggle(false);
    let part = with(|p| {
        p.choice = if p.choice == choice { Choice::Nothing } else { choice };
        matches!(p.choice, Choice::Part(_))
    });
    if part {
        tweakpage::open();
        darken();
    }
    aim();
}

/// A part taken out goes dark: its layers without light are made when one is chosen for the first time.
fn darken() {
    let Some((names, unit, look, no)) = with(|p| {
        let rig = p.rig.as_ref().filter(|r| r.off.sprites.is_empty() && !p.darkening && !p.stale)?;
        let devices: Vec<Device> = p.parts.iter().map(|part| part.device.clone()).collect();
        p.darkening = true;
        Some((layer_names(&place(&devices, p.laptop), p.laptop), rig.fit.unit, p.dyed, p.making))
    }) else {
        return;
    };
    let load = move || {
        let off = Arc::new(dye::dark(names, unit, &look));
        let _ = slint::invoke_from_event_loop(move || {
            let again = with(|p| {
                p.darkening = false;
                let (same, chosen) = (p.making == no && p.dyed == look, p.chosen().is_some());
                match p.rig.as_mut().filter(|r| same && r.fit.unit == unit) {
                    Some(rig) => rig.set_off(off),
                    None => return chosen,
                }
                false
            });
            if again {
                darken();
            }
        });
    };
    if std::thread::Builder::new().name("opti-dark".into()).spawn(load).is_err() {
        with(|p| p.darkening = false);
    }
}

/// Shows the choice and the light at once, not with the next reading.
pub fn aim() {
    let Some(window) = ui::window() else { return };
    show_texts(&window);
    if !FRAMES.with(Timer::running) {
        frame();
    }
}

fn resized(x: f32, y: f32, w: f32, h: f32, room: f32, tall: f32) {
    let Some(window) = ui::window() else { return };
    let scale = window.window().scale_factor();
    let area = [x, y, w, h].map(|v| (v * scale).round() as i32);
    if area[2] < 40 || area[3] < 40 {
        return;
    }
    let (same, first) = with(|p| {
        let same = p.area == area && p.scale == scale;
        (p.area, p.scale) = (area, scale);
        p.room = [room, tall].map(|v| (v * scale).round() as i32);
        if !same {
            p.patches.set_vec(Vec::new());
            (p.drawn, p.scenes) = Default::default();
            // What is being made is for the old area.
            p.making += 1;
            p.haunt(&window.global());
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
    // Until then the model is a picture of its own, so the frames wait too.
    FRAMES.with(Timer::stop);
    SETTLE.with(|t| t.start(TimerMode::SingleShot, SETTLE_TIME, make));
}

/// Makes the model for the devices and the area of now; its layers are read in the background.
pub fn make() {
    let look = colors::saved();
    let Some((no, items, laptop, fit, old, scale, names)) = with(|p| {
        if p.parts.is_empty() || p.area[2] == 0 {
            return None;
        }
        p.making += 1;
        // Changes not written yet are newer than the settings.
        if p.rig.is_none() {
            (p.look, p.own) = look;
        }
        if p.busy {
            p.again = true;
            return None;
        }
        p.busy = true;
        let devices: Vec<Device> = p.parts.iter().map(|part| part.device.clone()).collect();
        let items = place(&devices, p.laptop);
        let fit = p.fit(&items);
        let names = layer_names(&items, p.laptop);
        let old = p.rig.as_ref().filter(|r| r.fit.unit == fit.unit && p.dyed == p.look).map(|r| r.layers.clone());
        let thumbs: Vec<&'static str> = p.parts.iter().map(|part| thumb(&part.device, p.laptop)).collect();
        Some((p.making, devices, p.laptop, fit, old, p.scale, (names, thumbs, p.look, p.colors.open)))
    }) else {
        return;
    };
    let (names, thumbs, look, coloring) = names;
    let load = move || {
        let small = |name: &'static str| {
            let [_, _, w, h] = super::layers::frame(name);
            let unit = (THUMB.0 / w).min(THUMB.1 / h) * scale;
            (name, dye::load(vec![name.into()], unit, &look), unit)
        };
        let thumbs: Vec<_> = thumbs.into_iter().map(small).collect();
        let dyes = coloring.then(|| Dyes::load(names.clone(), fit.unit));
        let layers = match (&dyes, old.filter(|l| names.iter().all(|n| l.has(n)))) {
            (Some(dyes), _) => Arc::new(dyes.layers(&look, None)),
            (None, Some(same)) => same,
            (None, None) => Arc::new(dye::load(names, fit.unit, &look)),
        };
        let _ = slint::invoke_from_event_loop(move || {
            let again = with(|p| {
                p.busy = false;
                std::mem::take(&mut p.again)
            });
            let Some(window) = ui::window() else { return };
            if again {
                make();
                return;
            }
            let motion = window.global::<crate::Theme>().get_motion();
            let made = with(|p| {
                if p.making != no {
                    return false;
                }
                for (name, layers, unit) in thumbs {
                    p.thumbs.insert(name, picture(layers.get(name)));
                    if name == "cpu" {
                        p.pump = Some((layers, unit));
                        p.pump_eye.clear();
                    }
                }
                p.light_pump(&window.global::<crate::Appearance>().get_eye());
                let sky = sky(&window, p.area);
                // The panel of colours has changed the size of the model: the old one fades away.
                if p.rig.as_ref().is_some_and(|old| old.fit.size == fit.size && old.fit.unit != fit.unit) {
                    let live = window.global::<LiveHome>();
                    live.set_before(live.get_scene());
                    live.set_swaps(live.get_swaps() + 1);
                }
                (p.dyed, p.colors.dyes) = (look, dyes);
                p.colors.stale = p.look != look;
                p.rig = Some(Rig::new(items, laptop, fit, layers, sky, p.rig.as_ref(), motion));
                p.stale = false;
                true
            });
            if made {
                if with(|p| p.chosen().is_some()) {
                    darken();
                }
                show_texts(&window);
                frame();
                with(|p| p.ghost = None);
                window.global::<LiveHome>().set_ghost(LivePatch::default());
                run();
            }
        });
    };
    if std::thread::Builder::new().name("opti-scene".into()).spawn(load).is_err() {
        with(|p| p.busy = false);
    }
}

/// A picture without its backdrop: `on` draws it on black and on white, and what differs is how clear it is.
pub fn cut_out(mut on: impl FnMut(u8) -> Vec<[u8; 3]>, [w, h]: [i32; 2]) -> Image {
    let (dark, light) = (on(0), on(255));
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    for (out, (d, l)) in buffer.make_mut_slice().iter_mut().zip(dark.iter().zip(&light)) {
        let clear: u32 = (0..3).map(|i| u32::from(l[i].saturating_sub(d[i]))).sum();
        let a = 255 - (clear / 3) as u8;
        *out = Rgba8Pixel { r: d[0].min(a), g: d[1].min(a), b: d[2].min(a), a };
    }
    Image::from_rgba8_premultiplied(buffer)
}

/// The window backdrop under the model.
pub fn sky(window: &MainWindow, area: [i32; 4]) -> Vec<[u8; 3]> {
    let size = window.window().size();
    crate::backdrop::sky(size.width, size.height, !ui::light_theme(), area, crate::backdrop::CRISP)
}

pub fn picture(s: &Sprite) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(s.w as u32, s.h as u32);
    for (out, [r, g, b, a]) in buffer.make_mut_slice().iter_mut().zip(&s.px) {
        *out = Rgba8Pixel { r: *r, g: *g, b: *b, a: *a };
    }
    Image::from_rgba8_premultiplied(buffer)
}

/// Starts the frames, if there is something to move and someone to see it.
fn run() {
    let moves = with(|p| p.rig.is_some());
    let Some(window) = ui::window().filter(|_| moves && ui::home_shown() && !splash::covers()) else {
        return;
    };
    if !window.global::<crate::Theme>().get_motion() || !ui::in_sight(&window) {
        FRAMES.with(Timer::stop);
        return;
    }
    FRAMES.with(|t| {
        if !t.running() {
            with(|p| p.last = None);
            t.start(TimerMode::Repeated, ui::beat(&window, FRAME), || {
                if ui::home_shown() {
                    tick();
                    let due = with(|p| {
                        let open = matches!(p.choice, Choice::Part(_));
                        open && p.waved_at.is_none_or(|at| at.elapsed() + FRAME / 2 >= chart::FRAME)
                    });
                    if let Some(window) = ui::window().filter(|_| due) {
                        draw_wave(&window.global());
                    }
                } else {
                    FRAMES.with(Timer::stop);
                }
            });
        }
    });
}

/// A tick of the timer. While parts move, `drawn` leads and the timer only makes sure it goes on.
fn tick() {
    if with(|p| (!p.moving() && !p.waits) || p.last.is_none_or(|last| last.elapsed() >= FRAME)) {
        frame();
    }
    let Some(window) = ui::window() else { return };
    let every = ui::beat(&window, if ui::focused() { FRAME } else { AWAY });
    FRAMES.with(|t| {
        if t.running() && t.interval() != every {
            t.set_interval(every);
        }
    });
}

/// The window is drawing a frame. While parts move the next one is begun right after it: at the monitor's
/// rate where there is time for that, and never a frame that nobody would see.
pub fn drawn() {
    if FRAMES.with(Timer::running) {
        let shown = with(|p| std::mem::take(&mut p.waits));
        if with(|p| p.moving()) {
            let _ = slint::invoke_from_event_loop(frame);
        } else if shown {
            // Counted from here the frames come at equal gaps.
            FRAMES.with(Timer::restart);
        }
    }
    super::bench::drawn();
}

/// One frame of the model.
fn frame() {
    let Some(window) = ui::window() else { return };
    let live = window.global::<LiveHome>();
    let motion = window.global::<crate::Theme>().get_motion();
    let eye = window.global::<crate::Appearance>().get_eye();
    let rim = window.global::<crate::Theme>().get_accent();
    with(|p| {
        let now = Instant::now();
        let dt = p.last.replace(now).map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.1));
        p.waits = true;
        let index = |id: &String| p.parts.iter().position(|part| part.device.id == *id);
        let (chosen, hot) = (p.chosen(), p.hot.as_ref().and_then(index));
        let open = p.choice != Choice::Nothing;
        p.light_pump(&eye);
        let Some(rig) = p.rig.as_mut().filter(|_| !p.stale) else { return };
        // While the area changes its size `ghost` stands there.
        if rig.fit.size != [p.area[2], p.area[3]] {
            return;
        }
        if let Some(dyes) = p.colors.dyes.as_ref().filter(|_| p.colors.stale) {
            rig.dye(Arc::new(dyes.layers(&p.look, Some((&rig.layers, &p.dyed)))));
            p.dyed = p.look;
            p.colors.stale = false;
        }
        rig.set_motion(motion);
        rig.set_eye(&eye);
        rig.set_rim([rim.red(), rim.green(), rim.blue()]);
        rig.set_score(p.score);
        rig.make_room(open || p.colors.part.is_some());
        rig.light_part(p.colors.hot.or(p.colors.part));
        rig.choose(chosen);
        rig.light(hot);
        rig.set_loads(p.parts.iter().map(Part::load).collect());
        if rig.step(dt) {
            rig.draw(&mut p.px);
            p.scenes.swap(0, 1);
            live.set_scene(p.scenes[0].fill(&p.px, rig.fit.size));
        } else if !rig.moving() {
            p.scenes[1] = Reused::default();
        }
        let mut patches = Vec::new();
        // While the model moves aside the whole picture is new every frame.
        if motion && !rig.restless() {
            p.drawn.swap(0, 1);
            p.drawn[0].resize_with(rig.overlays().len(), Reused::default);
            for (area, buffer) in rig.overlays().iter().zip(&mut p.drawn[0]) {
                let [x, y, w, h] = [area[0], area[1], area[2] - area[0], area[3] - area[1]];
                p.px.resize((w * h) as usize, [0; 3]);
                rig.draw_overlay(*area, &mut p.px);
                patches.push(LivePatch { source: buffer.fill(&p.px, [w, h]), x, y, w, h });
            }
        }
        if patches.len() == p.patches.row_count() {
            patches.into_iter().enumerate().for_each(|(i, patch)| p.patches.set_row_data(i, patch));
        } else {
            p.patches.set_vec(patches);
        }
        if live.get_patches().row_count() != p.patches.row_count() {
            live.set_patches(p.patches.clone().into());
        }
    });
}

/// New readings (`home::fill`).
pub fn fill(window: &MainWindow, parts: &[Part], score: (u32, usize), sampled_at: Option<Instant>, every: Duration) {
    let (new, details) = with(|p| {
        p.score = Some(score);
        let new = p.parts.len() != parts.len() || p.parts.iter().zip(parts).any(|(a, b)| a.device != b.device);
        p.stale |= new;
        p.parts = parts.to_vec();
        // Other refreshes come with the same readings.
        if p.sampled_at != sampled_at {
            (p.sampled_at, p.wave_from) = (sampled_at, Some(Instant::now()));
        }
        p.every = every;
        p.laptop = parts.iter().any(|part| part.device.kind == Kind::Battery);
        (new, matches!(p.choice, Choice::Part(_)))
    });
    if new {
        make();
    }
    if details {
        tweakpage::open();
    }
    show_texts(window);
    if window.global::<crate::Theme>().get_motion() {
        run();
    } else {
        FRAMES.with(Timer::stop);
        frame();
    }
}

// ---------------------------------------------------------------- texts

fn percent(v: f64) -> String {
    format!("{v:.0}%")
}

/// The layer that stands for a device on its card.
pub fn thumb(d: &Device, laptop: bool) -> &'static str {
    match &d.kind {
        // The integrated graphics of a notebook is in the same chip.
        Kind::Cpu { .. } | Kind::Gpu { integrated: true, .. } if laptop => "lcpu",
        Kind::Cpu { .. } => "cpu",
        Kind::Ram { .. } if laptop => "lram",
        Kind::Ram { .. } => "ram",
        Kind::Gpu { integrated: true, .. } => "cgpu",
        Kind::Gpu { .. } if laptop => "lgpu",
        Kind::Gpu { .. } => "gpu",
        Kind::Disk { bus: Bus::Nvme, .. } if laptop => "lnvme",
        Kind::Disk { bus: Bus::Nvme, .. } => "nvme",
        Kind::Disk { bus: Bus::Ssd | Bus::Unknown, .. } => "ssd",
        Kind::Disk { bus: Bus::Hdd, .. } => "hdd",
        Kind::Battery => "lbat",
    }
}

fn drive_letters(letters: &[char]) -> String {
    letters.iter().map(|l| format!("{l}:")).collect::<Vec<_>>().join(", ")
}

/// The name on a card; `many` — there are several such devices, so the kind alone is not enough.
fn name(d: &Device, many: bool) -> String {
    match &d.kind {
        Kind::Cpu { .. } => t("home.cpu"),
        Kind::Ram { .. } => t("home.ram"),
        Kind::Gpu { name, .. } if many && !name.is_empty() => short_gpu(name),
        Kind::Gpu { .. } => t("home.gpu"),
        Kind::Disk { letters, .. } => tv("live.disk", &[("letters", &drive_letters(letters))]),
        Kind::Battery => t("live.battery"),
    }
}

/// The name of the device `i` among all of them; the same names are numbered.
pub fn title(parts: &[Part], i: usize) -> String {
    let kind = |part: &Part| std::mem::discriminant(&part.device.kind);
    let many = parts.iter().filter(|part| kind(part) == kind(&parts[i])).count() > 1;
    let own = name(&parts[i].device, many);
    let same = |part: &&Part| name(&part.device, many) == own;
    match (parts.iter().filter(same).count(), parts[..=i].iter().filter(same).count()) {
        (0 | 1, _) => own,
        (_, n) => format!("{own} ({n})"),
    }
}

/// The number on a card.
fn value(p: &Part) -> String {
    match &p.device.kind {
        Kind::Disk { .. } => bytes(p.space.0),
        _ => p.history.last().map_or_else(|| "—".into(), percent),
    }
}

fn speed(bytes_per_sec: f64) -> String {
    tv("live.per_sec", &[("size", &bytes(bytes_per_sec as u64))])
}

/// Cards in a row, each with its devices. Too many — the most numerous kind shares one.
fn groups(parts: &[Part]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = (0..parts.len()).map(|i| vec![i]).collect();
    let kind = |g: &Vec<usize>| std::mem::discriminant(&parts[g[0]].device.kind);
    while groups.len() > MOST_CARDS {
        let count = |g: &Vec<usize>| groups.iter().filter(|other| kind(other) == kind(g)).count();
        // The first of the most numerous: `max_by_key` would take the last.
        let Some(most) = groups.iter().rev().max_by_key(|g| count(g)).filter(|g| count(g) > 1).map(kind) else { break };
        let first = groups.iter().position(|g| kind(g) == most).unwrap_or(0);
        let (same, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| kind(g) == most);
        groups = rest;
        groups.insert(first, same.concat());
    }
    groups
}

fn kind_name(d: &Device) -> String {
    t(match d.kind {
        Kind::Gpu { .. } => "live.gpus",
        Kind::Disk { .. } => "home.drives",
        _ => return name(d, false),
    })
}

/// The rows under the chart. `minute` — how many readings a minute has.
fn facts(p: &Part, minute: usize) -> Vec<(String, String)> {
    let row = |key: &str, value: String| (t(key), value);
    match &p.device.kind {
        Kind::Cpu { threads, .. } => {
            let last: Vec<f64> = p.history.values().collect();
            let peak = last.iter().rev().take(minute).copied().fold(0.0, f64::max);
            vec![
                row("live.peak", percent(peak)),
                row("live.average", p.history.average(minute).map_or_else(|| "—".into(), percent)),
                row("live.threads", threads.to_string()),
            ]
        }
        Kind::Ram { total, modules } => {
            let used = *total as f64 * p.history.last().unwrap_or(0.0) / 100.0;
            let of = tv("home.ram.of", &[("used", &bytes(used as u64)), ("total", &bytes(*total))]);
            let mut rows = vec![row("live.used", of)];
            if modules.count > 0 {
                rows.push(row("live.modules", modules.count.to_string()));
            }
            if !modules.kind.is_empty() {
                rows.push(row("live.type", modules.kind.clone()));
            }
            if modules.speed > 0 {
                rows.push(row("live.speed", tv("live.mhz", &[("n", &modules.speed.to_string())])));
            }
            rows
        }
        Kind::Gpu { integrated: true, .. } => vec![row("live.where", t("live.in_cpu"))],
        Kind::Gpu { .. } => {
            let mut rows = Vec::new();
            if let Some(degrees) = p.temperature {
                rows.push(row("live.temperature", format!("{degrees:.0} °C")));
            }
            if let Some(rpm) = p.fan {
                let still = rpm == 0;
                let turns = if still { t("live.fans_still") } else { tv("live.rpm", &[("n", &rpm.to_string())]) };
                rows.push(row("live.fans", turns));
            }
            rows.push(row("live.average", p.history.average(minute).map_or_else(|| "—".into(), percent)));
            rows
        }
        Kind::Disk { bus, .. } => {
            let (free, total) = p.space;
            let mut rows =
                vec![row("live.free", tv("home.ram.of", &[("used", &bytes(free)), ("total", &bytes(total))]))];
            let kind = match bus {
                Bus::Nvme => "live.nvme",
                Bus::Ssd => "live.ssd",
                Bus::Hdd => "live.hdd",
                Bus::Unknown => return rows,
            };
            rows.push(row("live.type", t(kind)));
            rows
        }
        Kind::Battery => {
            let from = |plugged| t(if plugged { "live.mains" } else { "live.from_battery" });
            p.plugged.map(|plugged| row("live.power", from(plugged))).into_iter().collect()
        }
    }
}

/// The changes of "Tweaks" that belong to a device.
fn tweaks_of(d: &Device) -> &'static [&'static str] {
    match &d.kind {
        Kind::Cpu { .. } => &["power_plan", "game_mode", "menu_delay"],
        Kind::Ram { .. } => &["widgets", "svc_rare"],
        Kind::Gpu { integrated: false, .. } => &["gpu_scheduling", "windowed_opt", "game_dvr"],
        Kind::Disk { system: true, .. } => &["hibernation", "delivery_opt", "startup_delay"],
        _ => &[],
    }
}

fn model_name(d: &Device) -> String {
    match &d.kind {
        Kind::Cpu { name, .. } => name.clone(),
        Kind::Gpu { name, .. } => name.replace("(R)", "").replace("(TM)", ""),
        Kind::Disk { model, .. } => model.clone(),
        Kind::Ram { total, .. } => bytes(*total),
        Kind::Battery => String::new(),
    }
}

/// The cards and the details of the chosen device.
fn show_texts(window: &MainWindow) {
    colors::show(window);
    let live = window.global::<LiveHome>();
    with(|p| {
        // The chosen device has gone.
        if matches!(p.choice, Choice::Part(_)) && p.chosen().is_none() {
            p.choice = Choice::Nothing;
        }
        let chosen = p.chosen();
        let hot = p.hot.as_ref().and_then(|id| p.parts.iter().position(|part| part.device.id == *id));
        let groups = groups(&p.parts);
        let cards: Vec<LiveCard> = groups
            .iter()
            .map(|g| {
                let on = chosen.filter(|c| g.contains(c));
                let first = &p.parts[g[0]];
                let (name, value) = match g.len() {
                    1 => (title(&p.parts, g[0]), value(first)),
                    n => (kind_name(&first.device), tv("live.pieces", &[("n", &n.to_string())])),
                };
                LiveCard {
                    name: name.into(),
                    value: value.into(),
                    picture: p.thumbs.get(thumb(&first.device, p.laptop)).cloned().unwrap_or_default(),
                    device: on.unwrap_or(g[0]) as i32,
                    on: on.is_some(),
                    lit: hot.is_some_and(|h| g.contains(&h)),
                }
            })
            .collect();
        bind(&p.cards, cards, || live.get_cards(), |v| live.set_cards(v));
        live.set_hot(hot.is_some() || p.colors.hot.is_some());
        live.set_open(p.choice != Choice::Nothing);
        // Closed details keep what they showed: they are still sliding away.
        if p.choice != Choice::Nothing {
            live.set_state(p.choice == Choice::State);
        }
        let Some(c) = chosen else { return };
        let part = &p.parts[c];

        let group = groups.iter().find(|g| g.contains(&c)).filter(|g| g.len() > 1);
        let chip = |i: &usize| {
            let d = &p.parts[*i].device;
            let label = match &d.kind {
                Kind::Disk { letters, .. } => drive_letters(letters),
                _ => title(&p.parts, *i),
            };
            LiveChip { label: label.into(), device: *i as i32, on: *i == c }
        };
        let chips = group.map(|g| g.iter().map(chip).collect()).unwrap_or_default();
        bind(&p.chips, chips, || live.get_chips(), |v| live.set_chips(v));

        let is_disk = matches!(part.device.kind, Kind::Disk { .. });
        let last = part.history.last();
        live.set_title(title(&p.parts, c).into());
        live.set_value(last.map_or_else(|| "—".into(), if is_disk { speed } else { percent }).into());
        live.set_model(model_name(&part.device).into());
        let minute = (part.history.capacity() / 2).max(2);
        let rows =
            facts(part, minute).into_iter().map(|(label, value)| FactRow { label: label.into(), value: value.into() });
        bind(&p.facts, rows.collect(), || live.get_facts(), |v| live.set_facts(v));
        let own = tweaks_of(&part.device);
        let (pending, admin) = tweakpage::pending_of(own);
        live.set_pending(pending as i32);
        live.set_pending_admin(admin);
        let tweaks = tweakpage::rows_of(own);
        bind(&p.tweaks, tweaks, || live.get_tweaks(), |v| live.set_tweaks(v));
        let modelled = place(&p.parts.iter().map(|q| q.device.clone()).collect::<Vec<_>>(), p.laptop);
        live.set_unseen(is_disk && !modelled.iter().any(|i| i.stands_for(c)));
    });
    tweakpage::fill(window);
    draw_wave(&live);
}

/// The wave of the details' chart as it is at this moment.
fn draw_wave(live: &LiveHome) {
    let running = FRAMES.with(Timer::running);
    let (line, area) = with(|p| {
        let part = &p.parts[p.chosen()?];
        let dt = p.waved_at.replace(Instant::now()).map_or(1.0, |at| at.elapsed().as_secs_f64());
        let minute = (part.history.capacity() / 2).max(2);
        let mut values: Vec<f64> = part.history.values().collect();
        // Three more are on their way past the edges.
        values.drain(..values.len().saturating_sub(minute + 3));
        let top = if matches!(part.device.kind, Kind::Disk { .. }) {
            // A quiet disk draws a low line, not a mountain of its few kilobytes.
            let goal = values.iter().copied().fold(20e6, f64::max);
            p.top = if running { goal + (p.top - goal) * (-5.0 * dt).exp() } else { goal };
            p.top
        } else {
            100.0
        };
        let behind = p.wave_from.filter(|_| running).map_or(0.0, |at| chart::late(at, p.every));
        Some(chart::wave(&values, minute as f64, behind, top, CHART.0, CHART.1))
    })
    .unwrap_or_default();
    live.set_chart_line(line.into());
    live.set_chart_area(area.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livepc::tests::pc;
    use opti_core::i18n;
    use opti_core::system::history::History;

    fn parts(kit: &str) -> Vec<Part> {
        let part = |device| Part {
            device,
            history: History::new(4),
            temperature: Some(40.0),
            fan: None,
            space: (1 << 30, 4 << 30),
            plugged: Some(false),
            at: None,
        };
        pc(kit).0.into_iter().map(part).collect()
    }

    #[test]
    fn many_disks_share_a_card() {
        assert_eq!(groups(&parts("my")).len(), 5);
        assert_eq!(groups(&parts("disks")), [vec![0], vec![1], vec![2], vec![3, 4, 5, 6, 7]]);
        assert_eq!(groups(&parts("note")).len(), 6);
    }

    #[test]
    fn the_same_cards_are_numbered() {
        let mut two = parts("gpus");
        let gpus: Vec<usize> =
            (0..two.len()).filter(|i| matches!(two[*i].device.kind, Kind::Gpu { .. })).take(2).collect();
        for i in &gpus {
            two[*i].device.kind = Kind::Gpu { name: "NVIDIA GeForce RTX 4090".into(), integrated: false };
        }
        let [a, b] = [0, 1].map(|n| title(&two, gpus[n]));
        assert!(a.ends_with(" (1)") && b.ends_with(" (2)"), "{a}, {b}");
        for i in &gpus {
            two[*i].device.kind = Kind::Gpu { name: String::new(), integrated: false };
        }
        assert_eq!(title(&two, gpus[0]), format!("{} (1)", t("home.gpu")));
        assert_eq!(title(&two, 0), t("home.cpu"));
    }

    #[test]
    fn every_device_has_its_texts_and_known_tweaks() {
        for kit in ["my", "gpus", "disks", "igpu", "note", "note2"] {
            for p in parts(kit) {
                assert!(!name(&p.device, true).starts_with("live."));
                for (label, value) in facts(&p, 2) {
                    assert!(
                        !label.contains("live.") && !value.contains("live.") && !value.is_empty(),
                        "{label}: {value}"
                    );
                }
                for id in tweaks_of(&p.device) {
                    assert!(opti_core::tweaks::catalog::tweak(id).is_some(), "{id}");
                }
            }
        }
        assert_ne!(i18n::t("live.battery"), "live.battery");
    }
}
