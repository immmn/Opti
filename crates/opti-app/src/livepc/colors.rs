//! Choosing the colours of the PC on the live Home: the panel with the eyes and the window of one part,
//! which a click on the part itself opens.

use super::dye::{blend, encoded, Dyes, Lin};
use super::page::{self, with, Page};
use crate::models::bind;
use crate::{ui, ColorDot, ColorKnob, ColorPart, LiveColors, MainWindow};
use opti_core::i18n::t;
use opti_core::pclook::{of_eye, Paint, PcLook, Rgb, AURORA, BLACK, BOARD, BODIES, LIGHTS, PARTS, RAM};
use opti_core::settings::EYES;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// Changes come one after another while a knob is dragged: the file is written once they stop.
const SAVE_AFTER: Duration = Duration::from_millis(400);
/// Logical pixels: the samples in the panel and in the part's window, the field.
const SAMPLE: f32 = 24.0;
const DOT: f32 = 28.0;
const FIELD: [f32; 2] = [246.0, 84.0];
/// The strength of the colours on the field and how dark its lowest row is: for the light, for the body.
const STRONG: [f32; 2] = [0.95, 0.55];
const LOWEST: [f32; 2] = [0.3, 0.05];
/// A press of an arrow key moves a knob by this share of the field.
const NUDGE: f32 = 0.015;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Sample {
    Light([Rgb; 2]),
    Off,
    Body(Rgb),
    /// The memory as rendered.
    Pied,
    Field(bool),
}

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    /// The part whose window is open, and the one under the cursor.
    pub part: Option<usize>,
    pub hot: Option<usize>,
    /// The window shows the body, not the light.
    body: bool,
    /// The light has two colours; `slot` — the one being chosen; where the knobs stand on the field, 0–1.
    two: bool,
    slot: usize,
    at: [[f32; 2]; 2],
    typing: bool,
    /// Only while the panel is open: they take as much memory as the model.
    pub dyes: Option<Dyes>,
    /// The model has not got the last change yet; the settings file has not.
    pub stale: bool,
    unsaved: bool,
    samples: HashMap<(Sample, u32), Image>,
    parts: Rc<VecModel<ColorPart>>,
    dots: Rc<VecModel<ColorDot>>,
    knobs: Rc<VecModel<ColorKnob>>,
}

thread_local! {
    static SAVE: Timer = Timer::default();
}

