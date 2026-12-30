//! The water of the cooling: bubbles drift along the clear hoses and rise in the reservoir, whose surface
//! sways. The water itself is in the layers; the harder the processor works, the faster it runs.

use super::layers::{iso, Sprite, K};
use super::view::{cover, cross, Area, View, FULL};

/// The axis of the reservoir, the radius of the water in it, its bottom and its level, scene units
/// (`3d/waterline.py`).
const AXIS: [f32; 2] = [21.4, -2.475];
const RADIUS: f32 = 0.77;
const LOW: f32 = 0.86;
const LEVEL: f32 = 4.35;
/// The surface never sways further than this; the layer `tank` has water only below it.
const SWAY: f32 = 0.16;
/// The ring that holds the glass under the lid: its radius and height.
const RING: [f32; 2] = [0.91, 4.92];
/// A circle that lies in the scene is this much lower than wide on screen.
const FLAT: f32 = 0.577_35;

/// The bubbles of a hose: place along the way, to the side of the middle, radius (pixels of the file), pace.
/// The way is a little longer than the hose: a bubble that has left comes back after a while.
const DRIFTING: [[f32; 4]; 12] = [
    [64.0, -3.0, 3.6, 1.0],
    [80.0, -5.0, 1.9, 1.0],
    [276.0, -5.0, 2.7, 1.0],
    [545.0, -4.0, 4.0, 1.0],
    [732.0, -3.0, 2.5, 1.0],
    [927.0, -4.0, 3.0, 1.0],
    [136.0, 4.0, 2.8, 0.82],
    [363.0, 3.0, 3.9, 0.82],
    [378.0, 5.0, 1.6, 0.82],
    [624.0, 4.0, 2.4, 0.82],
    [799.0, 4.0, 3.6, 0.82],
    [978.0, 5.0, 2.0, 0.82],
];
const WAY: f32 = 1024.0;
/// Those of the reservoir: radius, the column it rises in (-1 to 1 across the glass), how far it is ahead.
const RISING: [[f32; 3]; 6] = [
    [3.4, -0.21, 0.0],
    [2.2, 0.34, 41.0],
    [4.0, 0.09, 88.0],
    [1.8, -0.39, 128.0],
    [3.0, 0.49, 160.0],
    [2.4, -0.09, 206.0],
];
const CLIMB: f32 = 220.0;

/// How far the water has run, pixels of the file. Speed adds to it, so a change of load is no jump.
#[derive(Clone, Copy, Default)]
pub struct Water {
    run: f32,
    pace: f32,
}

fn bell(x: f32) -> f32 {
    (-x * x).exp()
}

fn wave(turns: f32) -> f32 {
    (turns * std::f32::consts::TAU).sin()
}

/// A bubble at `at`: a bright ring with a glint, darker inside. `seen` — how much of a pixel is in sight.
fn bubble(view: &mut View, within: Area, at: [f32; 2], r: f32, seen: impl Fn(i32, i32) -> f32) {
    let e = r * 1.2 + 1.0;
    let around = [at[0] - e, at[1] - e, at[0] + e + 1.0, at[1] + e + 1.0].map(|v| v.floor() as i32);
    let shine = |x: f32, y: f32| {
        let (u, v) = ((x - at[0]) / r, (y - at[1]) / r);
        let d = u.hypot(v);
        let inside = ((1.14 - d) * r).clamp(0.0, 1.0);
        let light = 0.25 + 0.58 * bell((d - 0.78) * 4.0) + 0.75 * bell((u + 0.25).hypot(v + 0.45) * 3.0);
        inside * (light - 0.55 * bell(d * 2.0)) * seen(x as i32, y as i32)
    };
    view.tint(cross(around, within), [255.0; 3], |x, y| shine(x, y).clamp(0.0, 1.0));
    view.tint(cross(around, within), [0.0; 3], |x, y| (-shine(x, y)).clamp(0.0, 1.0) * 0.8);
}

impl Water {
    /// `power` — whether the pump works, 0–1.
    pub fn step(&mut self, dt: f32, load: f32, power: f32) {
        let pace = (130.0 + 230.0 * load.clamp(0.0, 1.0)) * power;
        self.pace += (pace - self.pace) * (dt * 1.6).min(1.0);
        self.run += self.pace * dt;
    }

    /// The pump has stopped: the water runs out of speed.
    pub fn stop(&mut self, dt: f32) {
        self.pace *= (-dt * 5.0).exp();
        if self.pace < 2.0 {
            self.pace = 0.0;
        }
        self.run += self.pace * dt;
    }

