//! Pulses that run along the traces of the board. A trace is seen only where no part covers it: before
//! a part the pulse fades out, behind it comes back. From its own contacts it runs at full strength.

use super::layers::{iso, Lane};
use super::view::{cross, is_empty, Area, View};
use std::sync::OnceLock;

/// Length of one step along a lane, scene units.
const STEP: f32 = 0.1;
/// This many steps before an obstacle the pulse has already faded.
const FADE: f32 = 4.0;
/// Data and power.
const COLORS: [[f32; 3]; 2] = [[64.0, 190.0, 255.0], [255.0, 146.0, 62.0]];

/// The traces to the places of the disks, which are only drawn: on the bare board nothing lies there.
pub fn under_disks() -> &'static [Lane] {
    static LANES: OnceLock<Vec<Lane>> = OnceLock::new();
    const ENDS: [f32; 8] = [15.35, 14.5, 15.0, 13.9, 14.2, 15.1, 14.6, 15.4];
    let lane = |(place, (i, end)): (f32, (usize, f32))| {
        let n = i as f32;
        let (from, to, turn) = (place + 0.3 + 0.15 * n, place + 0.14 + 0.208 * n, 11.5 + 0.09 * (n - 3.5).abs());
        let p = vec![[from, 10.62], [from, turn], [to, turn + (to - from).abs()], [to, end]];
        let long: f32 = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        Lane { g: "nvme".into(), c: 0, v: "1".repeat((long / STEP).round() as usize + 1), p, z: 0.0 }
    };
    LANES.get_or_init(|| {
        [15.98, 17.95].into_iter().flat_map(|x| ENDS.into_iter().enumerate().map(move |e| (x, e))).map(lane).collect()
    })
}

/// Pulses per second from one lane of each group.
#[derive(Clone, Copy, Default)]
pub struct Rates {
    pub ram: f32,
    pub gpu: f32,
    pub nvme: f32,
    pub side: f32,
    pub power: f32,
    pub sys: f32,
}

impl Rates {
    fn of(&self, group: &str) -> f32 {
        match group {
            "ram" => self.ram,
            "gpu" => self.gpu,
            "nvme" => self.nvme,
            "side" => self.side,
            "power" => self.power,
            _ => self.sys,
        }
    }
}

struct Track {
    lane: &'static Lane,
    /// A point for every step, pixels of the scene picture.
    points: Vec<[f32; 2]>,
    /// How well each point is seen now, and where that goes.
    now: Vec<f32>,
    goal: Vec<f32>,
    /// Enough of the lane is seen to send pulses.
    open: bool,
}

struct Pulse {
    track: usize,
    /// Head, speed and tail, in steps.
    at: f32,
    speed: f32,
    tail: f32,
    back: bool,
}

pub struct Signals {
    tracks: Vec<Track>,
    pulses: Vec<Pulse>,
    seed: u32,
    width: f32,
    /// The bare board shows all its traces, and thick pulses, in this colour.
    bare: Option<[f32; 3]>,
}

