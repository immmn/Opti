//! Шари деталей: розпакування WebP, зменшення до пікселів екрана, складання в одну непрозору картинку.

use std::collections::HashMap;

/// Пікселів на одиницю сцени в готових шарах.
const K: f32 = 52.0;

/// Точка сцени → екран, в одиницях сцени.
pub fn iso(x: f32, y: f32, z: f32) -> [f32; 2] {
    [(x - y) * 0.707_106_8, (x + y) * 0.408_248_3 - z * 0.816_496_6]
}

/// Картинка з альфою (колір уже помножений на неї) і місце її лівого верхнього кута.
pub struct Sprite {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
}

/// Пікселі, у яких малюємо: власна картинка чи буфер, який покаже Slint.
pub struct View<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut [[u8; 3]],
}

impl Canvas {
    pub fn view(&mut self) -> View<'_> {
        View { w: self.w, h: self.h, px: &mut self.px }
    }
}

fn decode(bytes: &[u8]) -> (usize, usize, Vec<[u8; 4]>) {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).expect("WebP");
    let (w, h) = d.dimensions();
    let mut raw = vec![0; d.output_buffer_size().expect("розмір")];
    d.read_image(&mut raw).expect("пікселі");
    let px = if d.has_alpha() {
        raw.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
    } else {
        raw.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]).collect()
    };
    (w as usize, h as usize, px)
}

/// Зменшує `(sw, sh, src)` у `scale` разів із дробовим зсувом: середнє за площею.
fn shrink((sw, sh, src): &(usize, usize, Vec<[u8; 4]>), x: f32, y: f32, sx: f32, sy: f32) -> Sprite {
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let w = ((x + *sw as f32 * sx).ceil() as i32 - x0) as usize;
    let h = ((y + *sh as f32 * sy).ceil() as i32 - y0) as usize;
    // Межі джерела для кожного пікселя по одній осі: (індекс, вага)
    let axis = |n: usize, off: f32, s: f32, len: usize| -> Vec<Vec<(usize, f32)>> {
        (0..n)
            .map(|i| {
                let (a, b) = ((i as f32 - off) / s, (i as f32 + 1.0 - off) / s);
                (a.max(0.0) as usize..(b.ceil().max(0.0) as usize).min(len))
                    .map(|k| (k, ((b.min(k as f32 + 1.0) - a.max(k as f32)) * s).max(0.0)))
                    .collect()
            })
            .collect()
    };
    let (cols, rows) = (axis(w, x - x0 as f32, sx, *sw), axis(h, y - y0 as f32, sy, *sh));
    let mut px = Vec::with_capacity(w * h);
    for row in &rows {
        for col in &cols {
            let mut c = [0f32; 4];
            for &(j, wy) in row {
                for &(i, wx) in col {
                    let p = src[j * sw + i];
                    let a = p[3] as f32 * wx * wy;
                    for k in 0..3 {
                        c[k] += p[k] as f32 * a / 255.0;
                    }
                    c[3] += a;
                }
            }
            px.push(c.map(|v| v.round() as u8));
        }
    }
    Sprite { x: x0, y: y0, w, h, px }
}

impl View<'_> {
    /// Накладає картинку з непрозорістю `alpha`.
    pub fn over(&mut self, s: &Sprite, alpha: f32) {
        let k = (alpha * 256.0) as u32;
        for row in 0..s.h {
            let y = s.y + row as i32;
            if y < 0 || y as usize >= self.h {
                continue;
            }
            for col in 0..s.w {
                let x = s.x + col as i32;
                let p = s.px[row * s.w + col];
                if p[3] == 0 || x < 0 || x as usize >= self.w {
                    continue;
                }
                let d = &mut self.px[y as usize * self.w + x as usize];
                let keep = 255 - (p[3] as u32 * k >> 8);
                for i in 0..3 {
                    d[i] = ((p[i] as u32 * k >> 8) + d[i] as u32 * keep / 255).min(255) as u8;
                }
            }
        }
    }
}