pub fn connect(window: &MainWindow) {
    let colors = window.global::<LiveColors>();
    colors.on_toggle(toggle);
    colors.on_reset(|| {
        let look = of_eye(&crate::state::app().settings().eye);
        change(|p| p.look = look);
        with(|p| (p.own, p.colors.unsaved) = (false, true));
        save();
        refresh();
    });
    colors.on_switch_all(|on| change(|p| p.look.0.iter_mut().for_each(|part| part.on = on)));
    colors.on_hover(|part| hover(usize::try_from(part).ok()));
    colors.on_edit(|part, body| {
        let part = usize::try_from(part).ok().filter(|i| *i < PARTS.len());
        let shown = with(|p| (p.colors.part, p.colors.body));
        edit(part.filter(|_| shown != (part, body)), body);
    });
    colors.on_reset_part(|| {
        let look = of_eye(&crate::state::app().settings().eye);
        let (part, body) = with(|p| (p.colors.part, p.colors.body));
        part.inspect(|i| change_part(|paint| reset_tab(paint, &look.0[*i], body)));
    });
    colors.on_reset_one(|part| {
        let look = of_eye(&crate::state::app().settings().eye);
        if let Some(i) = usize::try_from(part).ok().filter(|i| *i < PARTS.len()) {
            change(|p| {
                p.look.0[i] = look.0[i];
                if p.colors.part == Some(i) {
                    let [a, b] = p.look.0[i].light;
                    (p.colors.two, p.colors.slot) = (a != b, 0);
                }
            });
            place_knobs();
        }
    });
    colors.on_tab(|body| edit(with(|p| p.colors.part), body));
    colors.on_switch(|on| change_part(|paint| paint.on = on));
    colors.on_split(|two| {
        change_part(|paint| {
            let first = paint.light[0];
            let other = AURORA[usize::from(first != AURORA[1])];
            paint.light[1] = if two { other } else { first };
        });
        with(|p| p.colors.slot = usize::from(two));
        refresh();
    });
    colors.on_everywhere(|| {
        change(|p| {
            let Some(from) = p.colors.part.map(|i| p.look.0[i]) else { return };
            p.look.0.iter_mut().for_each(|part| (part.on, part.light) = (from.on, from.light));
        });
    });
    colors.on_pick_dot(|i| {
        let Ok(i) = usize::try_from(i) else { return };
        let body = with(|p| p.colors.body);
        if body {
            with(|p| p.colors.part).into_iter().for_each(|part| {
                let color = bodies(part).get(i).copied().flatten();
                change_part(|paint| paint.body = color);
            });
        } else if let Some((_, color)) = LIGHTS.get(i) {
            set_color(*color);
            place_knobs();
        }
    });
    colors.on_grab(|x, y| {
        with(|p| {
            let far = |i: usize| (p.colors.at[i][0] - x).abs();
            p.colors.slot = usize::from(p.colors.knobs() == 2 && far(1) < far(0));
        });
        move_knob(x, y);
    });
    colors.on_drag(move_knob);
    colors.on_nudge(|slot, dx, dy| {
        let [x, y] = with(|p| {
            p.colors.slot = usize::try_from(slot).unwrap_or(0).min(1);
            p.colors.at[p.colors.slot]
        });
        move_knob(x + dx * NUDGE, y + dy * NUDGE);
    });
    colors.on_code_edited(|text| {
        let color = Rgb::parse(&text);
        if let Some(color) = color {
            set_color(color);
            place_knobs();
        }
        // Typed as far as this, it is not a colour yet: it stays so while the readings come.
        with(|p| p.colors.typing = color.is_none());
        refresh();
    });
}

/// The colours a body can take at a click; `None` — as rendered.
fn bodies(part: usize) -> Vec<Option<Rgb>> {
    let mut all: Vec<_> = BODIES.iter().map(|(_, c)| Some(*c)).collect();
    if part == RAM {
        all.insert(0, None);
    } else {
        // Its own colour is the first of them already.
        all[0] = None;
    }
    all
}

impl Panel {
    fn knobs(&self) -> usize {
        1 + usize::from(self.two && !self.body)
    }

    fn sample(&mut self, what: Sample, size: f32, scale: f32) -> Image {
        let px = (size * scale).round() as u32;
        self.samples.entry((what, px)).or_insert_with(|| draw_sample(what, px, scale)).clone()
    }

    fn body_sample(part: usize, body: Option<Rgb>) -> Sample {
        match body {
            None if part == RAM => Sample::Pied,
            other => Sample::Body(other.unwrap_or(BLACK)),
        }
    }

    fn light_sample(paint: &Paint) -> Sample {
        if paint.on {
            Sample::Light(paint.light)
        } else {
            Sample::Off
        }
    }
}

/// Opens or closes the panel. The model is made anew: with the panel it has less room.
pub fn toggle(open: bool) {
    let changed = with(|p| {
        let changed = p.colors.open != open;
        if changed {
            (p.colors.open, p.colors.part, p.colors.hot) = (open, None, None);
            p.close_details();
            if !open {
                p.colors.dyes = None;
            }
        }
        changed
    });
    if changed {
        page::make();
        refresh();
    }
}

/// Opens the window of a part (`None` closes it).
fn edit(part: Option<usize>, body: bool) {
    with(|p| {
        let c = &mut p.colors;
        if part != c.part || body != c.body {
            c.slot = 0;
        }
        (c.part, c.body, c.typing) = (part, body, false);
        if let Some(i) = part {
            c.two = p.look.0[i].light[0] != p.look.0[i].light[1];
        }
    });
    place_knobs();
}

/// The part at a point of the model, and whether its light is there.
fn at(x: f32, y: f32) -> Option<(usize, bool)> {
    with(|p| p.rig.as_ref()?.hit_part((x * p.scale) as i32, (y * p.scale) as i32, p.colors.dyes.as_ref()?))
}

