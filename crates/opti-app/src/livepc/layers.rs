//! The rendered layers of the scene: one file with every part of the PC as WebP, unpacked and shrunk to
//! the size on screen. The renders and the file come from `docs/design/ui-variants/3d`.

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Pixels per scene unit in the file.
pub const K: f32 = 52.0;

/// A scene point on screen, in scene units (isometric view).
pub fn iso(x: f32, y: f32, z: f32) -> [f32; 2] {
    [(x - y) * 0.707_106_77, (x + y) * 0.408_248_3 - z * 0.816_496_6]
}

#[derive(Deserialize)]
pub struct Lane {
    /// What the lane leads to: its pulses go as often as that device works.
    pub g: String,
    /// 0 — data, 1 — power.
    pub c: usize,
    /// Corners, scene units.
    pub p: Vec<[f32; 2]>,
    /// "1" for each 0.1 unit where the board itself is seen, not a socket on it.
    pub v: String,
    #[serde(default)]
    pub z: f32,
}

#[derive(Deserialize)]
pub struct Lanes {
    pub desk: Vec<Lane>,
    pub lap: Vec<Lane>,
}

#[derive(Deserialize)]
struct Head {
    /// Left, top (from the scene's origin), width, height at `K`; offset and length in the file.
    layers: HashMap<String, [i32; 6]>,
    lanes: Lanes,
    /// The middle of both hoses of the cooling for even steps of the pump's rise, scene units on screen.
    tubes: Vec<[Vec<[f32; 2]>; 2]>,
}

fn file() -> &'static (Head, &'static [u8]) {
    static BYTES: &[u8] = include_bytes!("../../assets/pc/day.bin");
    static FILE: OnceLock<(Head, &'static [u8])> = OnceLock::new();
    FILE.get_or_init(|| {
        let (size, rest) = BYTES.split_at(4);
        let size = u32::from_le_bytes([size[0], size[1], size[2], size[3]]) as usize;
        (serde_json::from_slice(&rest[..size]).expect("day.bin is built into the exe"), &rest[size..])
    })
}

pub fn lanes() -> &'static Lanes {
    &file().0.lanes
}

pub fn tubes() -> &'static [[Vec<[f32; 2]>; 2]] {
    &file().0.tubes
}

/// Left, top, width, height of a layer in scene units.
pub fn frame(name: &str) -> [f32; 4] {
    let [x, y, w, h, ..] = file().0.layers[name];
    [x, y, w, h].map(|v| v as f32 / K)
}

/// A picture with its colour already multiplied by alpha, placed from the scene's origin.
#[derive(Default, Clone)]
pub struct Sprite {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub px: Vec<[u8; 4]>,
}

impl Sprite {
    /// Alpha at a point counted from the scene's origin.
    pub fn alpha(&self, x: i32, y: i32) -> u8 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return 0;
        }
        self.px[(y * self.w + x) as usize][3]
    }

    /// The colour between pixels at a point counted from the scene's origin.
    pub fn sample(&self, x: f32, y: f32) -> [u8; 4] {
        let (x, y) = (x - 0.5 - self.x as f32, y - 0.5 - self.y as f32);
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let at = |i: i32, j: i32| {
            let (x, y) = (ix as i32 + i, iy as i32 + j);
            let known = (0..self.w).contains(&x) && (0..self.h).contains(&y);
            if known { self.px[(y * self.w + x) as usize] } else { [0; 4] }.map(f32::from)
        };
        let [a, b, c, d] = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
        [0, 1, 2, 3].map(|i| {
            let (top, low) = (a[i] + (b[i] - a[i]) * fx, c[i] + (d[i] - c[i]) * fx);
            (top + (low - top) * fy).round() as u8
        })
    }
}

/// Width, height and straight-alpha pixels.
pub type Raw = (usize, usize, Vec<u8>);

pub fn unwebp(bytes: &[u8]) -> Option<Raw> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    let mut px = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut px).ok()?;
    if !decoder.has_alpha() {
        px = px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    }
    Some((w as usize, h as usize, px))
}

/// For each target pixel along one axis, the source pixels under it with their share.
fn shares(target: i32, start: f32, step: f32, source: usize) -> Vec<Vec<(usize, f32)>> {
    (0..target)
        .map(|i| {
            let (a, b) = ((i as f32 - start) / step, (i as f32 + 1.0 - start) / step);
            (a.max(0.0) as usize..(b.ceil().max(0.0) as usize).min(source))
                .map(|k| (k, (b.min(k as f32 + 1.0) - a.max(k as f32)).max(0.0) * step))
                .collect()
        })
        .collect()
}