    pub fn still(&self) -> bool {
        self.pace == 0.0
    }

    /// Where a bubble of hose `n` is: a point of its middle line moved aside, and how clearly it is seen.
    /// The first hose leads away from the pump, the second one back to it.
    fn drift(&self, line: &[[f32; 2]], n: usize, unit: f32, [start, side, _, pace]: [f32; 4]) -> ([f32; 2], f32) {
        let gone = (start + self.run * pace).rem_euclid(WAY) / WAY * 1.1;
        let gone = if n == 0 { gone } else { 1.0 - gone };
        let long = |s: &[[f32; 2]]| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        let whole: f32 = line.windows(2).map(long).sum();
        let mut left = gone * whole;
        // Both ends are in the fittings.
        let clear = (left - 0.3 * unit).min(whole - left - 0.95 * unit) / (0.25 * unit);
        for s in line.windows(2) {
            let length = long(s);
            if left <= length {
                let (dx, dy) = ((s[1][0] - s[0][0]) / length, (s[1][1] - s[0][1]) / length);
                let aside = side / K * unit;
                let at = [s[0][0] + dx * left - dy * aside, s[0][1] + dy * left + dx * aside];
                return (at, clear.clamp(0.0, 1.0));
            }
            left -= length;
        }
        (line[line.len() - 1], 0.0)
    }

    /// `line` — the middle of hose `n` from the scene's origin, which is at `origin`.
    pub fn draw_hose(
        &self,
        view: &mut View,
        within: Area,
        (line, n): (&[[f32; 2]], usize),
        (origin, unit): ([i32; 2], f32),
        seen: impl Fn(i32, i32) -> f32,
    ) {
        for b in DRIFTING {
            let ([x, y], clear) = self.drift(line, n, unit, b);
            if clear > 0.0 {
                let at = [x + origin[0] as f32, y + origin[1] as f32];
                bubble(view, within, at, b[2] / K * unit, |x, y| seen(x, y) * clear);
            }
        }
    }

    /// How much higher than its level the surface is at `u` across the glass, pixels of the file.
    fn sway(&self, u: f32) -> f32 {
        let x = 43.0 * (u + 1.0);
        // Far slower than the bubbles: at their pace the surface would tremble.
        2.2 * wave(x / 94.0 - self.run / 450.0) + 1.0 * wave(x / 72.0 + self.run / 600.0)
    }

    /// The surface of the reservoir and the bubbles under it; the water below is in the layer `tank`.
    /// `top`, `wet` — the layers of both, lit and dark, `power` — how far they are lit.
    pub fn draw_tank(
        &self,
        view: &mut View,
        within: Area,
        ([top, wet], power): ([[&Sprite; 2]; 2], f32),
        (origin, unit): ([i32; 2], f32),
        seen: impl Fn(i32, i32) -> f32,
    ) {
        let r = RADIUS * unit;
        let middle = |z: f32| {
            let [x, y] = iso(AXIS[0], AXIS[1], z);
            [x * unit + origin[0] as f32, y * unit + origin[1] as f32]
        };
        let [cx, cy] = middle(LEVEL);
        let lid = |x: i32| {
            let r = RING[0] * unit;
            let u = (x as f32 + 0.5 - cx) / r;
            middle(RING[1])[1] + r * FLAT * (1.0 - u * u).max(0.0).sqrt()
        };
        // For each column the far and the near edge of the surface.
        let edges: Vec<_> = (within[0]..within[2])
            .map(|x| {
                let u = (x as f32 + 0.5 - cx) / r;
                let (deep, up) = (r * FLAT * (1.0 - u * u).max(0.0).sqrt(), self.sway(u) / K * unit);
                (cy - up - deep, cy - up + deep, ((1.0 - u.abs()) * r + 0.5).clamp(0.0, 1.0))
            })
            .collect();
        let edge = |x: i32| edges[(x - within[0]) as usize];
        let below = |y: i32, line: f32| (y as f32 + 1.0 - line).clamp(0.0, 1.0);
        view.glow(top, power, origin, within, |x, y| {
            let (far, near, side) = edge(x);
            cover(below(y, far) * below(y, lid(x)) * (near + 1.0 - y as f32).clamp(0.0, 1.0) * side * seen(x, y))
        });
        view.glow(wet, power, origin, within, |x, y| {
            let (far, near, side) = edge(x);
            // Further down the layer has it.
            let end = cy + (near - far) / 2.0 + (SWAY * 0.8165 + 0.08) * unit - y as f32;
            cover(below(y, near) * end.clamp(0.0, 1.0) * side * seen(x, y))
        });
        let rim = [within[0], (cy - r) as i32, within[2], (cy + r) as i32 + 1];
        view.tint(cross(rim, within), [255.0; 3], |x, y| {
            let (far, near, side) = edge(x as i32);
            let line = |at: f32| (0.018 * unit + 0.5 - (y - at).abs()).clamp(0.0, 1.0);
            // The lid hides the far edge.
            let far = 0.35 * line(far) * below(y as i32, lid(x as i32));
            (0.7 * line(near) + far).min(0.7) * side * seen(x as i32, y as i32)
        });
        for [size, column, ahead] in RISING {
            // Bigger ones rise faster. They come in at the bottom, from the radiator, and part on the way.
            let h = (self.run * (0.3 + 0.1 * size) + ahead).rem_euclid(CLIMB);
            let t = (h / 110.0).min(1.0);
            let u = -0.7 + (column + 0.7) * t * (2.0 - t) + 0.07 * wave(h / 93.0 + ahead / 70.0);
            let [_, low] = middle(LOW);
            let deep = r * FLAT * (1.0 - u * u).sqrt();
            let (x, y, r) = (cx + u * r, low + deep + (12.0 - h) / K * unit, size / K * unit);
            let near = cy + deep - self.sway(u) / K * unit;
            let clear = ((y - r - near) / (0.1 * unit)).clamp(0.0, 1.0);
            if clear > 0.0 {
                let floor = low + deep;
                bubble(view, within, [x, y], r, |x, y| seen(x, y) * clear * (floor - y as f32).clamp(0.0, 1.0));
            }
        }
    }
}