pub fn point(x: f32, y: f32) {
    hover(at(x, y).map(|(part, _)| part));
}

pub fn hover(part: Option<usize>) {
    if with(|p| p.colors.open && std::mem::replace(&mut p.colors.hot, part) != part) {
        refresh();
    }
}

/// A click on the model: on the light of a part — its light, elsewhere on it — its body.
pub fn press(x: f32, y: f32) {
    match at(x, y) {
        Some((part, light)) => edit(Some(part), !light),
        None => edit(None, with(|p| p.colors.body)),
    }
}

fn change(apply: impl FnOnce(&mut Page)) {
    let usual = of_eye(&crate::state::app().settings().eye);
    with(|p| {
        let before = p.look;
        apply(p);
        let changed = p.look != before;
        // Back to the colours of the eye: the PC follows it again.
        p.own = (p.own || changed) && p.look != usual;
        p.colors.typing = false;
        p.colors.stale |= changed;
        p.colors.unsaved |= changed;
    });
    if let Some(window) = crate::ui::window() {
        show_accent(&window);
    }
    if with(|p| p.colors.unsaved) {
        SAVE.with(|t| t.start(TimerMode::SingleShot, SAVE_AFTER, save));
    }
    refresh();
}

/// Only what the open tab changes: the body, or the light with its switch.
fn reset_tab(paint: &mut Paint, usual: &Paint, body: bool) {
    *paint = if body { Paint { body: usual.body, ..*paint } } else { Paint { body: paint.body, ..*usual } };
}

fn change_part(apply: impl FnOnce(&mut Paint)) {
    change(|p| {
        let Some(i) = p.colors.part else { return };
        apply(&mut p.look.0[i]);
        let [a, b] = p.look.0[i].light;
        p.colors.two = a != b;
    });
    place_knobs();
}

/// Writes the colours down, if they have changed.
pub fn save() {
    if with(|p| std::mem::take(&mut p.colors.unsaved)) {
        let look = with(|p| p.own.then_some(p.look));
        crate::state::app().update_settings(|s| s.pc_look = look);
    }
}

/// Gives the chosen colour of the open part a new value; a light that was off goes on.
fn set_color(color: Rgb) {
    change(|p| {
        let Some(i) = p.colors.part else { return };
        let (two, slot) = (p.colors.two, p.colors.slot);
        let paint = &mut p.look.0[i];
        if p.colors.body {
            paint.body = Some(color);
        } else {
            paint.on = true;
            paint.light[slot] = color;
            if !two {
                paint.light = [color; 2];
            }
        }
    });
}

fn move_knob(x: f32, y: f32) {
    let spot = [x, y].map(|v| v.clamp(0.0, 1.0));
    let body = with(|p| {
        p.colors.at[p.colors.slot] = spot;
        p.colors.body
    });
    set_color(on_field(body, spot));
}

/// Puts the knobs where the colours of the open part are.
fn place_knobs() {
    with(|p| {
        let Some(i) = p.colors.part else { return };
        let body = p.colors.body;
        let paint = p.look.0[i];
        let shown = if body { [paint.body.unwrap_or(BLACK); 2] } else { paint.light };
        p.colors.at = shown.map(|c| spot(body, c));
    });
    refresh();
}

