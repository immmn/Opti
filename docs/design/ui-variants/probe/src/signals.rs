//! Сигнали на доріжках плати: та сама логіка, що в `signals.js` макета.

use crate::scene::{iso, Scene, View};

/// Крок уздовж доріжки, одиниць сцени.
const STEP: f32 = 0.1;
/// За стільки кроків до перешкоди сигнал уже згас.
const FADE: f32 = 9.0;
const COLORS: [[f32; 3]; 2] = [[0.0, 119.0, 184.0], [226.0, 87.0, 11.0]];

struct Lane {
    group: usize,
    color: usize,
    /// Точки через кожен крок, пікселі кадру.
    pts: Vec<[f32; 2]>,
    seen: Vec<f32>,
    open: bool,
}

pub struct Pulse {
    lane: usize,
    at: f32,
    speed: f32,
    tail: f32,
    back: bool,
}

/// Прямокутник кадру: x0, y0, x1, y1.
pub type Area = [usize; 4];

pub struct Signals {
    lanes: Vec<Lane>,
    pub live: Vec<Pulse>,
    seed: u32,
    width: f32,
}

/// Групи доріжок у порядку `rates`.
pub const GROUPS: [&str; 6] = ["ram", "gpu", "nvme", "side", "power", "sys"];

impl Signals {
    pub fn new(json: &serde_json::Value, s: &Scene) -> Signals {
        let lanes = json.as_array().expect("доріжки").iter().map(|l| {
            let p: Vec<[f32; 2]> = l["p"].as_array().expect("точки").iter().map(|q| [q[0].as_f64().unwrap_or(0.0) as f32, q[1].as_f64().unwrap_or(0.0) as f32]).collect();
            let base = l["v"].as_str().expect("видимість").as_bytes();
            let (mut k, mut from) = (0, 0.0);
            let mut pts = Vec::with_capacity(base.len());
            for i in 0..base.len() {
                let d = i as f32 * STEP;
                let len = |k: usize| (p[k + 1][0] - p[k][0]).hypot(p[k + 1][1] - p[k][1]);
                while k + 2 < p.len() && d > from + len(k) {
                    from += len(k);
                    k += 1;
                }
                let t = ((d - from) / len(k)).min(1.0);
                let q = iso(p[k][0] + (p[k + 1][0] - p[k][0]) * t, p[k][1] + (p[k + 1][1] - p[k][1]) * t, 0.0);
                pts.push([s.origin[0] + q[0] * s.unit, s.origin[1] + q[1] * s.unit]);
            }
            // Відстань до найближчої перешкоди з обох боків
            let free = |i: usize| {
                let [x, y] = pts[i];
                base[i] == b'1' && x >= 0.0 && y >= 0.0 && (x as usize) < s.base.w && (y as usize) < s.base.h && !s.covered[y as usize * s.base.w + x as usize]
            };
            let mut near = vec![0f32; base.len()];
            let mut run = 0.0;
            for i in 0..near.len() {
                run = if free(i) { run + 1.0 } else { 0.0 };
                near[i] = run;
            }
            run = 0.0;
            for i in (0..near.len()).rev() {
                run = if near[i] > 0.0 { run + 1.0 } else { 0.0 };
                let t = (near[i].min(run) / FADE).min(1.0);
                near[i] = t * t * (3.0 - 2.0 * t);
            }
            let open = near.iter().filter(|&&v| v > 0.65).count() > 3;
            let group = GROUPS.iter().position(|g| l["g"] == *g).expect("група");
            Lane { group, color: l["c"].as_u64().unwrap_or(0) as usize, pts, seen: near, open }
        });
        Signals { lanes: lanes.collect(), live: Vec::new(), seed: 0x9E37_79B9, width: (s.unit * 0.045).max(0.9) }
    }

