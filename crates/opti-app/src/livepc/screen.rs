//! What the board and the pump show: the eye chosen on "Appearance" and the state of the PC in three
//! digits.

use super::layers::{iso, Sprite};
use super::view::{cross, inside, size, union, Area, View};
use crate::eyes;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// The screen of the pump: its top left, top right and bottom left corners, scene points.
pub const CORNERS: [[f32; 3]; 3] = [[6.68, 7.875, 3.727], [6.68, 3.125, 3.727], [8.773, 7.875, 1.91]];
/// The eye art is this much higher than wide.
const RATIO: f32 = 374.0 / 640.0;

/// The eye, as wide as the screen of the pump is.
pub fn eye(id: &str, time: f32, unit: f32) -> Pixmap {
    let w = (unit * 3.9).round().max(8.0) as u32;
    let h = (w as f32 * RATIO).round() as u32;
    draw(id, time, [w, h], w as f32)
}

/// The eye opens after the parts are in place.
fn state(time: f32) -> eyes::State {
    eyes::State { open: ((time - 0.9) / eyes::WAKE).clamp(0.0, 1.0), time, ..Default::default() }
}

/// How far the eye is open, 1 — wholly.
pub fn opening(id: &str, time: f32) -> f32 {
    let design = opti_core::settings::EYES.iter().position(|e| *e == id).unwrap_or(0);
    eyes::opening(design.saturating_sub(1), state(time))
}

/// A picture of the eye in this size; `whole` — the width at which the eye is as large as here.
pub fn draw(id: &str, time: f32, [w, h]: [u32; 2], whole: f32) -> Pixmap {
    eyes::frame_again(id, false, w, h, state(time)).unwrap_or_else(|| own(w, h, whole / 84.0, state(time)))
}

/// The eye of Opti itself: a line around a pupil that looks about.
fn own(w: u32, h: u32, k: f32, state: eyes::State) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("not empty");
    pm.fill(tiny_skia::Color::from_rgba8(9, 20, 38, 255));
    let open = eyes::opening(0, state).clamp(0.0, 1.0);
    let ts = Transform::from_translate(w as f32 / 2.0, h as f32 / 2.0).pre_scale(k, k);
    let mut path = PathBuilder::new();
    path.move_to(-26.0, 0.0);
    path.cubic_to(-16.0, -14.0 * open, 16.0, -14.0 * open, 26.0, 0.0);
    path.cubic_to(16.0, 16.0 * open, -16.0, 16.0 * open, -26.0, 0.0);
    path.close();
    let mut paint = Paint::default();
    paint.set_color_rgba8(170, 226, 255, 255);
    let Some(path) = path.finish() else { return pm };
    let stroke = Stroke { width: 3.4, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
    pm.stroke_path(&path, &paint, &stroke, ts, None);
    let look = (state.time * 0.7).sin() * 2.2 + (state.time * 0.31).sin() * 1.6;
    if let Some(pupil) = PathBuilder::from_circle(look, 1.0, 5.4).filter(|_| open > 0.4) {
        pm.fill_path(&pupil, &paint, FillRule::Winding, ts, None);
    }
    pm
}

/// A picture of the eye and its light on the screen of a pump that stands still: laying it aslant takes
/// longer than drawing it, and the scene is drawn more often than the eye.
pub struct Look {
    pub(super) eye: Pixmap,
    lit: Option<Lit>,
}

struct Lit {
    corners: [[f32; 2]; 3],
    area: Area,
    light: Vec<[u8; 3]>,
}

impl Look {
    pub fn new(id: &str, time: f32, unit: f32, corners: Option<[[f32; 2]; 3]>) -> Look {
        let eye = eye(id, time, unit);
        let lit = corners.map(|corners| {
            let area = bounds(corners);
            let mut light = vec![[0; 3]; size(area) as usize];
            shine(&mut View { area, px: &mut light }, area, &eye, corners, |_, _| 256);
            Lit { corners, area, light }
        });
        Look { eye, lit }
    }