/// How much of a pixel the nearer parts leave in sight, as a share.
pub fn share(seen: u32) -> f32 {
    seen as f32 / FULL as f32
}

#[cfg(test)]
mod tests {
    use super::super::hose::middle;
    use super::super::layers::Layers;
    use super::*;

    const UNIT: f32 = 30.0;

    fn after(seconds: f32, load: f32) -> Water {
        let mut water = Water::default();
        (0..(seconds * 60.0) as usize).for_each(|_| water.step(1.0 / 60.0, load, 1.0));
        water
    }

    #[test]
    fn water_runs_from_the_pump_and_back_and_faster_under_load() {
        let (calm, busy) = (after(4.0, 0.0), after(4.0, 1.0));
        assert!(busy.run > calm.run * 2.0, "{} {}", busy.run, calm.run);
        for n in 0..2 {
            let line = middle(n, 0.0, UNIT);
            let at = |run: f32| Water { run, pace: 0.0 }.drift(&line, n, UNIT, DRIFTING[2]).0[0];
            // The pump is on the left.
            assert_eq!(at(60.0) > at(0.0), n == 0);
        }
    }

    #[test]
    fn bubbles_stay_in_the_hose_and_vanish_at_its_ends() {
        for n in 0..2 {
            let line = middle(n, 0.0, UNIT);
            for b in DRIFTING {
                for run in (0..1400).step_by(7) {
                    let ([x, y], clear) = Water { run: run as f32, pace: 0.0 }.drift(&line, n, UNIT, b);
                    let off = line.windows(2).map(|s| {
                        let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                        let t = (((x - s[0][0]) * dx + (y - s[0][1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                        (x - s[0][0] - dx * t).hypot(y - s[0][1] - dy * t)
                    });
                    let off = off.fold(f32::MAX, f32::min) + b[2] / K * UNIT;
                    assert!(clear == 0.0 || off < 0.2 * UNIT, "{n} {b:?} {run}: {off}");
                }
            }
        }
    }

    /// The part of the surface that is drawn each frame meets the water that is in the layer.
    #[test]
    fn the_surface_never_leaves_its_pictures() {
        let layers = Layers::load(["tank", "tank_wet", "tank_top"].map(String::from).to_vec(), UNIT);
        let [cx, cy] = iso(AXIS[0], AXIS[1], LEVEL).map(|v| v * UNIT);
        for run in (0..30_000).step_by(37) {
            let water = Water { run: run as f32, pace: 0.0 };
            for u in [-0.8f32, -0.4, 0.0, 0.4, 0.8] {
                let deep = RADIUS * UNIT * FLAT * (1.0 - u * u).sqrt();
                let (x, up) = ((cx + u * RADIUS * UNIT) as i32, water.sway(u) / K * UNIT);
                let near = (cy + deep - up).ceil() as i32;
                assert!(layers.get("tank_wet").alpha(x, near + 1) > 200, "{run} {u}");
                assert!(layers.get("tank_top").alpha(x, near - 1) > 200, "{run} {u}");
            }
        }
    }
}