    /// Прямокутник, за межі якого сигнали не виходять.
    pub fn area(&self, w: usize, h: usize) -> Area {
        let r = self.width * 2.0 + 1.0;
        let mut a = [f32::MAX, f32::MAX, 0.0, 0.0];
        for l in self.lanes.iter().filter(|l| l.open) {
            for (p, _) in l.pts.iter().zip(&l.seen).filter(|(_, s)| **s > 0.0) {
                a = [a[0].min(p[0] - r), a[1].min(p[1] - r), a[2].max(p[0] + r), a[3].max(p[1] + r)];
            }
        }
        [a[0].max(0.0) as usize, a[1].max(0.0) as usize, (a[2].ceil() as usize).min(w), (a[3].ceil() as usize).min(h)]
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// `rates` — сигналів на секунду з однієї доріжки, за групами.
    pub fn step(&mut self, dt: f32, rates: &[f32; 6]) {
        for lane in 0..self.lanes.len() {
            if self.lanes[lane].open && self.random() < rates[self.lanes[lane].group] * dt {
                let pulse = Pulse { lane, at: 0.0, speed: (5.0 + self.random() * 4.0) / STEP, tail: (1.3 + self.random() * 1.7) / STEP, back: self.random() < 0.35 };
                self.live.push(pulse);
            }
        }
        let lanes = &self.lanes;
        self.live.retain_mut(|p| {
            p.at += p.speed * dt;
            p.at < lanes[p.lane].pts.len() as f32 + p.tail
        });
    }

    /// Малює всі сигнали й дописує в `touched`, що змінилося.
    pub fn draw(&self, c: &mut View, touched: &mut Vec<Area>) {
        for p in &self.live {
            let l = &self.lanes[p.lane];
            let n = l.pts.len();
            let i_of = |i: usize| if p.back { n - 1 - i } else { i };
            let (mut i, end) = (((p.at - p.tail).max(0.0) as usize).next_multiple_of(2), (n - 1).min(p.at as usize));
            while i < end {
                let j = (i + 2).min(end);
                let seen = l.seen[i_of(i)].min(l.seen[i_of(i + 1)]).min(l.seen[i_of(j)]);
                let a = (1.0 - (p.at - i as f32) / p.tail).max(0.0).powf(1.5) * seen;
                if a >= 0.03 {
                    let (from, to, col) = (l.pts[i_of(i)], l.pts[i_of(j)], COLORS[l.color]);
                    if p.at - (i as f32) < 7.0 {
                        touched.extend(stroke(c, from, to, self.width * 3.2, col, a * 0.2));
                    }
                    touched.extend(stroke(c, from, to, self.width, col, a));
                }
                i = j;
            }
        }
    }
}

/// Відрізок зі згладженими краями. Повертає змінений прямокутник.
fn stroke(c: &mut View, a: [f32; 2], b: [f32; 2], width: f32, col: [f32; 3], alpha: f32) -> Option<Area> {
    let (dx, dy, r) = (b[0] - a[0], b[1] - a[1], width / 2.0 + 0.5);
    let len2 = dx * dx + dy * dy;
    let lo = |u: f32, v: f32| (u.min(v) - r).floor().max(0.0) as usize;
    let hi = |u: f32, v: f32, m: usize| ((u.max(v) + r).ceil().max(0.0) as usize).min(m);
    let area = [lo(a[0], b[0]), lo(a[1], b[1]), hi(a[0], b[0], c.w), hi(a[1], b[1], c.h)];
    if len2 == 0.0 || area[0] >= area[2] || area[1] >= area[3] {
        return None;
    }
    let len = len2.sqrt();
    for y in area[1]..area[3] {
        for x in area[0]..area[2] {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = (px * dx + py * dy) / len2;
            let cover = (r - (px * dy - py * dx).abs() / len).min(1.0);
            if cover <= 0.0 || !(0.0..1.0).contains(&t) {
                continue;
            }
            let k = cover * alpha;
            let d = &mut c.px[y * c.w + x];
            for i in 0..3 {
                d[i] = (d[i] as f32 + (col[i] - d[i] as f32) * k) as u8;
            }
        }
    }
    Some(area)
}
