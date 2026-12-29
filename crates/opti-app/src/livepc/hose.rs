//! The two hoses of the water cooling: one picture of each at rest, bent along the way it takes when
//! the pump is lifted.

use super::layers::{tubes, Sprite};
use super::rig::CPU_UP;

/// Radius, scene units.
const RADIUS: f32 = 0.26;

/// The middle of hose `n` with the pump `up` above its place, pixels from the scene's origin.
pub fn middle(n: usize, up: f32, unit: f32) -> Vec<[f32; 2]> {
    let poses = tubes();
    let at = (up / CPU_UP).clamp(0.0, 1.0) * (poses.len() - 1) as f32;
    let low = (at as usize).min(poses.len() - 2);
    let k = at - low as f32;
    let mix = |(a, b): (&[f32; 2], &[f32; 2])| [0, 1].map(|i| (a[i] + (b[i] - a[i]) * k) * unit);
    poses[low][n].iter().zip(&poses[low + 1][n]).map(mix).collect()
}

/// Hose `n` with the pump `up` above its place; `rest` — its picture with the pump in place.
pub fn bend(rest: &Sprite, n: usize, up: f32, unit: f32) -> Sprite {
    let (from, to) = (middle(n, 0.0, unit), middle(n, up, unit));
    let r = RADIUS * unit + 1.0;
    let low = |i: usize| (to.iter().map(|p| p[i]).fold(f32::MAX, f32::min) - r).floor() as i32;
    let high = |i: usize| (to.iter().map(|p| p[i]).fold(f32::MIN, f32::max) + r).ceil() as i32;
    let (x0, y0) = (low(0), low(1));
    let (w, h) = (high(0) - x0, high(1) - y0);
    // For each pixel the nearest point of the middle line: how far it is, where on the line, which side.
    let mut near = vec![(r, 0.0f32, 0.0f32); (w * h) as usize];
    for (i, s) in to.windows(2).enumerate() {
        let ([ax, ay], dx, dy) = (s[0], s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let square = (dx * dx + dy * dy).max(1e-6);
        let length = square.sqrt();
        let span = |a: f32, b: f32, start: i32, most: i32| {
            ((a.min(b) - r) as i32 - start).max(0)..((a.max(b) + r) as i32 + 2 - start).min(most)
        };
        for y in span(ay, s[1][1], y0, h) {
            for x in span(ax, s[1][0], x0, w) {
                let (px, py) = ((x + x0) as f32 + 0.5 - ax, (y + y0) as f32 + 0.5 - ay);
                let t = ((px * dx + py * dy) / square).clamp(0.0, 1.0);
                let far = (px - dx * t).hypot(py - dy * t);
                let best = &mut near[(y * w + x) as usize];
                if far < best.0 {
                    *best = (far, i as f32 + t, far.copysign((dx * py - dy * px) / length));
                }
            }
        }
    }
    let px = near.into_iter().map(|(far, at, side)| {
        if far >= r {
            return [0; 4];
        }
        let i = (at as usize).min(from.len() - 2);
        let (a, b, t) = (from[i], from[i + 1], at - i as f32);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let k = side / dx.hypot(dy).max(1e-3);
        rest.sample(a[0] + dx * t - dy * k, a[1] + dy * t + dx * k)
    });
    Sprite { x: x0, y: y0, w, h, px: px.collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livepc::layers::Layers;

    #[test]
    fn a_hose_at_rest_is_its_picture_and_a_lifted_one_keeps_its_far_end() {
        let layers = Layers::load(vec!["tube0".into(), "tube1".into()], 24.0);
        for n in 0..2 {
            let rest = layers.get(&format!("tube{n}"));
            let same = bend(rest, n, 0.0, 24.0);
            let solid = |s: &Sprite| s.px.iter().filter(|p| p[3] > 200).count() as f32;
            assert!((solid(&same) / solid(rest) - 1.0).abs() < 0.1, "{} of {}", solid(&same), solid(rest));
            let (low, high) = (middle(n, 0.0, 24.0), middle(n, CPU_UP, 24.0));
            let [first, last] = [0, low.len() - 1].map(|i| high[i][1] - low[i][1]);
            assert!((first + CPU_UP * 0.8165 * 24.0).abs() < 1.0 && last.abs() < 0.1, "{first} {last}");
            assert!(solid(&bend(rest, n, CPU_UP, 24.0)) > solid(rest) * 0.8);
        }
    }
}