    pub fn shine(&self, view: &mut View, within: Area, corners: [[f32; 2]; 3], seen: impl Fn(i32, i32) -> u32) {
        let Some(lit) = self.lit.as_ref().filter(|l| l.corners == corners) else {
            return shine(view, within, &self.eye, corners, seen);
        };
        let [x0, y0, x1, _] = lit.area;
        view.each(cross(within, lit.area), |x, y, d| {
            let (k, light) = (seen(x, y), lit.light[((y - y0) * (x1 - x0) + x - x0) as usize]);
            for (d, c) in d.iter_mut().zip(light) {
                *d = d.saturating_add(((u32::from(c) * k) >> 8) as u8);
            }
        });
    }
}

/// The rectangle with the whole screen.
pub fn bounds([o, a, b]: [[f32; 2]; 3]) -> Area {
    let around = |[x, y]: [f32; 2]| [x as i32 - 2, y as i32 - 2, x as i32 + 3, y as i32 + 3];
    [a, b, [a[0] + b[0] - o[0], a[1] + b[1] - o[1]]].map(around).into_iter().fold(around(o), union)
}

/// Adds the light of `picture` to the slanted screen whose `corners` are on the scene picture.
pub fn shine(view: &mut View, within: Area, picture: &Pixmap, corners: [[f32; 2]; 3], seen: impl Fn(i32, i32) -> u32) {
    let [o, a, b] = corners;
    let (ax, ay, bx, by) = (a[0] - o[0], a[1] - o[1], b[0] - o[0], b[1] - o[1]);
    let area = ax * by - ay * bx;
    let (w, h) = (picture.width() as i32, picture.height() as i32);
    let px = picture.pixels();
    let side = [w as f32 / ax.hypot(ay), h as f32 / bx.hypot(by)];
    view.each(within, |x, y, d| {
        let (px_, py) = (x as f32 + 0.5 - o[0], y as f32 + 0.5 - o[1]);
        let (u, v) = ((px_ * by - py * bx) / area * w as f32, (py * ax - px_ * ay) / area * h as f32);
        // Soft sides, half a pixel of the scene wide.
        let edge = (u.min(w as f32 - u) / side[0]).min(v.min(h as f32 - v) / side[1]) + 0.5;
        if edge <= 0.0 {
            return;
        }
        let k = seen(x, y) as f32 * edge.min(1.0) / 256.0;
        let (u, v) = (u - 0.5, v - 0.5);
        let (iu, iv) = (u.floor(), v.floor());
        let (fu, fv) = (u - iu, v - iv);
        let at = |i: i32, j: i32| px[((iv as i32 + j).clamp(0, h - 1) * w + (iu as i32 + i).clamp(0, w - 1)) as usize];
        let [p, q, r, s] = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
        let mix = |f: fn(tiny_skia::PremultipliedColorU8) -> u8| {
            let [p, q, r, s] = [p, q, r, s].map(|c| f32::from(f(c)));
            let (top, low) = (p + (q - p) * fu, r + (s - r) * fu);
            top + (low - top) * fv
        };
        for (d, c) in d.iter_mut().zip([mix(|c| c.red()), mix(|c| c.green()), mix(|c| c.blue())]) {
            *d = (f32::from(*d) + c * k).min(255.0) as u8;
        }
    });
}

/// The picture of the pump alone with the eye open on it.
pub fn pump(body: &Sprite, id: &str, unit: f32) -> Sprite {
    let corners = CORNERS.map(|[x, y, z]| {
        let q = iso(x, y, z);
        [q[0] * unit - body.x as f32, q[1] * unit - body.y as f32]
    });
    let area = [0, 0, body.w, body.h];
    let mut light = vec![[0u8; 3]; body.px.len()];
    shine(&mut View { area, px: &mut light }, area, &eye(id, 3.0, unit), corners, |_, _| 256);
    // Colours are multiplied by alpha, so they never pass it.
    let lit = body.px.iter().zip(&light).map(|(p, l)| {
        let add = |i: usize| p[i].saturating_add(l[i]).min(p[3]);
        [add(0), add(1), add(2), p[3]]
    });
    Sprite { px: lit.collect(), ..*body }
}

