//! Windows on the page "Optimization": a window with a lamp for every optimization, in the plane of the
//! PC's far side.

use super::layers::Sprite;
use super::rig::Fit;
use super::view::{cross, is_empty, Area};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

/// The window's own size; its corner and how it lies there, per scene unit (`docs/design/tweaks-variants`).
const SIZE: [f32; 2] = [640.0, 374.0];
const CORNER: [f32; 2] = [-2.59, -1.12];
const LIE: [f32; 3] = [0.013_485, -0.007_785, 0.015_48];
/// A notebook's window stands over its keyboard: so far from there, scene units.
const NOTEBOOK: [f32; 2] = [-1.4, 0.3];
/// The light from the pump to the window, scene units.
const BEAM: [[f32; 2]; 7] =
    [[-0.83, 3.15], [2.5, 1.2], [6.04, 3.82], [6.04, -6.1], [-2.59, -1.12], [-2.59, 4.67], [0.63, 5.49]];
/// It floats so far up and down and comes from so far below, pixels of the sketch at 33.6 per unit.
const ROOM: f32 = 19.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// 0–1.
    pub on: f32,
    /// Waits to be applied.
    pub marked: bool,
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub glow: [u8; 3],
    /// The dark behind it.
    pub deep: [u8; 3],
}

fn corner(fit: &Fit, laptop: bool) -> [f32; 2] {
    let [x, y] = fit.origin().map(|v| v as f32);
    let aside = if laptop { NOTEBOOK } else { [0.0; 2] };
    [x + aside[0] * fit.unit, y + aside[1] * fit.unit]
}

/// How far its way reaches over the top of the picture, pixels.
pub fn over(fit: &Fit, laptop: bool) -> i32 {
    let top = BEAM.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
    ((ROOM / 33.6 - top) * fit.unit + 4.0 - corner(fit, laptop)[1]).ceil().max(0.0) as i32
}

/// Where the window is with all its way, cut to the picture.
pub fn area(fit: &Fit, laptop: bool) -> Area {
    let ([x, y], u) = (corner(fit, laptop), fit.unit);
    let edge = |i: usize, least: bool| {
        let all = BEAM.iter().map(|p| p[i]);
        if least {
            all.fold(f32::MAX, f32::min)
        } else {
            all.fold(f32::MIN, f32::max)
        }
    };
    let way = ROOM / 33.6 * u;
    let around = [
        x + edge(0, true) * u - 4.0,
        y + edge(1, true) * u - way - 4.0,
        x + edge(0, false) * u + 4.0,
        y + edge(1, false) * u + way + 4.0,
    ];
    let around = cross(around.map(|v| v.round() as i32), [0, 0, fit.size[0], fit.size[1]]);
    if is_empty(around) {
        [0, 0, 1, 1]
    } else {
        around
    }
}

fn paint([r, g, b]: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    paint
}

fn towards(a: [u8; 3], b: [u8; 3], k: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * k).round() as u8)
}

/// A rectangle with round corners.
fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    // The middle of a quarter of a circle is on the curve.
    let k = r * 0.447_7;
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
    b.finish()
}

fn lines(parts: &[[[f32; 2]; 2]]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for [a, c] in parts {
        b.move_to(a[0], a[1]);
        b.line_to(c[0], c[1]);
    }
    b.finish()
}

struct Sheet {
    pm: Pixmap,
    lie: Transform,
}

impl Sheet {
    fn fill(&mut self, path: Option<Path>, color: [u8; 3], alpha: f32) {
        if let Some(path) = path.filter(|_| alpha > 0.0) {
            self.pm.fill_path(&path, &paint(color, alpha), FillRule::Winding, self.lie, None);
        }
    }

    fn line(&mut self, path: Option<Path>, color: [u8; 3], alpha: f32, dash: Option<StrokeDash>) {
        let stroke = Stroke { width: 3.0, dash, ..Stroke::default() };
        if let Some(path) = path.filter(|_| alpha > 0.0) {
            self.pm.stroke_path(&path, &paint(color, alpha), &stroke, self.lie, None);
        }
    }

    fn sprite(self, x: i32, y: i32) -> Sprite {
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        let px = self.pm.data().chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
        Sprite { x, y, w, h, px }
    }
}