impl Signals {
    pub fn new(lanes: impl Iterator<Item = &'static Lane>, origin: [i32; 2], unit: f32) -> Signals {
        let track = |lane: &'static Lane| {
            let p = &lane.p;
            let length = |k: usize| (p[k + 1][0] - p[k][0]).hypot(p[k + 1][1] - p[k][1]);
            let (mut k, mut passed) = (0, 0.0);
            let points: Vec<_> = (0..lane.v.len())
                .map(|i| {
                    let d = i as f32 * STEP;
                    while k + 2 < p.len() && d > passed + length(k) {
                        passed += length(k);
                        k += 1;
                    }
                    let t = ((d - passed) / length(k)).min(1.0);
                    let mix = |i: usize| p[k][i] + (p[k + 1][i] - p[k][i]) * t;
                    let q = iso(mix(0), mix(1), lane.z);
                    [origin[0] as f32 + q[0] * unit, origin[1] as f32 + q[1] * unit]
                })
                .collect();
            let blank = vec![0.0; points.len()];
            Track { lane, points, now: blank.clone(), goal: blank, open: false }
        };
        let tracks = lanes.map(track).collect();
        Signals { tracks, pulses: Vec::new(), seed: 0x9E37_79B9, width: (unit * 0.045).max(0.9), bare: None }
    }

    /// The traces of a bare board, `color` — of their light. `wide` — how wide a pulse is, scene units.
    pub fn on_bare_board(&mut self, color: [f32; 3], unit: f32, wide: f32) {
        (self.bare, self.width) = (Some(color), (unit * wide).max(1.2));
    }

    /// The traces themselves as thin lines.
    pub fn draw_lanes(&self, view: &mut View, alpha: f32) {
        let Some(color) = self.bare else { return };
        for t in &self.tracks {
            for (p, seen) in t.points.windows(2).zip(t.goal.windows(2)) {
                if seen[0].min(seen[1]) > 0.5 {
                    view.stroke([p[0], p[1]], self.width * 0.6, color, alpha);
                }
            }
        }
    }

    /// The model has moved sideways; the pulses go with it.
    pub fn shift(&mut self, dx: f32) {
        self.tracks.iter_mut().flat_map(|t| &mut t.points).for_each(|p| p[0] += dx);
    }

    /// Looks again at what is seen of the lanes that pass through `changed`: call it when a part has
    /// moved there.
    pub fn aim(&mut self, changed: Area, covered: impl Fn(i32, i32) -> bool) {
        for t in &mut self.tracks {
            let around = |p: &[f32; 2]| [p[0] as i32, p[1] as i32, p[0] as i32 + 1, p[1] as i32 + 1];
            if t.points.iter().all(|p| is_empty(cross(around(p), changed))) {
                continue;
            }
            let marks = t.lane.v.as_bytes();
            let mut run = FADE;
            for (i, [x, y]) in t.points.iter().enumerate() {
                let free = marks[i] == b'1' && !covered(x.floor() as i32, y.floor() as i32);
                run = if free { run + 1.0 } else { 0.0 };
                t.goal[i] = run;
            }
            run = FADE;
            for g in t.goal.iter_mut().rev() {
                run = if *g > 0.0 { run + 1.0 } else { 0.0 };
                let near = (g.min(run) / FADE).min(1.0);
                *g = near * near * (3.0 - 2.0 * near);
            }
            t.open = t.goal.iter().filter(|g| **g > 0.65).count() > 3;
        }
    }

    pub fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    pub fn step(&mut self, dt: f32, rates: &Rates) {
        for i in 0..self.tracks.len() {
            let t = &mut self.tracks[i];
            for (now, goal) in t.now.iter_mut().zip(&t.goal) {
                // Out at once, back gently.
                *now = if goal < now { *goal } else { *now + (goal - *now) * (dt * 7.0).min(1.0) };
            }
            let (open, rate) = (t.open, rates.of(&t.lane.g));
            if open && self.random() < rate * dt {
                let speed = (5.0 + self.random() * 4.0) / STEP;
                let tail = (1.3 + self.random() * 1.7) / STEP;
                let back = self.random() < 0.35;
                self.pulses.push(Pulse { track: i, at: 0.0, speed, tail, back });
            }
        }
        let tracks = &self.tracks;
        self.pulses.retain_mut(|p| {
            p.at += p.speed * dt;
            p.at < tracks[p.track].points.len() as f32 + p.tail
        });
    }

    /// The rectangle no pulse leaves until the next `aim`.
    pub fn area(&self) -> Option<Area> {
        let r = self.width * 2.0 + 1.0;
        let seen = self.tracks.iter().filter(|t| t.open).flat_map(|t| t.points.iter().zip(&t.goal));
        seen.filter(|(_, g)| **g > 0.0)
            .map(|([x, y], _)| [(x - r) as i32, (y - r) as i32, (x + r) as i32 + 1, (y + r) as i32 + 1])
            .reduce(super::view::union)
    }

    pub fn draw(&self, view: &mut View) {
        for p in &self.pulses {
            let t = &self.tracks[p.track];
            let last = t.points.len() - 1;
            let index = |i: usize| if p.back { last - i } else { i };
            let (mut i, end) = (((p.at - p.tail).max(0.0) as usize).next_multiple_of(2), last.min(p.at as usize));
            while i < end {
                let j = (i + 2).min(end);
                let seen = t.now[index(i)].min(t.now[index(i + 1)]).min(t.now[index(j)]);
                let alpha = (1.0 - (p.at - i as f32) / p.tail).max(0.0).powf(1.5) * seen;
                if alpha >= 0.03 {
                    let (line, color) = (
                        [t.points[index(i)], t.points[index(j)]],
                        self.bare.map_or(COLORS[t.lane.c.min(1)], |c| c.map(|v| v + (255.0 - v) * 0.45)),
                    );
                    // A faint glow near the head.
                    if p.at - (i as f32) < 7.0 {
                        view.stroke(line, self.width * 3.2, color, alpha * 0.2);
                    }
                    view.stroke(line, self.width, color, alpha);
                }
                i = j;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livepc::layers::lanes;

    fn run(covered: impl Fn(i32, i32) -> bool) -> (Signals, Vec<[u8; 3]>) {
        let mut s = Signals::new(lanes().desk.iter(), [400, 60], 24.0);
        s.aim([0, 0, 800, 600], covered);
        let busy = Rates { ram: 3.0, gpu: 3.0, nvme: 3.0, side: 3.0, power: 3.0, sys: 3.0 };
        (0..60).for_each(|_| s.step(0.033, &busy));
        let mut px = vec![[255u8; 3]; 800 * 600];
        s.draw(&mut View { area: [0, 0, 800, 600], px: &mut px });
        (s, px)
    }

    #[test]
    fn pulses_stay_inside_their_area() {
        let (s, px) = run(|_, _| false);
        let a = s.area().expect("lanes are seen");
        let drawn = px.iter().enumerate().filter(|(_, p)| **p != [255; 3]);
        let mut count = 0;
        for (i, _) in drawn {
            let (x, y) = (i as i32 % 800, i as i32 / 800);
            assert!(x >= a[0] && x < a[2] && y >= a[1] && y < a[3], "{x},{y} outside {a:?}");
            count += 1;
        }
        assert!(count > 200, "{count}");
    }

    #[test]
    fn pulses_reach_the_contacts() {
        let (s, _) = run(|_, _| false);
        for t in &s.tracks {
            let stub = t.lane.v.bytes().take_while(|v| *v == b'1').count();
            assert!(stub < 4 || t.goal[0] == 1.0, "{} {stub}: {}", t.lane.g, t.goal[0]);
        }
    }

    #[test]
    fn nothing_runs_under_a_part() {
        let (s, px) = run(|x, _| x < 420);
        // The glow is a pixel or two wide, and right at the edge it has faded out.
        assert!((0..600).all(|y| (0..418).all(|x| px[y * 800 + x] == [255; 3])));
        assert!(!s.pulses.is_empty());
        let (s, px) = run(|_, _| true);
        assert!(s.pulses.is_empty() && s.area().is_none() && px.iter().all(|p| *p == [255; 3]));
    }
}