/// Colours of the digits: fine, so-so, bad.
const LIT: [[f32; 3]; 3] = [[61.0, 255.0, 160.0], [255.0, 190.0, 70.0], [255.0, 96.0, 82.0]];
const UNLIT: [f32; 3] = [38.0, 45.0, 52.0];
/// Segments of a digit: left, top, right, bottom, scene units.
const SEGMENTS: [[f32; 4]; 7] = [
    [0.075, 0.0, 0.265, 0.075],
    [0.265, 0.045, 0.34, 0.2575],
    [0.265, 0.3025, 0.34, 0.515],
    [0.075, 0.485, 0.265, 0.56],
    [0.0, 0.3025, 0.075, 0.515],
    [0.0, 0.045, 0.075, 0.2575],
    [0.075, 0.2425, 0.265, 0.3175],
];
/// Which segments a digit lights, from the bit of the first one up.
const DIGITS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

/// The first digit of the indicator on a desktop's board and on a notebook's, scene points.
pub const DESK_DIGITS: [f32; 3] = [17.5, 0.2, 0.272];
pub const LAP_DIGITS: [f32; 3] = [3.55, 9.85, 0.432];

/// The state of the PC, 0–100, on the board's indicator. `level`: 0 — fine, 1 — so-so, 2 — bad.
pub fn digits(view: &mut View, origin: [i32; 2], unit: f32, at: [f32; 3], score: u32, level: usize) {
    let color = LIT[level.min(2)];
    let shown =
        [score / 100, score / 10, score].map(|n| (n > 0 || score == 0 && n == score).then_some(n as usize % 10));
    for (k, digit) in shown.into_iter().enumerate() {
        // An empty score still shows one zero.
        let mask = digit.filter(|_| score > 0 || k == 2).map_or(0, |d| DIGITS[d]);
        for (n, [x0, y0, x1, y1]) in SEGMENTS.into_iter().enumerate() {
            let on = mask >> n & 1 == 1;
            let mut fill = |grow: f32, color: [f32; 3], alpha: f32| {
                let (x, y) = (at[0] + k as f32 * 0.52, at[1]);
                let corner = |cx: f32, cy: f32| {
                    let q = iso(x + cx, y + cy, at[2]);
                    [origin[0] as f32 + q[0] * unit, origin[1] as f32 + q[1] * unit]
                };
                let corners = [
                    corner(x0 - grow, y0 - grow),
                    corner(x1 + grow, y0 - grow),
                    corner(x1 + grow, y1 + grow),
                    corner(x0 - grow, y1 + grow),
                ];
                let low = |i: usize| corners.iter().map(|c| c[i]).fold(f32::MAX, f32::min) as i32 - 1;
                let high = |i: usize| corners.iter().map(|c| c[i]).fold(f32::MIN, f32::max) as i32 + 2;
                view.tint([low(0), low(1), high(0), high(1)], color, |x, y| inside(&corners, x, y) * alpha);
            };
            if on {
                fill(0.07, color, 0.16);
                fill(0.0, color, 1.0);
            } else {
                fill(0.0, UNLIT, 0.8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_light_as_many_segments_as_they_should() {
        let green = |score: u32| {
            let mut px = vec![[0u8; 3]; 400 * 400];
            // The indicator in the middle of the picture.
            let at = iso(18.2, 0.5, 0.27).map(|v| 200 - (v * 100.0) as i32);
            digits(&mut View { area: [0, 0, 400, 400], px: &mut px }, at, 100.0, DESK_DIGITS, score, 0);
            px.iter().filter(|p| p[1] > 200).count()
        };
        assert!(green(0) > 100);
        assert!(green(8) > green(1) * 2);
        assert!(green(100) > green(10) && green(88) > green(8) * 19 / 10);
    }

    #[test]
    fn every_eye_shows_on_the_pump() {
        for id in opti_core::settings::EYES {
            let picture = eye(id, 5.0, 25.0);
            assert!(picture.pixels().iter().any(|p| p.red() > 120 && p.alpha() == 255), "{id}");
            assert!(eye(id, 0.0, 25.0).data() != picture.data(), "{id} opens");
        }
    }
}
