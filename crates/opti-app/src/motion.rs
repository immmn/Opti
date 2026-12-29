//! The droplet: the mark of the chosen button flows to the next one (`PillBar` in `ui/widgets.slint`).
//!
//! The mark is up to three pills on one line — the head that runs ahead, the tail that follows and
//! the neck between them — joined by a smooth minimum of their distances into one outline.

use crate::Blob;
use std::fmt::Write;

/// Left edge, right edge, half the height; logical pixels.
type Pill = [f64; 3];

/// Points along each side of the outline.
const POINTS: usize = 32;
/// Step of the search for the ends of the outline.
const SCAN: f64 = 1.5;

fn ease_out(v: f64) -> f64 {
    1.0 - (1.0 - v.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v < 0.5 {
        4.0 * v.powi(3)
    } else {
        1.0 - (2.0 - 2.0 * v).powi(3) / 2.0
    }
}

fn mix(a: f64, b: f64, at: f64) -> f64 {
    a + (b - a) * at
}

/// Distance from a point to the pill: negative inside. `y` is counted from the middle line.
fn distance([a, b, h]: Pill, x: f64, y: f64) -> f64 {
    let half = (b - a) / 2.0;
    let h = h.min(half);
    if h < 0.4 {
        return f64::INFINITY;
    }
    ((x - (a + b) / 2.0).abs() - half + h).max(0.0).hypot(y) - h
}

/// Distance to all the pills together; `soft` — how far apart they already stick to each other.
fn field(pills: &[Pill; 3], soft: f64, x: f64, y: f64) -> f64 {
    pills.iter().fold(f64::INFINITY, |d, &pill| {
        let e = distance(pill, x, y);
        let close = if soft > 0.01 { (soft - (d - e).abs()).max(0.0) / soft } else { 0.0 };
        let near = d.min(e);
        if close > 0.0 {
            near - close * close * soft / 4.0
        } else {
            near
        }
    })
}

/// The point between `inside` and `outside` where the outline runs.
fn edge(mut inside: f64, mut outside: f64, d: impl Fn(f64) -> f64) -> f64 {
    for _ in 0..14 {
        let middle = (inside + outside) / 2.0;
        if d(middle) < 0.0 {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    inside
}

/// Path commands of the pills' common outline around the line `y = r`, never taller than `2 r`.
fn outline(pills: &[Pill; 3], soft: f64, r: f64) -> String {
    let from = pills.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) - 6.0;
    let to = pills.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max) + 6.0;
    let mut path = String::new();
    let mut start = None;
    let mut x = from;
    while x <= to + SCAN {
        let along = |x| field(pills, soft, x, 0.0);
        match (start, along(x) < 0.0) {
            (None, true) => start = Some(edge(x, x - SCAN, along)),
            (Some(left), false) => {
                side(&mut path, pills, soft, r, left, edge(x - SCAN, x, along));
                start = None;
            }
            _ => {}
        }
        x += SCAN;
    }
    path
}

/// One closed piece of the outline, from `left` to `right`: denser near the round ends.
fn side(path: &mut String, pills: &[Pill; 3], soft: f64, r: f64, left: f64, right: f64) {
    let points: Vec<(f64, f64)> = (0..=POINTS)
        .map(|i| {
            let x = mix(left, right, (1.0 - (std::f64::consts::PI * i as f64 / POINTS as f64).cos()) / 2.0);
            let end = i == 0 || i == POINTS;
            (x, if end { 0.0 } else { edge(0.0, r, |y| field(pills, soft, x, y)) })
        })
        .collect();
    let top = points.iter().map(|&(x, y)| (x, r - y));
    let bottom = points.iter().rev().map(|&(x, y)| (x, r + y));
    for (i, (x, y)) in top.chain(bottom).enumerate() {
        let _ = write!(path, "{} {x:.2} {y:.2} ", if i == 0 { 'M' } else { 'L' });
    }
    path.push_str("Z ");
}

/// Head, tail and neck on the way from `s` to `t` (`t` lies to the right), `at` from 0 to 1.
fn shape(at: f64, s: [f64; 2], t: [f64; 2], r: f64) -> [Pill; 3] {
    let head = [
        mix(s[1] - 1.4 * r, t[0], ease_out(at / 0.8)),
        mix(s[1], t[1], ease_out(at / 0.62)),
        mix(0.6 * r, r, ease_out((at - 0.3) / 0.6)),
    ];
    let tail = [
        mix(s[0], t[0] + 0.3 * r, ease_in_out((at - 0.12) / 0.72)),
        mix(s[1], t[0] + 1.6 * r, ease_in_out((at - 0.08) / 0.78)),
        mix(r, 0.34 * r, ease_in_out((at - 0.1) / 0.65)),
    ];
    [head, tail, [tail[1] - r, head[0] + r, 0.3 * r]]
}

/// The mark on its way to the button between `a` and `b`. `from` — the mark as it was when the
/// button was chosen: a choice made on the way turns the droplet round without a jump.
pub fn blob(from: &Blob, a: f32, b: f32, r: f32, at: f32) -> Blob {
    let (a, b, r, at) = (f64::from(a), f64::from(b), f64::from(r), f64::from(at));
    let was = [
        [from.head_a, from.head_b, from.head_h],
        [from.tail_a, from.tail_b, from.tail_h],
        [from.neck_a, from.neck_b, from.neck_h],
    ]
    .map(|p| p.map(f64::from));
    // To the left everything goes mirrored.
    let left = a + b < was[0][0] + was[0][1];
    let turn = |[a, b, h]: Pill| if left { [-b, -a, h] } else { [a, b, h] };
    let [s, t] = [was[0], [a, b, r]].map(turn).map(|[a, b, _]| [a, b]);
    let blend = ease_out(at / 0.3);
    let mut now = shape(at, s, t, r).map(turn);
    for (pill, was) in now.iter_mut().zip(was) {
        // A neck that was not there grows in its place, it does not come from afar.
        let place = if was[2] < 0.4 { 1.0 } else { blend };
        *pill = [mix(was[0], pill[0], place), mix(was[1], pill[1], place), mix(was[2], pill[2], blend)];
    }
    let line = outline(&now, 10.0 * (std::f64::consts::PI * at).sin(), r);
    let [head, tail, neck] = now.map(|p| p.map(|v| v as f32));
    Blob {
        head_a: head[0],
        head_b: head[1],
        head_h: head[2],
        tail_a: tail[0],
        tail_b: tail[1],
        tail_h: tail[2],
        neck_a: neck[0],
        neck_b: neck[1],
        neck_h: neck[2],
        line: line.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: f32 = 14.0;

    fn rest(a: f32, b: f32) -> Blob {
        Blob {
            head_a: a,
            head_b: b,
            head_h: R,
            tail_a: a,
            tail_b: b,
            tail_h: R,
            neck_a: a,
            neck_b: a,
            neck_h: 0.0,
            line: Default::default(),
        }
    }

    /// Left, right, top and bottom of the path, and how many pieces it has.
    fn bounds(shape: &Blob) -> ([f64; 4], usize) {
        let numbers: Vec<f64> = shape.line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        let mut b = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
        for p in numbers.chunks(2) {
            b = [b[0].min(p[0]), b[1].max(p[0]), b[2].min(p[1]), b[3].max(p[1])];
        }
        (b, shape.line.matches('M').count())
    }

    fn close(got: f64, want: f64, by: f64) {
        assert!((got - want).abs() <= by, "{got} instead of {want}");
    }

    #[test]
    fn starts_at_the_old_button_and_ends_at_the_new_one() {
        for (from, to) in [((0.0, 64.0), (70.0, 130.0)), ((300.0, 390.0), (0.0, 40.0))] {
            let (b, _) = bounds(&blob(&rest(from.0, from.1), to.0, to.1, R, 0.0));
            close(b[0], f64::from(from.0), 0.1);
            close(b[1], f64::from(from.1), 0.1);
            let (b, pieces) = bounds(&blob(&rest(from.0, from.1), to.0, to.1, R, 1.0));
            close(b[0], f64::from(to.0), 0.1);
            close(b[1], f64::from(to.1), 0.1);
            assert_eq!(pieces, 1);
        }
    }

    #[test]
    fn stays_one_drop_inside_the_height_of_the_buttons() {
        for (from, to) in [((0.0, 64.0), (70.0, 130.0)), ((0.0, 40.0), (500.0, 560.0)), ((500.0, 560.0), (0.0, 40.0))] {
            for step in 0..=60 {
                let (b, pieces) = bounds(&blob(&rest(from.0, from.1), to.0, to.1, R, step as f32 / 60.0));
                assert_eq!(pieces, 1, "step {step}");
                assert!(b[2] >= 0.0 && b[3] <= f64::from(2.0 * R), "step {step}: {b:?}");
            }
        }
    }

    #[test]
    fn a_choice_on_the_way_does_not_jump() {
        for cut in [0.1, 0.35, 0.6, 0.9] {
            let half_way = blob(&rest(0.0, 64.0), 140.0, 200.0, R, cut);
            let (was, _) = bounds(&half_way);
            let (now, _) = bounds(&blob(&half_way, 0.0, 64.0, R, 0.0));
            // Without the stickiness the drop may be a pixel or two shorter.
            close(now[0], was[0], 2.5);
            close(now[1], was[1], 2.5);
        }
    }
}