/// The colour at a place of the field: hues from left to right, from white down through the pure colour.
fn on_field(body: bool, [x, y]: [f32; 2]) -> Rgb {
    let (strong, lowest) = (STRONG[usize::from(body)], LOWEST[usize::from(body)]);
    let light = if y <= 0.5 { 1.0 - y } else { 0.5 - (y - 0.5) * 2.0 * (0.5 - lowest) };
    let a = strong * light.min(1.0 - light);
    let channel = |n: f32| {
        let k = (n + x * 11.996) % 12.0;
        ((light - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Rgb([channel(0.0), channel(8.0), channel(4.0)])
}

fn spot(body: bool, color: Rgb) -> [f32; 2] {
    let [r, g, b] = color.0.map(|v| f32::from(v) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (light, span) = ((most + least) / 2.0, most - least);
    let hue = match () {
        () if span == 0.0 => 0.0,
        () if most == r => (g - b) / span,
        () if most == g => 2.0 + (b - r) / span,
        () => 4.0 + (r - g) / span,
    };
    let lowest = LOWEST[usize::from(body)];
    let y = if light >= 0.5 { 1.0 - light } else { 0.5 + (0.5 - light) / (0.5 - lowest) * 0.5 };
    [(hue / 6.0).rem_euclid(1.0), y.min(1.0)]
}

/// Shows the panel as it is now and lets the model know.
fn refresh() {
    if let Some(window) = ui::window() {
        show(&window);
        page::aim();
    }
}

fn text(prefix: &str, id: &str) -> slint::SharedString {
    t(&format!("colors.{prefix}.{id}")).into()
}

pub fn show(window: &MainWindow) {
    let live = window.global::<LiveColors>();
    let scale = window.window().scale_factor();
    let eye = window.global::<crate::Appearance>().get_eye();
    with(|p| {
        live.set_can(p.rig.is_some());
        live.set_open(p.colors.open);
        if !p.colors.open {
            // It keeps what it showed: it is still sliding away.
            live.set_part(-1);
            return;
        }
        // The case of a notebook goes with its board.
        let part_name = |i: usize| text("part", if p.laptop && i == BOARD { "case" } else { PARTS[i] });
        let (look, c) = (p.look, &mut p.colors);
        live.set_changed(p.own);
        live.set_lit(look.0.iter().any(|part| part.on));
        let usual = of_eye(&eye);
        let rows = (0..PARTS.len()).map(|i| ColorPart {
            name: part_name(i),
            light: c.sample(Panel::light_sample(&look.0[i]), SAMPLE, scale),
            body: c.sample(Panel::body_sample(i, look.0[i].body), SAMPLE, scale),
            changed: look.0[i] != usual.0[i],
        });
        let rows = rows.collect();
        bind(&c.parts, rows, || live.get_parts(), |v| live.set_parts(v));

        live.set_part(c.part.map_or(-1, |i| i as i32));
        let Some(i) = c.part else { return };
        let paint = look.0[i];
        live.set_title(part_name(i));
        let mut back = paint;
        reset_tab(&mut back, &usual.0[i], c.body);
        live.set_part_changed(paint != back);
        live.set_body(c.body);
        live.set_on(paint.on);
        live.set_two(c.two);
        live.set_field(c.sample(Sample::Field(c.body), FIELD[0], scale));
        let now = if c.body { paint.body.unwrap_or(BLACK) } else { paint.light[c.slot] };
        let dots: Vec<ColorDot> = if c.body {
            let names = bodies(i).into_iter().map(|color| {
                let id = BODIES.iter().find(|(_, c)| Some(*c) == color).map_or("black", |(id, _)| id);
                let name = if color.is_none() && i == RAM { text("name", "pied") } else { text("name", id) };
                (name, Panel::body_sample(i, color), color == paint.body)
            });
            names.collect::<Vec<_>>()
        } else {
            let one =
                |(id, color): &(&str, Rgb)| (text("name", id), Sample::Light([*color; 2]), paint.on && *color == now);
            LIGHTS.iter().map(one).collect()
        }
        .into_iter()
        .map(|(name, sample, on)| ColorDot { name, picture: c.sample(sample, DOT, scale), on })
        .collect();
        bind(&c.dots, dots, || live.get_dots(), |v| live.set_dots(v));
        let knobs = (0..c.knobs()).map(|n| {
            let color = if c.body { now } else { paint.light[n] };
            let [r, g, b] = color.0;
            ColorKnob {
                x: c.at[n][0],
                y: c.at[n][1],
                color: slint::Color::from_rgb_u8(r, g, b),
                dark: 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) < 128_000,
            }
        });
        bind(&c.knobs, knobs.collect(), || live.get_knobs(), |v| live.set_knobs(v));
        live.set_code_bad(c.typing);
        if !c.typing && Rgb::parse(&live.get_code()) != Some(now) {
            live.set_code(now.to_string().into());
        }
    });
}

/// The look to start with, and whether the user has chosen it: until then it is that of the eye.
pub fn saved() -> (PcLook, bool) {
    let app = crate::state::app();
    let settings = app.settings();
    chosen(settings.pc_look).map_or_else(|| (of_eye(&settings.eye), false), |look| (look, true))
}

/// The saved look, unless it is only that of an eye: nobody picks all of it by hand.
fn chosen(look: Option<PcLook>) -> Option<PcLook> {
    look.filter(|look| EYES.iter().all(|eye| of_eye(eye) != *look))
}

/// The colour of the switches and marks: that of the set, or of the light the user has chosen for a part (the
/// largest one first).
pub fn accent(dark: bool) -> slint::Color {
    let usual = of_eye(&crate::state::app().settings().eye);
    super::page::own_look().and_then(|look| own_light(&look, &usual)).map_or_else(
        || crate::backdrop::accent(dark),
        |[a, b]| {
            let [r, g, b] = readable(blend(a, b, 0.5), dark).map(|v| encoded(v).round() as u8);
            slint::Color::from_rgb_u8(r, g, b)
        },
    )
}

fn own_light(look: &PcLook, usual: &PcLook) -> Option<[Rgb; 2]> {
    look.0.iter().zip(&usual.0).find(|(own, usual)| own.on && own.light != usual.light).map(|(own, _)| own.light)
}

fn luminance([r, g, b]: Lin) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Dark enough to be seen on the light cards, light enough on the dark ones; the hue stays.
fn readable(color: Lin, dark: bool) -> Lin {
    let y = luminance(color);
    if dark && y < 0.35 {
        let t = (0.35 - y) / (1.0 - y);
        color.map(|v| v + (1.0 - v) * t)
    } else if !dark && y > 0.17 {
        color.map(|v| v * 0.17 / y)
    } else {
        color
    }
}

/// Gives the window the colour of this moment.
pub fn show_accent(window: &crate::MainWindow) {
    let accent = accent(!crate::ui::light_theme());
    window.global::<crate::Theme>().set_accent(accent);
    window.global::<crate::LiveHome>().set_accent(accent);
    window.global::<LiveColors>().set_accent(accent);
}

fn draw_sample(what: Sample, px: u32, scale: f32) -> Image {
    let (w, h) = match what {
        Sample::Field(_) => (px, (FIELD[1] * scale).round() as u32),
        _ => (px, px),
    };
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let (fw, fh) = (w as f32, h as f32);
    let radius = match what {
        Sample::Field(_) => 14.0 * scale,
        Sample::Body(_) | Sample::Pied => fw * 0.28,
        _ => fw / 2.0,
    };
    let bytes = |c: Lin| c.map(encoded);
    let color = |x: f32, y: f32| -> [f32; 3] {
        let (u, v) = (x / fw, y / fh);
        match what {
            Sample::Field(body) => on_field(body, [u, v]).0.map(f32::from),
            Sample::Light([a, b]) if a == b => a.0.map(f32::from),
            Sample::Light([a, b]) => bytes(blend(a, b, (u * 0.87 + v * 0.5) / 1.37)),
            Sample::Body(c) => c.0.map(f32::from),
            Sample::Pied => {
                let k = (u + v - 1.0) * fw / 1.4 + 0.5;
                let (light, dark) = ([223.0, 228.0, 236.0], BLACK.0.map(f32::from));
                [0, 1, 2].map(|i| light[i] + (dark[i] - light[i]) * k.clamp(0.0, 1.0))
            }
            Sample::Off => {
                // A crossed-out lamp.
                let far = ((u + v - 1.0) * fw / 1.414).abs() - 0.9 * scale;
                let k = (0.5 - far).clamp(0.0, 1.0);
                [0, 1, 2].map(|i| [214.0, 220.0, 229.0][i] * (1.0 - k) + [92.0, 104.0, 120.0][i] * k)
            }
        }
    };
    for (i, out) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        // The distance to the edge of a rounded rectangle, negative inside.
        let (dx, dy) = ((x - fw / 2.0).abs() - fw / 2.0 + radius, (y - fh / 2.0).abs() - fh / 2.0 + radius);
        let edge = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
        let alpha = (0.5 - edge).clamp(0.0, 1.0);
        // A thin line keeps a light sample apart from the light panel.
        let line = (edge + scale + 0.5).clamp(0.0, 1.0) * 0.35;
        let c = color(x, y);
        let [r, g, b] = [0, 1, 2].map(|i| ((c[i] + ([15.0, 38.0, 63.0][i] - c[i]) * line) * alpha).round() as u8);
        *out = Rgba8Pixel { r, g, b, a: (alpha * 255.0).round() as u8 };
    }
    Image::from_rgba8_premultiplied(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::pclook::WHITE;

    #[test]
    fn a_knob_stands_where_its_colour_is() {
        for body in [false, true] {
            for (x, y) in [(0.1, 0.2), (0.5, 0.5), (0.9, 0.45), (0.33, 0.7), (0.7, 0.95)] {
                let [a, b] = spot(body, on_field(body, [x, y]));
                assert!((a - x).abs() < 0.02 && (b - y).abs() < 0.02, "{body} {x} {y}: {a} {b}");
            }
        }
        // Colours that the field does not have stay on it all the same.
        for color in [BLACK, WHITE, Rgb([0; 3]), Rgb([255; 3])] {
            assert!(spot(false, color).iter().all(|v| (0.0..=1.0).contains(v)), "{color}");
        }
    }

    #[test]
    fn a_body_as_rendered_is_among_those_to_pick() {
        for part in 0..PARTS.len() {
            assert_eq!(bodies(part).iter().filter(|c| c.is_none()).count(), 1);
        }
        assert_eq!((bodies(RAM).len(), bodies(0).len()), (5, 4));
    }

    #[test]
    fn the_colours_of_an_eye_are_not_the_users_own() {
        assert!(EYES.iter().all(|eye| chosen(Some(of_eye(eye))).is_none()) && chosen(None).is_none());
        let mut own = of_eye("flower");
        own.0[RAM].on = false;
        assert_eq!(chosen(Some(own)), Some(own));
    }

    #[test]
    fn the_accent_follows_a_light_of_the_users_own_and_stays_readable() {
        let usual = of_eye("flower");
        assert_eq!(own_light(&usual, &usual), None);
        let mut own = usual;
        own.0[RAM].light = [WHITE; 2];
        own.0[RAM].on = false;
        assert_eq!(own_light(&own, &usual), None, "a light that is off gives no colour");
        own.0[RAM].on = true;
        assert_eq!(own_light(&own, &usual), Some([WHITE; 2]));
        own.0[0].light = [BLACK; 2];
        assert_eq!(own_light(&own, &usual), Some([BLACK; 2]), "the cooling comes first");
        for (_, color) in LIGHTS {
            let c = blend(color, color, 0.5);
            assert!(1.05 / (luminance(readable(c, false)) + 0.05) >= 4.5);
            assert!(luminance(readable(c, true)) >= 0.349);
        }
    }

    #[test]
    fn a_tab_resets_only_its_own_colours() {
        let usual = of_eye("tide").0[0];
        let own = Paint { on: false, light: [WHITE; 2], body: Some(WHITE) };
        let (mut light, mut body) = (own, own);
        reset_tab(&mut light, &usual, false);
        reset_tab(&mut body, &usual, true);
        assert_eq!(light, Paint { body: own.body, ..usual });
        assert_eq!(body, Paint { body: usual.body, ..own });
    }

    #[test]
    fn every_name_has_a_text() {
        let ids = LIGHTS.iter().chain(&BODIES).map(|(id, _)| ("name", *id));
        let ids = ids.chain(PARTS.map(|id| ("part", id)));
        for (prefix, id) in ids.chain([("name", "pied"), ("part", "case")]) {
            assert!(!text(prefix, id).starts_with("colors."), "{prefix}.{id}");
        }
    }
}
