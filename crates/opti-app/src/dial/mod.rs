//! The top of "Games and scenes": a knob chooses the scene, and three icons, the sound, the power plan and
//! the programs of the scene, fill with its colour (`ui/dial.slint`). Which scene is on and what it does
//! comes from `playpage`; the knob asks it for another.

mod art;
mod liquid;

use crate::livepc::layers::Sprite;
use crate::models::bind;
use crate::{playpage, ui, Dial, DialMark, DialOut, DialPlace, LivePatch, MainWindow, Theme};
use art::{Art, Paints, Place, Raws, PIECES, UNDER};
use liquid::{Liquid, Rgb};
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something flows or turns: a frame for each one of the monitor (`drawn`), the timer only keeps it going.
const FRAME: Duration = Duration::from_micros(16_666);
/// Only the surface stirs, or the user works in another window.
const QUIET: Duration = Duration::from_micros(33_333);
/// Nobody sees the window: only a look whether that has changed.
const ASLEEP: Duration = Duration::from_millis(500);
/// Wheel and arrow keys may go past scenes on the way: only the one they stop at is turned on. Seconds.
const WHEEL_WAIT: f32 = 0.32;
const KEY_WAIT: f32 = 0.28;
/// So do clicks this soon after a switch; the first one works at once.
const AGAIN: Duration = Duration::from_millis(700);

/// A scene as the knob shows it.
#[derive(Clone, PartialEq)]
pub struct Mark {
    pub id: String,
    pub name: String,
}

/// What a card says: what it is now, a line about it and what its button does (empty — no button).
#[derive(Clone, PartialEq, Default)]
pub struct Out {
    pub title: String,
    pub detail: String,
    pub action: String,
}

pub struct State {
    pub scenes: Vec<Mark>,
    pub off: String,
    pub on: Option<usize>,
    /// How full the vessels are.
    pub wants: [f32; 3],
    pub outs: [Out; 3],
}

#[derive(Default)]
struct Page {
    liquid: Liquid,
    /// The page has just been opened: the liquid is already where it belongs.
    fresh: bool,
    art: Option<Art>,
    raws: Option<Arc<Raws>>,
    size: [f32; 2],
    scale: f32,
    busy: bool,
    again: bool,
    ids: Vec<String>,
    outs: [Out; 3],
    /// What the cards say: an old text stays until the new liquid starts to rise.
    shown: Rc<VecModel<DialOut>>,
    marks: Rc<VecModel<DialMark>>,
    names: Vec<String>,
    under: Rc<VecModel<LivePatch>>,
    over: Rc<VecModel<LivePatch>>,
    buffers: [[Reused; 2]; PIECES],
    /// What each picture was drawn for, to leave alone those that have not changed.
    drawn: [Option<Key>; PIECES],
    last: Option<Instant>,
    /// When the last scene was turned on or off from here.
    asked: Option<Instant>,
    /// Where the hand took the knob, the difference to its value then, whether it has moved since.
    grip: Option<([f32; 2], f32, bool)>,
}

/// Anything a picture depends on; bubbles and waves depend on the time.
#[derive(Clone, PartialEq)]
enum Key {
    Still,
    At(f32),
    Time(f32),
}

#[derive(Default)]
struct Reused(Option<SharedPixelBuffer<Rgba8Pixel>>);

impl Reused {
    fn fill(&mut self, px: &[[u8; 4]], [w, h]: [i32; 2]) -> Image {
        let (w, h) = (w as u32, h as u32);
        let buffer = self.0.take().filter(|b| [b.width(), b.height()] == [w, h]);
        let mut buffer = buffer.unwrap_or_else(|| SharedPixelBuffer::new(w, h));
        buffer.make_mut_bytes().copy_from_slice(px.as_flattened());
        self.0 = Some(buffer.clone());
        Image::from_rgba8_premultiplied(buffer)
    }
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page { fresh: true, ..Page::default() });
    static FRAMES: Timer = Timer::default();
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with_borrow_mut(f)
}

/// The colour of a scene's liquid; it is the same in every eye, so a scene is known by it.
fn color(id: &str) -> Rgb {
    match id {
        "game" => [0x2b, 0x86, 0xf5],
        "work" => [0x12, 0xa8, 0x8f],
        "movie" => [0xf5, 0x82, 0x2e],
        _ => [0x86, 0x63, 0xf0],
    }
}