pub struct Scene {
    /// Усе нерухоме, разом із тлом вікна.
    pub base: Canvas,
    pub sky: Canvas,
    /// Кадри вентилятора: вісім різких, вісім розмитих рухом.
    pub fan: Vec<Sprite>,
    /// Де в кадрі початок координат сцени і скільки пікселів в одиниці.
    pub origin: [f32; 2],
    pub unit: f32,
    /// Чи закриває піксель якась деталь.
    pub covered: Vec<bool>,
}

macro_rules! layers { ($($n:literal),*) => { [$(($n, include_bytes!(concat!("../assets/", $n, ".webp")).as_slice())),*] } }
static LAYERS: [(&str, &[u8]); 26] = layers!(
    "sh_board", "board", "sh_cpu", "sh_ram", "sh_gpu", "sh_nvme", "cpu", "ram", "gpu", "nvme", "fan_cpu_s0", "fan_cpu_s1",
    "fan_cpu_s2", "fan_cpu_s3", "fan_cpu_s4", "fan_cpu_s5", "fan_cpu_s6", "fan_cpu_s7", "fan_cpu_b0", "fan_cpu_b1",
    "fan_cpu_b2", "fan_cpu_b3", "fan_cpu_b4", "fan_cpu_b5", "fan_cpu_b6", "fan_cpu_b7"
);

impl Scene {
    /// `scale` — масштаб екрана; розмір і місце сцени — як у макеті (732 × 564 від точки 84, 62).
    pub fn new(places: &serde_json::Value, scale: f32) -> Scene {
        let px = |v: f32| (v * scale).round() as usize;
        let sky = decode(include_bytes!("../assets/sky.webp"));
        let (ww, wh) = (px(1120.0), px(752.0));
        let s = shrink(&sky, 0.0, 0.0, ww as f32 / sky.0 as f32, wh as f32 / sky.1 as f32);
        let sky = Canvas { w: ww, h: wh, px: (0..wh).flat_map(|y| s.px[y * s.w..][..ww].iter().map(|p| [p[0], p[1], p[2]])).collect() };
        let (left, top, w, h) = (px(84.0), px(62.0), px(732.0), px(564.0));
        let mut base = Canvas { w, h, px: (0..h).flat_map(|y| sky.px[(y + top) * ww + left..][..w].to_vec()).collect() };

        let unit = 25.6 * scale;
        let origin = [370.0 * scale, 140.0 * scale];
        let raw: HashMap<&str, _> = LAYERS.iter().map(|&(n, b)| (n, decode(b))).collect();
        let at = |n: &str, dx: f32| {
            let (m, o) = (&places[n], iso(dx, 0.0, 0.0));
            let m = |i: usize| m[i].as_f64().expect("місце шару") as f32;
            let f = unit / K;
            let r = &raw[n];
            shrink(r, origin[0] + o[0] * unit + m(0) * f, origin[1] + o[1] * unit + m(1) * f, f * m(2) / r.0 as f32, f * m(3) / r.1 as f32)
        };
        base.view().over(&at("sh_board", 0.0), 0.75);
        base.view().over(&at("board", 0.0), 1.0);
        let parts = [("cpu", 0.0), ("ram", 1.0), ("ram", 3.0), ("gpu", 0.0), ("nvme", 0.0), ("nvme", 2.0)];
        for (n, dx) in parts {
            base.view().over(&at(&format!("sh_{n}"), dx), 0.85);
        }
        let mut covered = vec![false; w * h];
        for (n, dx) in parts {
            let s = at(n, dx);
            for (i, p) in s.px.iter().enumerate() {
                let (x, y) = (s.x + (i % s.w) as i32, s.y + (i / s.w) as i32);
                if p[3] > 90 && x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    covered[y as usize * w + x as usize] = true;
                }
            }
            base.view().over(&s, 1.0);
        }
        let fan = (0..16).map(|i| at(&format!("fan_cpu_{}{}", if i < 8 { 's' } else { 'b' }, i % 8), 0.0)).collect();
        Scene { base, sky, fan, origin, unit, covered }
    }
}