/// The window in the scene; `by` — how much lower than its middle place, pixels of the sketch.
pub fn draw(fit: &Fit, laptop: bool, lamps: &[Lamp], by: f32, Colors { glow, deep }: Colors) -> Sprite {
    let a = area(fit, laptop);
    let Some(pm) = Pixmap::new((a[2] - a[0]) as u32, (a[3] - a[1]) as u32) else { return Sprite::default() };
    let (u, [x, y]) = (fit.unit, corner(fit, laptop));
    let (x, y) = (x - a[0] as f32, y - a[1] as f32 + by / 33.6 * u);
    let mut s = Sheet { pm, lie: Transform::from_row(u, 0.0, 0.0, u, x, y) };
    let mut beam = PathBuilder::new();
    beam.move_to(BEAM[0][0], BEAM[0][1]);
    BEAM[1..].iter().for_each(|p| beam.line_to(p[0], p[1]));
    beam.close();
    s.fill(beam.finish(), glow, 0.13);

    let [across, up, down] = LIE.map(|v| v * u);
    s.lie = Transform::from_row(across, up, 0.0, down, x + CORNER[0] * u, y + CORNER[1] * u);
    let [w, h] = SIZE;
    let pane = || round(3.0, 3.0, w - 6.0, h - 6.0, 22.0);
    s.fill(pane(), towards(glow, deep, 0.82), 0.84);
    s.line(pane(), glow, 1.0, None);
    let marks = [
        [[3.0, 62.0], [637.0, 62.0]],
        [[536.0, 33.0], [556.0, 33.0]],
        [[612.0, 24.0], [628.0, 40.0]],
        [[628.0, 24.0], [612.0, 40.0]],
    ];
    s.line(lines(&marks), glow, 0.7, None);
    s.line(round(577.0, 24.0, 18.0, 18.0, 0.0), glow, 0.7, None);
    s.fill(PathBuilder::from_circle(34.0, 33.0, 9.0), glow, 1.0);
    s.fill(round(56.0, 26.0, 150.0, 14.0, 7.0), glow, 0.6);
    // More lamps stand closer.
    let step = (280.0 / lamps.len().div_ceil(2).max(1) as f32).min(56.0);
    for (i, lamp) in lamps.iter().enumerate() {
        let (x, y) = (30.0 + (i % 2) as f32 * 305.0, 84.0 + (i / 2) as f32 * step);
        let k = lamp.on * lamp.on * (3.0 - 2.0 * lamp.on);
        s.fill(round(x, y + 12.0, 150.0 + (i * 53 % 50) as f32, 13.0, 6.5), glow, 0.4 + 0.5 * k);
        let pill = || round(x + 212.0, y, 66.0, 37.0, 18.5);
        s.fill(pill(), glow, k);
        if lamp.marked {
            s.line(pill(), [255; 3], 1.0, StrokeDash::new(vec![9.0, 6.0], 0.0));
        } else {
            s.line(pill(), glow, 0.55 + 0.45 * k, None);
        }
        let dot = PathBuilder::from_circle(x + 230.5 + 29.0 * k, y + 18.5, 12.0);
        s.fill(dot, towards(glow, deep, k), 0.55 + 0.45 * k);
    }
    s.sprite(a[0], a[1])
}

/// The window on its card, `size` — the room there; `glow` — it shines.
pub fn icon(size: [f32; 2], glow: Option<[u8; 3]>) -> Sprite {
    let k = (size[0] / 104.0).min(size[1] / 96.0);
    let (w, h) = ((104.0 * k).ceil(), (96.0 * k).ceil());
    let Some(pm) = Pixmap::new(w as u32, h as u32) else { return Sprite::default() };
    let lie = Transform::from_row(0.88 * k, 0.3 * k, 0.0, 0.9 * k, 4.0 * k, 1.0 * k);
    let mut s = Sheet { pm, lie };
    s.fill(round(7.0, 7.0, 96.0, 66.0, 8.0), [5, 8, 13], 0.28);
    s.fill(round(0.0, 0.0, 96.0, 66.0, 8.0), [59, 69, 82], 1.0);
    s.fill(round(0.0, 14.0, 96.0, 52.0, 8.0), [35, 42, 51], 1.0);
    s.fill(round(0.0, 14.0, 96.0, 16.0, 0.0), [35, 42, 51], 1.0);
    let color = glow.unwrap_or([57, 66, 78]);
    s.fill(round(8.0, 22.0, 24.0, 36.0, 4.0), color, 1.0);
    s.fill(round(38.0, 22.0, 50.0, 16.0, 4.0), color, 0.75);
    s.fill(round(38.0, 43.0, 50.0, 15.0, 4.0), color, 0.45);
    s.sprite(0, 0)
}

/// Where the middle of the window is, scene units from the scene's origin.
#[cfg(test)]
fn middle() -> [f32; 2] {
    let [w, h] = SIZE.map(|v| v / 2.0);
    [CORNER[0] + LIE[0] * w, CORNER[1] + LIE[1] * w + LIE[2] * h]
}

#[cfg(test)]
mod tests {
    use super::super::layers::iso;
    use super::super::rig::{fit, place};
    use super::*;
    use crate::livepc::tests::pc;

    #[test]
    fn a_low_picture_leaves_room_for_the_window_over_the_pc() {
        let (devices, laptop) = pc("my");
        let items = place(&devices, laptop);
        for size in [[490, 330], [560, 420], [760, 330]] {
            let fit = super::super::bench::fitted(&items, laptop, size, 60.0);
            assert_eq!(over(&fit, laptop), 0, "{size:?}");
        }
    }

    #[test]
    fn a_lamp_that_goes_on_is_seen_and_so_is_its_mark() {
        let (devices, laptop) = pc("my");
        let fit = fit(&place(&devices, laptop), laptop, [500, 400], [500, 400], 30.0);
        let colors = Colors { glow: [90, 200, 255], deep: [6, 16, 30] };
        let shown = |on, marked| draw(&fit, laptop, &[Lamp { on, marked }; 10], 0.0, colors).px;
        let sum = |px: &[[u8; 4]]| px.iter().map(|p| u32::from(p[1])).sum::<u32>();
        let [off, on, marked] = [shown(0.0, false), shown(1.0, false), shown(0.0, true)];
        assert!(sum(&off) < sum(&on) && off != marked);
    }

    /// It stands in a plane of the scene: along the PC and up.
    #[test]
    fn the_window_lies_in_the_scene() {
        let along = iso(0.0, -1.0, 0.0);
        assert!((LIE[1] / LIE[0] - along[1] / along[0]).abs() < 0.01);
        assert!(middle()[1] < 0.5);
    }
}
