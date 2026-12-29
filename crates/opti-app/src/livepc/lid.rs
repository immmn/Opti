//! The eye on the screen of a notebook. The screen is large, so its light is kept as it is with the eye open
//! (it is part of the still scene), and while the eye is open only the middle, where the iris turns, is drawn
//! anew. A blink moves the lids over the whole screen.

use super::layers::iso;
use super::screen;
use super::view::{cross, size, union, Area, View};
use tiny_skia::Pixmap;

/// Its top left, top right and bottom left corners, scene points; how round they are, scene units on screen.
const CORNERS: [[f32; 3]; 3] = [[0.45, -2.594, 12.113], [21.55, -2.594, 12.113], [0.45, 0.043, 1.537]];
const ROUND: f32 = 0.47;
/// The width of the picture, scene units, and its height in widths.
const WIDE: f32 = 18.5;
const RATIO: f32 = 10.9 / 21.1;
/// The picture is this many units of the eye art wide. The iris and its glow stay this near to its middle.
const ART: f32 = 600.0;
const IRIS: [f32; 2] = [106.0, 106.0];
/// Time between two pictures of a blink, and of the iris: it turns by less than a pixel between them, and the
/// frames in between are mixed.
const BLINK_FRAME: f32 = 0.031;
const IRIS_FRAME: f32 = 0.2;
/// Moving lids are not drawn sharper than this, pixels in a scene unit: on a dense screen no one sees it.
const BLINK_UNIT: f32 = 26.0;

/// The light of the eye on the screen or on the middle of it.
pub struct Glow {
    /// The whole screen changes: the eye opens or blinks.
    pub wide: bool,
    /// Counted from the scene's origin.
    area: Area,
    light: Vec<[u8; 3]>,
}

/// The rectangle with the points of the screen whose places are given in shares of it.
fn around(unit: f32, places: [[f32; 2]; 4]) -> Area {
    let [o, a, b] = CORNERS.map(|[x, y, z]| iso(x, y, z).map(|v| v * unit));
    let at = |[u, v]: [f32; 2]| [0, 1].map(|i| o[i] + (a[i] - o[i]) * u + (b[i] - o[i]) * v);
    let around =
        |[x, y]: [f32; 2]| [x.floor() as i32 - 1, y.floor() as i32 - 1, x.ceil() as i32 + 1, y.ceil() as i32 + 1];
    places.map(|p| around(at(p))).into_iter().reduce(union).unwrap_or_default()
}

/// The rectangle with the whole screen, counted from the scene's origin.
pub fn bounds(unit: f32) -> Area {
    around(unit, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]])
}

impl Glow {
    /// The whole screen with the eye open.
    pub fn still(id: &str, unit: f32) -> Glow {
        let area = bounds(unit);
        let mut glow = Glow { wide: true, area, light: vec![[0; 3]; size(area) as usize] };
        glow.shine(id, 3.0, unit);
        glow
    }

    /// How long the picture for this time will do.
    pub fn lasts(id: &str, time: f32) -> f32 {
        if screen::opening(id, time) == 1.0 {
            IRIS_FRAME
        } else {
            BLINK_FRAME
        }
    }

    /// The screen at some time, as much of it as differs from the `still` one.
    pub fn now(id: &str, time: f32, unit: f32, still: &Glow) -> Glow {
        if screen::opening(id, time) != 1.0 {
            let mut glow = Glow { wide: true, area: still.area, light: vec![[0; 3]; still.light.len()] };
            glow.shine(id, time, unit);
            return glow;
        }
        let [x, y] = [IRIS[0] / ART, IRIS[1] / ART / RATIO];
        let area = around(unit, [[-x, -y], [x, -y], [-x, y], [x, y]].map(|[x, y]| [0.5 + x, 0.5 + y]));
        let (width, line) = ((area[2] - area[0]) as usize, (still.area[2] - still.area[0]) as usize);
        let rows = (area[1]..area[3]).flat_map(|y| {
            let from = (y - still.area[1]) as usize * line + (area[0] - still.area[0]) as usize;
            &still.light[from..from + width]
        });
        let mut glow = Glow { wide: false, area, light: rows.copied().collect() };
        glow.shine(id, time, unit);
        glow
    }

    /// Where it is with the scene's origin at some place.
    pub fn at(&self, origin: [i32; 2]) -> Area {
        [0, 1, 2, 3].map(|i| self.area[i] + origin[i % 2])
    }