pub fn connect(window: &MainWindow) {
    let dial = window.global::<Dial>();
    dial.on_resized(resized);
    dial.on_pick(|n| choose(n.max(0) as usize, 0.0));
    dial.on_step(|by| turn(by, KEY_WAIT));
    dial.on_scroll(|by| turn(by, WHEEL_WAIT));
    dial.on_press(|x, y| {
        with(|p| {
            let Some(art) = &p.art else { return };
            let off = p.liquid.at - art.place.value([x, y], p.ids.len() + 1);
            // Taken by the mark it goes with the hand, taken elsewhere it comes to the hand.
            p.grip = Some(([x, y], if off.abs() > 0.45 { 0.0 } else { off }, false));
        });
    });
    dial.on_drag(|x, y| {
        let moved = with(|p| {
            let (Some(art), Some((from, off, moved))) = (&p.art, &mut p.grip) else { return false };
            *moved |= (x - from[0]).hypot(y - from[1]) > 5.0;
            if *moved {
                let last = p.ids.len();
                p.liquid.drag(art.place.value([x, y], last + 1) + *off, last);
            }
            *moved
        });
        if moved {
            show();
            run();
        }
    });
    dial.on_release(|| {
        let goal = with(|p| {
            let (at, _, moved) = p.grip.take()?;
            p.liquid.held = false;
            // A click without a move: the knob turns to it.
            let value = |p: &Page| p.art.as_ref().map(|a| a.place.value(at, p.ids.len() + 1));
            if moved { Some(p.liquid.goal as f32) } else { value(p) }.map(|v| v.round().max(0.0) as usize)
        });
        if let Some(goal) = goal {
            choose(goal, 0.0);
        }
    });
}

fn turn(by: i32, wait: f32) {
    let goal = with(|p| p.liquid.goal as i32 + by);
    choose(goal.max(0) as usize, wait);
}

/// Turns the knob to a place and, once the hand has stopped, that scene on (0 — none).
fn choose(goal: usize, wait: f32) {
    let motion = ui::motion_on();
    let goal = with(|p| {
        let goal = goal.min(p.ids.len());
        let soon = p.asked.is_some_and(|at| at.elapsed() < AGAIN);
        p.liquid.aim(goal, if soon { wait.max(KEY_WAIT) } else { wait });
        if !motion {
            p.liquid.settle();
        }
        goal
    });
    show();
    if motion {
        run();
    } else {
        ask(goal);
        frame();
    }
}

fn ask(goal: usize) {
    let id = with(|p| {
        p.asked = Some(Instant::now());
        goal.checked_sub(1).and_then(|n| p.ids.get(n).cloned())
    });
    playpage::choose(id);
}

/// What is on now, from `playpage`.
pub fn fill(state: State) {
    let count = state.scenes.len();
    let changed = with(|p| {
        p.names = std::iter::once(state.off).chain(state.scenes.iter().map(|s| s.name.clone())).collect();
        p.ids = state.scenes.into_iter().map(|s| s.id).collect();
        p.outs = state.outs;
        p.liquid.set(state.on.map(|n| (n, color(&p.ids[n]))), state.wants);
        if std::mem::take(&mut p.fresh) || !ui::motion_on() {
            p.liquid.settle();
        }
        p.art.as_ref().is_some_and(|a| a.marks() != count + 1)
    });
    if changed {
        make();
    }
    show();
    frame();
    run();
}

/// The names around the knob and the words of the cards.
fn show() {
    let Some(window) = ui::window() else { return };
    let dial = window.global::<Dial>();
    with(|p| {
        let place = p.art.as_ref().map_or_else(|| Place::of(p.size[0].max(1.0), p.size[1].max(1.0)), |a| a.place);
        let count = p.names.len();
        let marks = p.names.iter().enumerate().map(|(n, name)| {
            let [x, y] = place.mark(n, count);
            let id = n.checked_sub(1).map_or("", |n| p.ids[n].as_str());
            DialMark { id: id.into(), name: name.into(), x, y, w: place.mark_room(n, count) }
        });
        bind(&p.marks, marks.collect(), || dial.get_marks(), |v| dial.set_marks(v));
        let near = p.liquid.at.round().clamp(0.0, count.saturating_sub(1) as f32) as i32;
        dial.set_near(near);
        dial.set_value(p.names.get(p.liquid.goal).map(SharedString::from).unwrap_or_default());
        dial.set_goal(p.liquid.goal as i32);
        dial.set_last(count.saturating_sub(1) as i32);
        // A card says the new thing once its icon begins to fill.
        let outs = p.outs.iter().zip(&p.liquid.vessels).enumerate().map(|(n, (out, v))| {
            match p.shown.row_data(n).filter(|_| !v.done()) {
                Some(old) => old,
                None => {
                    DialOut { title: (&out.title).into(), detail: (&out.detail).into(), action: (&out.action).into() }
                }
            }
        });
        bind(&p.shown, outs.collect(), || dial.get_outs(), |v| dial.set_outs(v));
        let [knob_x, knob_y] = place.knob;
        let place = DialPlace {
            knob_x,
            knob_y,
            reach: place.half() * 1.25,
            cards: place.cards,
            card_w: place.card_w,
            card_h: place.card_h,
            card_step: place.card_step,
            text: place.vessel_x + place.vessel - place.cards + 22.0,
        };
        if dial.get_place() != place {
            dial.set_place(place);
        }
    });
}

