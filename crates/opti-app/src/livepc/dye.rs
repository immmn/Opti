//! The model in other colours. The usual look is the layers as they are; for another one the light is
//! taken off a layer by its maps (`assets/pc/colors.bin`, made by `docs/design/color-panel/split.py`) and
//! laid back in the chosen colours, and the body is painted anew by its shading.

use super::layers::{resize, Layers, Raw, Sprite};
use opti_core::pclook::{Paint, PcLook, Rgb, AURORA, BOARD, COOLER, GPU, RAM, SILVER};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Deserialize)]
struct Head {
    /// Left, top, width, height at `K`.
    at: [i32; 4],
    /// Which maps there are, one under another: s — how strong the light is (its root), t — how far along
    /// the run of the two colours, e — the shading of the body.
    maps: String,
    /// Offset and length in the file.
    data: [usize; 2],
}

fn file() -> &'static (HashMap<String, Head>, &'static [u8]) {
    static BYTES: &[u8] = include_bytes!("../../assets/pc/colors.bin");
    static FILE: OnceLock<(HashMap<String, Head>, &'static [u8])> = OnceLock::new();
    FILE.get_or_init(|| {
        let (size, rest) = BYTES.split_at(4);
        let size = u32::from_le_bytes([size[0], size[1], size[2], size[3]]) as usize;
        (serde_json::from_slice(&rest[..size]).expect("colors.bin is built into the exe"), &rest[size..])
    })
}

/// The part whose colours a layer takes. The slots of the board light the disks on it. The case of a
/// notebook goes with its board.
pub fn part_of(layer: &str) -> Option<usize> {
    match layer {
        "lcool" | "lcool_on" => Some(COOLER),
        "lram" | "lram_on" => Some(RAM),
        "lap" | "lap_over" | "lram_over" | "lnvme_over" | "lnvme" | "lbat" | "lbat_on" => Some(BOARD),
        "cpu" | "rad" | "tube0" | "tube1" | "tank" | "tank_wet" | "tank_top" => Some(COOLER),
        _ if layer.starts_with("fan_rad") => Some(COOLER),
        "gpu" | "gpu_on" => Some(GPU),
        "ram" | "ram_on" => Some(RAM),
        "board" | "nvme" => Some(BOARD),
        _ => None,
    }
}

/// The parts of a layer: the right half of a notebook's cooler is the graphics card's.
pub fn parts_of(layer: &str) -> [Option<usize>; 2] {
    [part_of(layer), layer.starts_with("lcool").then_some(GPU)]
}

/// Pieces of a notebook's case that lie over the parts have its maps.
fn source(layer: &str) -> &str {
    if layer.ends_with("_over") {
        "lap"
    } else {
        layer
    }
}

/// What a layer's colours depend on: its part's, and those in the upper half of its map of places. On the
/// board it is the fans' light that falls on it, on a notebook's cooler the half of the graphics card.
fn key(layer: &str, look: &PcLook) -> Option<(Paint, Option<Paint>)> {
    // Fans and strips only shine.
    let painted = file().0.get(source(layer)).is_some_and(|h| h.maps.contains('e'));
    let paint = |part: usize| Paint { body: look.0[part].body.filter(|_| painted), ..look.0[part] };
    let [own, right] = parts_of(layer);
    let spill = Paint { body: None, ..look.0[COOLER] };
    Some((paint(own?), right.map(paint).or((layer == "board").then_some(spill))))
}

/// The maps of a layer at some size, as the colour channels of a sprite: s, t, e.
fn maps(name: &str, unit: f32) -> Option<Sprite> {
    let (heads, blob) = file();
    let head = heads.get(name)?;
    let [at, len] = head.data;
    let (w, h, px) = super::layers::unwebp(&blob[at..at + len])?;
    let tile = h / head.maps.len();
    let mut out = vec![[0, 128, 0, 255]; w * tile];
    for (kind, tiles) in head.maps.chars().zip(px.chunks_exact(w * tile * 4)) {
        let channel = "ste".find(kind)?;
        out.iter_mut().zip(tiles.chunks_exact(4)).for_each(|(o, p)| o[channel] = p[0]);
    }
    let raw: Raw = (w, tile, out.concat());
    Some(resize(&raw, head.at, unit))
}

/// The layers of the model with what is needed to give them other colours.
pub struct Dyes {
    plain: Layers,
    maps: HashMap<String, Sprite>,
}

impl Dyes {
    /// As long as `Layers::load`: from a background thread only.
    pub fn load(names: Vec<String>, unit: f32) -> Dyes {
        let own: Vec<String> = names.iter().filter(|n| file().0.contains_key(*n)).cloned().collect();
        std::thread::scope(|scope| {
            let maps = scope.spawn(|| super::layers::on_threads(&own, 4, |n| maps(n, unit)));
            Dyes { plain: Layers::load(names, unit), maps: maps.join().unwrap_or_default() }
        })
    }

    /// The layers in these colours. Those that have not changed since `before` are the same ones.
    pub fn layers(&self, look: &PcLook, before: Option<(&Layers, &PcLook)>) -> Layers {
        let usual = PcLook::default();
        let mut sprites = self.plain.sprites.clone();
        let mut names = Vec::new();
        for (name, sprite) in &mut sprites {
            let wanted = key(name, look);
            if wanted == key(name, &usual) || !self.maps.contains_key(source(name)) {
                continue;
            }
            match before.filter(|(_, l)| key(name, l) == wanted).and_then(|(l, _)| l.sprites.get(name)) {
                Some(same) => *sprite = same.clone(),
                None => names.push(name.clone()),
            }
        }
        // Someone waits for it with a knob in hand. The biggest first: the threads finish together.
        names.sort_by_key(|n| std::cmp::Reverse(self.plain.get(n).px.len()));
        let new = super::layers::on_threads(&names, 8, |n| {
            Some(Arc::new(dye(n, self.plain.get(n), &self.maps[source(n)], look)))
        });
        sprites.extend(new);
        Layers::of(sprites)
    }

    /// Whether a layer shines around this point, counted from the scene's origin.
    pub fn shines(&self, layer: &str, x: i32, y: i32) -> bool {
        let Some(m) = self.maps.get(layer) else { return false };
        let near = [-3, 0, 3];
        near.iter().any(|dx| {
            near.iter().any(|dy| {
                let (x, y) = (x + dx - m.x, y + dy - m.y);
                (0..m.w).contains(&x) && (0..m.h).contains(&y) && m.px[(y * m.w + x) as usize][0] > 60
            })
        })
    }
}

/// The layers in these colours; the maps are dropped.
pub fn load(names: Vec<String>, unit: f32, look: &PcLook) -> Layers {
    if look.is_default() {
        Layers::load(names, unit)
    } else {
        Dyes::load(names, unit).layers(look, None)
    }
}

/// The layers that shine, with their light out. Of the board only the light of the cooling's fans on it is.
pub fn dark(names: Vec<String>, unit: f32, look: &PcLook) -> Layers {
    // The case of a notebook works on without any part, a strip is cut to its level.
    let shines =
        |n: &String| part_of(n).is_some() && !n.starts_with("lap") && !n.ends_with("_over") && !n.ends_with("_on");
    let shining = names.into_iter().filter(shines).collect();
    let dyes = Dyes::load(shining, unit);
    let without = |parts: &[usize]| {
        let mut look = *look;
        parts.iter().for_each(|p| look.0[*p].on = false);
        look
    };
    let mut out = dyes.layers(&without(&[COOLER, GPU, RAM, BOARD]), None);
    if out.sprites.contains_key("board") {
        let board = dyes.layers(&without(&[COOLER]), None).sprites.remove("board");
        out.sprites.extend(board.map(|b| ("board".into(), b)));
    }
    out
}

pub type Lin = [f32; 3];

pub fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// 0–1 as 0–255.
pub fn encoded(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    255.0 * if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Oklab as lightness, strength of the colour, hue.
fn lch([r, g, b]: Lin) -> Lin {
    let l = (0.4122 * r + 0.5363 * g + 0.0515 * b).cbrt();
    let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
    let s = (0.0883 * r + 0.2817 * g + 0.63 * b).cbrt();
    let (x, y) = (1.978 * l - 2.4286 * m + 0.4506 * s, 0.0259 * l + 0.7828 * m - 0.8087 * s);
    [0.2105 * l + 0.7936 * m - 0.0041 * s, x.hypot(y), y.atan2(x)]
}

fn of_lch([light, strong, hue]: Lin) -> Lin {
    let (y, x) = hue.sin_cos();
    let (x, y) = (x * strong, y * strong);
    let l = (light + 0.3963 * x + 0.2158 * y).powi(3);
    let m = (light - 0.1056 * x - 0.0639 * y).powi(3);
    let s = (light - 0.0895 * x - 1.2915 * y).powi(3);
    let rgb = [
        4.0767 * l - 3.3077 * m + 0.231 * s,
        -1.2684 * l + 2.6098 * m - 0.3413 * s,
        -0.0042 * l - 0.7034 * m + 1.7076 * s,
    ];
    rgb.map(|v| v.clamp(0.0, 1.0))
}

fn mix(a: Lin, b: Lin, t: f32) -> Lin {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// The colour `t` of the way from one to the other, the short way round the hues: those between stay pure.
pub fn blend(from: Rgb, to: Rgb, t: f32) -> Lin {
    if [from, to] == AURORA {
        // As in the render.
        let stops = [[56, 230, 255], [63, 139, 255], [138, 69, 255], [255, 60, 192]].map(|c| c.map(linear));
        let at = t.clamp(0.0, 1.0) * 3.0;
        let n = (at as usize).min(2);
        let c = mix(stops[n], stops[n + 1], at - n as f32);
        let most = c.into_iter().fold(0.0, f32::max);
        return c.map(|v| v / most);
    }
    let (mut a, mut b) = (lch(from.0.map(linear)), lch(to.0.map(linear)));
    // A grey has no hue of its own.
    if a[1] < 0.03 {
        a[2] = b[2];
    }
    if b[1] < 0.03 {
        b[2] = a[2];
    }
    let turn = std::f32::consts::TAU;
    let way = b[2] - a[2];
    let way = way - (way / turn).round() * turn;
    of_lch([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + way * t])
}

/// The colour of a part's light for each step of the map. `strip` — a level strip: unlit it is still seen.
fn lamp(p: &Paint, strip: bool, t: f32) -> Lin {
    match p.light {
        _ if !p.on && strip => [0.42, 0.46, 0.52],
        _ if !p.on => [0.06, 0.068, 0.08],
        // One colour: a little darker towards one end, so the blades keep their shape.
        [a, b] if a == b => a.0.map(|v| linear(v) * (1.0 - 0.42 * t)),
        [a, b] => blend(a, b, t),
    }
}

fn ramp(name: &str, look: &PcLook) -> Vec<Lin> {
    let own = look.0[part_of(name).unwrap_or(BOARD)];
    let step = |i: i32| {
        let t = i as f32 / 255.0;
        let Some(second) = key(name, look).and_then(|k| k.1) else {
            // Water without light is clear, only a little blue.
            let water = name.starts_with("tube") || name.starts_with("tank");
            let c = if water && !own.on { [0.2, 0.3, 0.36] } else { lamp(&own, name.ends_with("_on"), t) };
            // The hose back to the pump and the surface are paler, as in the render (`3d/water.py`).
            return match name {
                "tube1" => mix(c, [1.0; 3], 0.28),
                "tank_top" => mix(c, [1.0; 3], 0.345),
                _ => c,
            };
        };
        let share = |t: f32| (t / 0.46).clamp(0.0, 1.0);
        let strip = name.ends_with("_on");
        if t < 0.5 {
            lamp(&own, strip, share(t))
        } else {
            lamp(&second, strip, share(t - 0.54))
        }
    };
    (0..256).map(step).collect()
}

/// The colour of a painted body for each step of its shading, and how much of its own gloss is left.
fn paint(c: Rgb, part: usize) -> (Vec<Lin>, f32) {
    let l = c.0.map(linear);
    let metal = c == SILVER;
    let bright = 0.2 * l[0] + 0.7 * l[1] + 0.1 * l[2];
    let gloss = (1.0 - (bright * 1.15).min(1.0)) * if metal { 1.1 } else { 0.75 };
    // The memory is pale as rendered: that is its colour, not gloss.
    let gloss = if part == RAM { gloss * 0.12 } else { gloss };
    let shade = |i: i32| {
        let e = i as f32 / 255.0;
        let e = if metal { ((e - 0.5) * 1.5 + 0.47).clamp(0.0, 1.05) } else { e };
        let power = [1.05, 1.0, 0.93];
        [0, 1, 2].map(|k| l[k] * e.powf(2.2 * power[k]))
    };
    ((0..256).map(shade).collect(), gloss)
}

/// What is left under a light has a cast of it.
fn without_cast(c: Lin, shine: f32) -> Lin {
    let grey = 0.5 * (0.3 * c[0] + 0.5 * c[1] + 0.2 * c[2]);
    mix(c, [0.92 * grey, 0.98 * grey, 1.08 * grey], ((shine - 0.03) / 0.08).clamp(0.0, 1.0))
}

/// The close-up of the launch screen in other colours: `px` — its pixels, `wide` in a line, `maps` — half its
/// size, one under another: how strong the light of each part is (its root), how far along the run of its
/// colours, the shading of a body, and whose body it is.
pub fn close_up(px: &mut [u8], wide: usize, maps: &[u8], look: &PcLook) {
    let tile = maps.len() / 10;
    let map = |n: usize| &maps[n * tile..(n + 1) * tile];
    let (light, along, shade, whose) = ([0, 1, 2, 3].map(map), map(4), map(5), [6, 7, 8, 9].map(map));
    let run = |p: &Paint| -> Vec<Lin> { (0..256).map(|i| lamp(p, false, i as f32 / 255.0)).collect() };
    let was = run(&Paint::default());
    let now = look.0.map(|p| (p.light != AURORA || !p.on).then(|| run(&p)));
    let bodies = [COOLER, GPU, RAM, BOARD].map(|part| look.0[part].body.map(|c| paint(c, part)));
    let (lin, enc) = curves();
    for (y, row) in px.chunks_exact_mut(wide * 4).enumerate() {
        let line = y / 2 * (wide / 2);
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let at = line + x / 2;
            let shines = [0, 1, 2, 3].map(|n| if now[n].is_some() { light[n][at] } else { 0 });
            let painted = [0, 1, 2, 3].map(|n| if bodies[n].is_some() { whose[n][at] } else { 0 });
            if p[3] == 0 || shines.iter().all(|v| *v < 6) && painted.iter().all(|v| *v < 6) {
                continue;
            }
            let t = along[at] as usize;
            let shines = shines.map(|v| (f32::from(v) / 255.0).powi(2));
            let shine: f32 = shines.iter().sum();
            let mut c = [0, 1, 2].map(|i| (lin[p[i] as usize] - shine * was[t][i]).max(0.0));
            c = without_cast(c, shine);
            for (body, k) in bodies.iter().zip(painted) {
                if let Some((shades, gloss)) = body {
                    let k = f32::from(k) / 255.0 * (1.0 - shine).max(0.0);
                    c = [0, 1, 2].map(|i| c[i] * (1.0 - k + k * gloss) + shades[shade[at] as usize][i] * k);
                }
            }
            for (run, shine) in now.iter().zip(shines) {
                if let Some(run) = run {
                    c = [0, 1, 2].map(|i| c[i] + shine * run[t][i]);
                }
            }
            for i in 0..3 {
                p[i] = enc[(c[i] * 4096.0).min(4096.0) as usize].round() as u8;
            }
        }
    }
}

/// `linear` for each byte, `encoded` for each of 4096 steps.
fn curves() -> (&'static [f32], &'static [f32]) {
    static LINEAR: OnceLock<Vec<f32>> = OnceLock::new();
    static ENCODED: OnceLock<Vec<f32>> = OnceLock::new();
    let lin = LINEAR.get_or_init(|| (0..=255).map(linear).collect());
    let enc = ENCODED.get_or_init(|| (0..=4096).map(|i| encoded(i as f32 / 4096.0)).collect());
    (lin, enc)
}

fn dye(name: &str, s: &Sprite, maps: &Sprite, look: &PcLook) -> Sprite {
    let (lin, enc) = curves();
    let (was, now) = (ramp(name, &PcLook::default()), ramp(name, look));
    let paints = |part: Option<usize>| part.and_then(|p| look.0[p].body.map(|c| paint(c, p)));
    let [own, right] = parts_of(name).map(paints);
    let halves = parts_of(name)[1].is_some();
    let mut px = s.px.clone();
    for (y, row) in (s.y..).zip(px.chunks_exact_mut(s.w.max(1) as usize)) {
        if !(maps.y..maps.y + maps.h).contains(&y) {
            continue;
        }
        for (x, p) in (s.x..).zip(row) {
            if p[3] == 0 || !(maps.x..maps.x + maps.w).contains(&x) {
                continue;
            }
            let [root, t, e, _] = maps.px[((y - maps.y) * maps.w + x - maps.x) as usize];
            let body = if halves && t > 127 { &right } else { &own };
            let shine = (f32::from(root) / 255.0).powi(2);
            let lit = shine > 0.0004;
            if !lit && (body.is_none() || e <= 4) {
                continue;
            }
            let alpha = f32::from(p[3]);
            let mut c = [0, 1, 2].map(|i| lin[(f32::from(p[i]) * 255.0 / alpha).round().min(255.0) as usize]);
            if lit {
                let old = was[t as usize];
                c = [0, 1, 2].map(|i| (c[i] - shine * old[i]).max(0.0));
                c = without_cast(c, shine);
            }
            if let Some((shades, gloss)) = body.as_ref().filter(|_| e > 4) {
                let k = (f32::from(e) / 40.0).min(1.0) * (1.0 - shine);
                c = [0, 1, 2].map(|i| c[i] * (1.0 - k + k * gloss) + shades[e as usize][i] * k);
            }
            if lit {
                c = [0, 1, 2].map(|i| c[i] + shine * now[t as usize][i]);
            }
            for i in 0..3 {
                p[i] = (enc[(c[i] * 4096.0).min(4096.0) as usize] * alpha / 255.0).round() as u8;
            }
        }
    }
    Sprite { px, ..*s }
}

/// White parts in a cold light.
#[cfg(test)]
pub fn snow() -> PcLook {
    PcLook([Paint { on: true, light: [Rgb([201, 241, 255]), Rgb([63, 139, 255])], body: Some(Rgb([241; 3])) }; 4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::pclook::{of_eye, BLACK};
    use opti_core::settings::EYES;

    const NAMES: [&str; 20] = [
        "cpu",
        "rad",
        "tube0",
        "tube1",
        "tank",
        "tank_top",
        "gpu",
        "gpu_on",
        "ram",
        "ram_on",
        "board",
        "nvme",
        "fan_rad_s3",
        "lap",
        "lcool",
        "lcool_on",
        "lram",
        "lram_on",
        "lnvme",
        "lbat_on",
    ];

    fn dyes() -> &'static Dyes {
        static DYES: OnceLock<Dyes> = OnceLock::new();
        DYES.get_or_init(|| Dyes::load(NAMES.map(String::from).to_vec(), 13.0))
    }

    #[test]
    fn every_map_belongs_to_a_layer_and_lies_on_it() {
        for (name, head) in &file().0 {
            assert!(part_of(name).is_some(), "{name}");
            let [x, y, w, h] = super::super::layers::frame(name).map(|v| (v * super::super::layers::K).round() as i32);
            let [a, b, c, d] = head.at;
            assert!(a >= x - 1 && b >= y - 1 && a + c <= x + w + 1 && b + d <= y + h + 1, "{name}");
        }
    }

    #[test]
    fn the_usual_look_is_the_layers_themselves() {
        let d = dyes();
        let same = d.layers(&PcLook::default(), None);
        for name in NAMES {
            assert!(Arc::ptr_eq(&same.sprites[name], &d.plain.sprites[name]), "{name}");
        }
    }

    /// Taking the light off and laying the same one back changes next to nothing.
    #[test]
    fn a_new_body_leaves_the_light_as_it_was() {
        let d = dyes();
        for (name, most) in [
            ("fan_rad_s3", 12.0),
            ("gpu", 3.0),
            ("board", 3.0),
            ("tube1", 3.0),
            ("tank", 12.0),
            ("lap", 3.0),
            ("lcool", 3.0),
            ("lram", 3.0),
        ] {
            let s = d.plain.get(name);
            let same = dye(name, s, &d.maps[name], &PcLook::default());
            let off = s.px.iter().zip(&same.px).map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0));
            let mean = off.clone().map(f32::from).sum::<f32>() / s.px.len() as f32;
            assert!(mean < most, "{name}: {mean}");
        }
    }

    #[test]
    fn every_look_colours_its_layers_only() {
        let d = dyes();
        for (id, look) in EYES.map(|id| (id, of_eye(id))).into_iter().skip(1).chain([("snow", snow())]) {
            let new = d.layers(&look, None);
            for name in NAMES {
                let (a, b) = (d.plain.get(name), new.get(name));
                assert!(a.px != b.px, "{id}: {name}");
                assert!(a.px.iter().zip(&b.px).all(|(a, b)| a[3] == b[3]), "{id}: {name} keeps its shape");
                assert!(b.px.iter().all(|p| p[..3].iter().all(|c| *c <= p[3].saturating_add(1))), "{id}: {name}");
            }
        }
    }

    #[test]
    fn only_what_has_changed_is_dyed_again() {
        let d = dyes();
        let mut look = snow();
        let first = d.layers(&look, None);
        look.0[GPU].body = Some(Rgb([200, 30, 30]));
        let second = d.layers(&look, Some((&first, &snow())));
        for name in NAMES {
            let same = Arc::ptr_eq(&first.sprites[name], &second.sprites[name]);
            // The level strip only shines.
            assert_eq!(same, !matches!(name, "gpu" | "lcool"), "{name}");
        }
        // A new body does not touch the fans, their light falls on the board too.
        let mut body = PcLook::default();
        body.0[COOLER].body = Some(Rgb([255; 3]));
        assert!(Arc::ptr_eq(&d.layers(&body, None).sprites["fan_rad_s3"], &d.plain.sprites["fan_rad_s3"]));
        look.0[COOLER].on = false;
        let third = d.layers(
            &look,
            Some((&second, &{
                let mut l = look;
                l.0[COOLER].on = true;
                l
            })),
        );
        assert!(!Arc::ptr_eq(&second.sprites["board"], &third.sprites["board"]));
    }

    /// Half of the close-up is lit and half of it is a body: each takes its own colour and no other.
    #[test]
    fn the_close_up_takes_the_colours_of_the_look() {
        let red = lamp(&Paint::default(), false, 0.0).map(|v| encoded(v) as u8);
        let px = [[red[0], red[1], red[2], 255], [20, 22, 28, 255], [20, 22, 28, 255], [9, 9, 9, 0]].map(|p| [p; 2]);
        let mut maps = vec![0; 10 * 4];
        (maps[2 * 4], maps[4 * 4]) = (255, 0);
        (maps[5 * 4 + 1], maps[6 * 4 + 1]) = (200, 255);
        let mut look = PcLook::default();
        look.0[RAM].light = [Rgb([0, 255, 0]); 2];
        look.0[COOLER].body = Some(Rgb([250; 3]));
        // Two lines, as the maps are half the size.
        let mut whole: Vec<u8> = px.as_flattened().as_flattened().repeat(2);
        close_up(&mut whole, 8, &maps, &look);
        let new = whole.chunks_exact(4).collect::<Vec<_>>();
        assert!(new[0][1] > 200 && new[0][0] < 60, "{:?}", new[0]);
        assert!(new[2][..3].iter().all(|v| *v > 120), "{:?}", new[2]);
        assert_eq!((new[4], new[6]), (&[20, 22, 28, 255][..], &[9, 9, 9, 0][..]));
        assert_eq!(new[0], new[8]);
    }

    #[test]
    fn a_white_body_is_light_and_a_dead_fan_is_dark() {
        let d = dyes();
        let mean = |s: &Sprite| {
            let seen: Vec<_> = s.px.iter().filter(|p| p[3] > 250).collect();
            seen.iter().map(|p| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])).sum::<f32>() / seen.len() as f32
        };
        let snow = d.layers(&snow(), None);
        let (light, dark) = (mean(snow.get("cpu")), mean(d.plain.get("cpu")));
        assert!(light > dark * 2.0, "{light} {dark}");
        let mut black = PcLook::default();
        black.0[RAM].body = Some(BLACK);
        let (black, pied) = (mean(d.layers(&black, None).get("ram")), mean(d.plain.get("ram")));
        assert!(black < pied * 0.7, "{black} {pied}");
        let mut quiet = PcLook::default();
        quiet.0.iter_mut().for_each(|part| part.on = false);
        let quiet = d.layers(&quiet, None);
        assert!(mean(quiet.get("fan_rad_s3")) < mean(d.plain.get("fan_rad_s3")) / 2.0);
    }
}