/// The layer at `unit` pixels per scene unit: each pixel is the mean of the source area under it, so
/// thin lines neither vanish nor shimmer.
pub fn resize((sw, sh, src): &Raw, at: [i32; 4], unit: f32) -> Sprite {
    let (sw, sh) = (*sw, *sh);
    let [x, y, w, h] = at.map(|v| v as f32 / K * unit);
    let (x0, y0) = (x.floor(), y.floor());
    let (tw, th) = (((x + w).ceil() - x0) as i32, ((y + h).ceil() - y0) as i32);
    let columns = shares(tw, x - x0, w / sw as f32, sw);
    let rows = shares(th, y - y0, h / sh as f32, sh);
    // First along the lines, then across them.
    let mut lines = vec![[0f32; 4]; tw as usize * sh];
    for (line, out) in src.chunks_exact(sw * 4).zip(lines.chunks_exact_mut(tw as usize)) {
        for (column, out) in columns.iter().zip(out) {
            for &(k, share) in column {
                let p = &line[k * 4..k * 4 + 4];
                let a = f32::from(p[3]) * share;
                for i in 0..3 {
                    out[i] += f32::from(p[i]) * a / 255.0;
                }
                out[3] += a;
            }
        }
    }
    let mut px = Vec::with_capacity((tw * th) as usize);
    for row in &rows {
        for c in 0..tw as usize {
            let mut sum = [0f32; 4];
            for &(k, share) in row {
                let p = lines[k * tw as usize + c];
                (0..4).for_each(|i| sum[i] += p[i] * share);
            }
            px.push(sum.map(|v| v.round() as u8));
        }
    }
    Sprite { x: x0 as i32, y: y0 as i32, w: tw, h: th, px }
}

fn shrink(name: &str, unit: f32) -> Option<Sprite> {
    let (head, blob) = file();
    let [x, y, w, h, at, len] = head.layers[name];
    let raw = unwebp(&blob[at as usize..(at + len) as usize])?;
    Some(resize(&raw, [x, y, w, h], unit))
}

/// Does the same with every name on up to `most` threads.
pub fn on_threads<T: Send>(
    names: &[String],
    most: usize,
    work: impl Fn(&str) -> Option<T> + Sync,
) -> HashMap<String, T> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, most));
    std::thread::scope(|scope| {
        let work = &work;
        let part = |i: usize| {
            let mine = names.iter().skip(i).step_by(workers);
            mine.filter_map(|n| Some((n.clone(), work(n)?))).collect::<Vec<_>>()
        };
        let threads: Vec<_> = (0..workers).map(|i| scope.spawn(move || part(i))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    })
}

/// The layers a scene needs, at its size.
pub struct Layers {
    pub sprites: HashMap<String, Arc<Sprite>>,
    empty: Sprite,
}

impl Layers {
    /// Takes a few hundred milliseconds of work: from a background thread only.
    pub fn load(names: Vec<String>, unit: f32) -> Layers {
        Layers::of(on_threads(&names, 4, |n| shrink(n, unit).map(Arc::new)))
    }

    pub fn of(sprites: HashMap<String, Arc<Sprite>>) -> Layers {
        Layers { sprites, empty: Sprite::default() }
    }

    pub fn has(&self, name: &str) -> bool {
        self.sprites.contains_key(name)
    }

    /// An unknown layer is empty: the scene lacks a detail rather than the program.
    pub fn get(&self, name: &str) -> &Sprite {
        self.sprites.get(name).map_or(&self.empty, |s| s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_unpacks_to_its_frame() {
        let names: Vec<String> = file().0.layers.keys().cloned().collect();
        let count = names.len();
        let layers = Layers::load(names, 13.0);
        assert_eq!(layers.sprites.len(), count);
        for (name, s) in &layers.sprites {
            let [x, y, w, h] = frame(name).map(|v| v * 13.0);
            assert!((s.x as f32 - x).abs() <= 1.0 && (s.y as f32 - y).abs() <= 1.0, "{name}");
            assert!((s.w as f32 - w).abs() <= 2.0 && (s.h as f32 - h).abs() <= 2.0, "{name}");
            // Shadows are faint, the one of a small raised part most of all.
            let faintest = if name.starts_with("sh_") { 5 } else { 60 };
            assert!(s.px.iter().any(|p| p[3] > faintest), "{name} is not blank");
            assert!(s.px.iter().all(|p| p[..3].iter().all(|c| *c <= p[3].saturating_add(1))), "{name}: premultiplied");
        }
    }

    #[test]
    fn lanes_have_a_mark_for_every_step() {
        for lane in lanes().desk.iter().chain(&lanes().lap) {
            let length: f32 = lane.p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
            assert!((lane.v.len() as f32 - 1.0 - length / 0.1).abs() <= 1.0);
        }
    }
}