fn resized(w: f32, h: f32) {
    let Some(window) = ui::window() else { return };
    let scale = window.window().scale_factor();
    if w < 200.0 || h < 100.0 || with(|p| p.size == [w, h] && p.scale == scale && (p.art.is_some() || p.busy)) {
        return;
    }
    with(|p| (p.size, p.scale) = ([w, h], scale));
    make();
    if with(|p| p.art.is_none()) {
        show();
    }
}

/// Another eye or mode: the glass has other colours.
pub fn follow() {
    if with(|p| p.art.is_some()) {
        make();
    }
}

/// Makes the pictures for the size of now in the background; the old ones stay until then.
fn make() {
    let Some(window) = ui::window() else { return };
    let text = window.global::<Theme>().get_bg_text();
    let paints = Paints { dark: !ui::light_theme(), text: [text.red(), text.green(), text.blue()] };
    let Some((raws, place, scale, marks)) = with(|p| {
        if p.size[0] == 0.0 || p.ids.is_empty() {
            return None;
        }
        if p.busy {
            p.again = true;
            return None;
        }
        p.busy = true;
        Some((p.raws.clone(), Place::of(p.size[0], p.size[1]), p.scale, p.ids.len() + 1))
    }) else {
        return;
    };
    let work = move || {
        let raws = raws.or_else(|| Raws::load().map(Arc::new));
        let art = raws.as_ref().map(|raws| Art::new(raws, place, scale, marks, &paints));
        let _ = slint::invoke_from_event_loop(move || {
            let again = with(|p| {
                p.busy = false;
                std::mem::take(&mut p.again)
            });
            if ui::shown("play") {
                if let Some(art) = art {
                    made(art, raws);
                }
                if again {
                    make();
                }
            }
        });
    };
    if std::thread::Builder::new().name("opti-dial".into()).spawn(work).is_err() {
        with(|p| p.busy = false);
    }
}

fn made(art: Art, raws: Option<Arc<Raws>>) {
    let Some(window) = ui::window() else { return };
    let dial = window.global::<Dial>();
    let still = |s: &Sprite| {
        let source = Reused::default().fill(&s.px, [s.w, s.h]);
        LivePatch { source, x: s.x, y: s.y, w: s.w, h: s.h }
    };
    let still: Vec<LivePatch> = art.still.iter().map(still).collect();
    with(|p| {
        (p.art, p.raws) = (Some(art), raws);
        p.drawn = Default::default();
    });
    dial.set_still(Rc::new(VecModel::from(still)).into());
    show();
    frame();
    run();
}

/// The page is left or the window is gone: the pictures are made anew next time.
pub fn forget() {
    FRAMES.with(Timer::stop);
    // The hand has just let the knob go: what it stopped at still counts.
    if let Some(goal) = with(|p| p.liquid.hurry()) {
        ask(goal);
    }
    with(|p| {
        let (busy, liquid) = (p.busy, std::mem::take(&mut p.liquid));
        *p = Page { busy, liquid, fresh: true, ..Page::default() };
        p.liquid.held = false;
    });
    if let Some(window) = ui::window() {
        let dial = window.global::<Dial>();
        dial.set_still(Default::default());
        dial.set_under(Default::default());
        dial.set_over(Default::default());
    }
}