    /// Lays the picture of the eye aslant on the screen.
    fn shine(&mut self, id: &str, time: f32, unit: f32) {
        // Both sizes of the picture hold the art at the same scale (it covers 600 by 350 whole).
        let sharp = if screen::opening(id, time) == 1.0 { unit } else { unit.min(BLINK_UNIT) };
        let step = (sharp * WIDE / 12.0).round().max(1.0) as u32;
        let (w, h) = ((12 * step) as f32, ((12 * step) as f32 * RATIO).round());
        let eye = if self.wide {
            screen::draw(id, time, [w as u32, h as u32], w)
        } else {
            let side = ((0.5 - IRIS[0] / ART) * w) as u32 - 2;
            screen::draw(id, time, [12 * step - 2 * side, 7 * step], w)
        };
        let [o, a, b] = CORNERS.map(|[x, y, z]| iso(x, y, z).map(|v| v * unit));
        let (ax, ay, bx, by) = (a[0] - o[0], a[1] - o[1], b[0] - o[0], b[1] - o[1]);
        let whole = ax * by - ay * bx;
        let (long, high, round) = (ax.hypot(ay), bx.hypot(by), ROUND * unit);
        let near = if self.wide { [1.0; 2] } else { [IRIS[0] / ART, IRIS[1] / ART / RATIO] };
        let shift = [(eye.width() as f32 - w) / 2.0 - 0.5, (eye.height() as f32 - h) / 2.0 - 0.5];
        let line = eye.width() as usize;
        let px: Vec<u32> = eye.data().chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
        let [ax, ay, bx, by] = [ax, ay, bx, by].map(|v| v / whole);
        View { area: self.area, px: &mut self.light }.each(self.area, |x, y, d| {
            let (x, y) = (x as f32 + 0.5 - o[0], y as f32 + 0.5 - o[1]);
            let (u, v) = (x * by - y * bx, y * ax - x * ay);
            if (u - 0.5).abs() > near[0] || (v - 0.5).abs() > near[1] {
                return;
            }
            // Soft sides, half a pixel of the scene wide.
            let (across, down) = (u.min(1.0 - u) * long, v.min(1.0 - v) * high);
            let corner = across < round && down < round;
            let edge = if corner { round - (round - across).hypot(round - down) } else { across.min(down) };
            *d = if edge > -0.5 { sample(&px, line, u * w + shift[0], v * h + shift[1]) } else { [0; 3] };
            if edge < 0.5 {
                *d = d.map(|c| (f32::from(c) * (edge + 0.5)) as u8);
            }
        });
    }

    /// Adds the light to the scene; `still` — that which is there already, `was` — the picture before this one
    /// and how far it has turned into this one, 0–256. `seen` — how much of a pixel nothing hides, 0–256.
    pub fn lay(
        &self,
        view: &mut View,
        origin: [i32; 2],
        still: Option<&Glow>,
        was: Option<(&Glow, i32)>,
        seen: impl Fn(i32, i32) -> u32,
    ) {
        let own = self.at(origin);
        let within = cross(view.area, own);
        let from = |area: Area, y: i32| ((y - area[1]) * (area[2] - area[0]) + within[0] - area[0]) as usize;
        let width = (within[2] - within[0]).max(0) as usize;
        for y in within[1]..within[3] {
            let new = &self.light[from(own, y)..][..width];
            let old = still.map(|s| &s.light[from(s.at(origin), y)..][..width]);
            let was = was.map(|(w, k)| (&w.light[from(own, y)..][..width], k));
            let mut n = 0;
            view.each([within[0], y, within[2], y + 1], |x, y, d| {
                let (mut new, old) = (new[n], old.map_or([0; 3], |o| o[n]));
                let was = was.map_or((new, 0), |(w, k)| (w[n], k));
                n += 1;
                if new == old && was.0 == old {
                    return;
                }
                if was.0 != new {
                    let mix = |a: u8, b: u8| (i32::from(a) + (((i32::from(b) - i32::from(a)) * was.1) >> 8)) as u8;
                    new = [0, 1, 2].map(|i| mix(was.0[i], new[i]));
                }
                let k = seen(x, y);
                for i in 0..3 {
                    let light = |c: u8| ((u32::from(c) * k) >> 8) as i32;
                    d[i] = (i32::from(d[i]) + light(new[i]) - light(old[i])).clamp(0, 255) as u8;
                }
            });
        }
    }
}

/// The colour between pixels; `line` — the width of the picture. Two channels are mixed at once.
fn sample(px: &[u32], line: usize, x: f32, y: f32) -> [u8; 3] {
    const PAIR: u32 = 0x00ff_00ff;
    let (x, y) = ((x.max(0.0) * 256.0) as usize, (y.max(0.0) * 256.0) as usize);
    let at = (y >> 8).min(px.len() / line - 2) * line + (x >> 8).min(line - 2);
    let (fx, fy) = ((x & 255) as u32, (y & 255) as u32);
    let mix = |a: u32, b: u32, k: u32| ((a * (256 - k) + b * k) >> 8) & PAIR;
    let pair = |shift: u32| {
        let [a, b, c, d] = [at, at + 1, at + line, at + line + 1].map(|n| (px[n] >> shift) & PAIR);
        mix(mix(a, b, fx), mix(c, d, fx), fy)
    };
    let (red_blue, green) = (pair(0), pair(8));
    [red_blue as u8, green as u8, (red_blue >> 16) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The iris drawn alone is the one of the whole picture, and nothing of it is left outside.
    #[test]
    fn an_open_eye_moves_only_in_the_middle() {
        for id in opti_core::settings::EYES {
            let still = Glow::still(id, 24.0);
            let part = Glow::now(id, 5.1, 24.0, &still);
            let mut whole = Glow { wide: true, area: still.area, light: vec![[0; 3]; still.light.len()] };
            whole.shine(id, 5.1, 24.0);
            assert!(!part.wide, "{id}");
            let mut px = still.light.clone();
            part.lay(&mut View { area: still.area, px: &mut px }, [0, 0], Some(&still), None, |_, _| 256);
            let off = |by: u8| {
                let far = |(a, b): &(&[u8; 3], &[u8; 3])| (0..3).any(|i| a[i].abs_diff(b[i]) > by);
                px.iter().zip(&whole.light).filter(far).count()
            };
            // The thin lines around the iris waver by a part of a pixel; here they stay.
            assert!(off(24) * 100 < px.len() && off(90) * 5000 < px.len(), "{id}: {} {}", off(24), off(90));
        }
    }

    #[test]
    fn a_blink_takes_the_whole_screen() {
        let still = Glow::still("tide", 12.0);
        // The first blink of "tide" (`eyes::opening`).
        let shut = Glow::now("tide", 7.6, 12.0, &still);
        assert!(shut.wide && shut.light != still.light);
    }
}