fn run() {
    let needed = with(|p| p.art.is_some() && (p.liquid.moving() || p.liquid.wet()));
    if !needed || !ui::shown("play") || !ui::motion_on() {
        FRAMES.with(Timer::stop);
        return;
    }
    FRAMES.with(|t| {
        if !t.running() || t.interval() > FRAME {
            if !t.running() {
                // The first frame comes at once, not after a tick that only starts the clock.
                with(|p| p.last = Some(Instant::now()));
                let _ = slint::invoke_from_event_loop(frame);
            }
            t.start(TimerMode::Repeated, FRAME, tick);
        }
    });
}

fn tick() {
    let Some(window) = ui::window().filter(|_| ui::shown("play")) else {
        FRAMES.with(Timer::stop);
        return;
    };
    let seen = ui::in_sight(&window);
    let (moving, wet) = with(|p| (p.liquid.moving(), p.liquid.wet()));
    // While something moves `drawn` leads; the timer only makes sure it goes on.
    if seen && with(|p| !moving || p.last.is_none_or(|last| last.elapsed() >= FRAME)) {
        frame();
    } else if !seen {
        // The switch itself does not wait for the window to be seen.
        advance(ASLEEP.as_secs_f32());
        with(|p| p.last = None);
    }
    let every = match (seen, moving) {
        (false, _) => ASLEEP,
        (true, true) if ui::focused() => FRAME,
        _ => QUIET,
    };
    FRAMES.with(|t| {
        if !moving && !wet {
            t.stop();
        } else if t.interval() != every {
            t.set_interval(every);
        }
    });
}

/// The window is drawing a frame: while something moves the next one begins right after it.
pub fn drawn() {
    if FRAMES.with(Timer::running) && with(|p| p.liquid.moving()) && ui::focused() {
        let _ = slint::invoke_from_event_loop(frame);
    }
}

/// Moves everything on; the scene the hand has stopped at is turned on.
fn advance(dt: f32) {
    let goal = with(|p| {
        // The spring and the flow are steady only in short steps.
        let steps = (dt / 0.017).ceil().max(1.0);
        let mut fired = false;
        for _ in 0..steps as usize {
            fired |= p.liquid.step(dt / steps);
        }
        fired.then_some(p.liquid.goal)
    });
    if let Some(goal) = goal {
        ask(goal);
    }
}

fn frame() {
    let Some(window) = ui::window() else { return };
    if ui::motion_on() {
        let dt = with(|p| {
            let now = Instant::now();
            p.last.replace(now).map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.1))
        });
        if dt > 0.0 {
            advance(dt);
            show();
        }
    }
    with(|p| p.draw(&window.global()));
}

impl Page {
    fn key(&self, n: usize) -> Key {
        let l = &self.liquid;
        let timed = |on: bool| if on { Key::Time(l.clock) } else { Key::Still };
        match n {
            0..=2 => timed(!l.vessels[n].layers.is_empty()),
            3 => timed(l.at > 0.0),
            _ => Key::At(l.at),
        }
    }

    fn draw(&mut self, dial: &Dial) {
        let colors: Vec<Rgb> = self.ids.iter().map(|id| color(id)).collect();
        let keys: [Key; PIECES] = std::array::from_fn(|n| self.key(n));
        let Some(art) = &mut self.art else { return };
        // On the way between two marks the light is between their colours.
        let at = (self.liquid.at - 1.0).clamp(0.0, colors.len().saturating_sub(1) as f32);
        let (a, b) = (at as usize, (at as usize + 1).min(colors.len().saturating_sub(1)));
        let lamp = colors.get(a).map_or([255; 3], |c| art::mix(*c, colors[b], at.fract()));
        for (n, key) in keys.into_iter().enumerate() {
            if self.drawn[n].as_ref() == Some(&key) {
                continue;
            }
            self.drawn[n] = Some(key);
            let piece = art.draw(n, &self.liquid, lamp);
            let [x, y, w, h] = piece.area;
            self.buffers[n].swap(0, 1);
            let patch = LivePatch { source: self.buffers[n][0].fill(&piece.px, [w, h]), x, y, w, h };
            let (model, row) = if n < UNDER { (&self.under, n) } else { (&self.over, n - UNDER) };
            if row < model.row_count() {
                model.set_row_data(row, patch);
            } else {
                model.push(patch);
            }
        }
        if dial.get_under().row_count() != self.under.row_count() {
            dial.set_under(self.under.clone().into());
            dial.set_over(self.over.clone().into());
        }
    }
}
