//! Генератор знака «погляд униз» (`docs/design/logo-variants`, варіант 1): два `.ico` (світла й темна плитка), `eye.svg`, `preview.png`.
//!
//! Запуск (з кореня репозиторію; шлях із кирилицею ламає лінкер, тому окрема тека збірки):
//!   set CARGO_TARGET_DIR=%LOCALAPPDATA%\opti-icongen
//!   cargo run --release --manifest-path tools/icongen/Cargo.toml
use resvg::{tiny_skia, usvg};
use std::{fs, path::Path};

const SIZES: [u32; 10] = [16, 20, 24, 28, 32, 40, 48, 56, 64, 256];
/// (плитка від кута до кута, око): світла — для світлої теми, темна — для темної й для exe.
type Tile = ([&'static str; 2], &'static str);
const LIGHT: Tile = (["#f6f7ff", "#cdd4fb"], "#222144");
const DARK: Tile = (["#5259d6", "#1b1750"], "#ffffff");

/// SVG плитки з оком; око накреслено в полі 40 × 40 і має ширину 36.
fn svg(size: u32, ([from, to], ink): Tile) -> String {
    // У дрібних розмірах око займає більше плитки, а зіниця менша, щоб темне кільце довкола неї не злилося.
    let t = ((f64::from(size) - 16.0) / 32.0).clamp(0.0, 1.0);
    let (scale, pupil) = ((0.82 - 0.17 * t) * 64.0 / 36.0, 3.7 + 0.5 * t);
    let circle = |y: f64, r: f64| format!("M{} {y}A{r} {r} 0 1 0 {} {y}A{r} {r} 0 1 0 {} {y}Z", 20.0 - r, 20.0 + r, 20.0 - r);
    let (iris, pupil) = (circle(22.6, 8.0), circle(24.0, pupil));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 64 64"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop stop-color="{from}"/><stop offset="1" stop-color="{to}"/></linearGradient></defs><rect width="64" height="64" rx="14.08" fill="url(#g)"/><path transform="translate(32 32) scale({scale}) translate(-20 -20)" fill="{ink}" fill-rule="evenodd" d="M2 20C8 10.5 13.5 7.5 20 7.5S32 10.5 38 20C32 29.5 26.5 32.5 20 32.5S8 29.5 2 20Z{iris}{pupil}"/></svg>"#
    )
}

fn render(size: u32, tile: Tile) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(&svg(size, tile), &usvg::Options::default()).expect("SVG");
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("pixmap");
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    pixmap
}

fn ico(tile: Tile) -> Vec<u8> {
    let images: Vec<Vec<u8>> = SIZES
        .iter()
        .map(|&s| {
            let pm = render(s, tile);
            if s == 256 {
                return pm.encode_png().expect("png");
            }
            // 32-бітний BMP (DIB): знизу вгору, BGRA без премноження, далі маска AND (усе 0 — альфа головна).
            let mut d = Vec::new();
            d.extend_from_slice(&40u32.to_le_bytes());
            d.extend_from_slice(&s.to_le_bytes());
            d.extend_from_slice(&(s * 2).to_le_bytes());
            d.extend_from_slice(&1u16.to_le_bytes()); // площини
            d.extend_from_slice(&32u16.to_le_bytes()); // біти на піксель
            d.extend_from_slice(&[0; 24]); // без стиснення, решта полів нулі
            for y in (0..s).rev() {
                for x in 0..s {
                    let p = pm.pixel(x, y).expect("pixel").demultiply();
                    d.extend_from_slice(&[p.blue(), p.green(), p.red(), p.alpha()]);
                }
            }
            d.extend(std::iter::repeat_n(0u8, (s.div_ceil(32) * 4 * s) as usize));
            d
        })
        .collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len();
    for (&s, img) in SIZES.iter().zip(&images) {
        out.extend_from_slice(&[(s % 256) as u8, (s % 256) as u8, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    images.iter().for_each(|i| out.extend_from_slice(i));
    out
}

/// Накладає піксельну карту (без згладжування) у `scale` разів більшу на полотно.
fn blit(canvas: &mut tiny_skia::Pixmap, src: &tiny_skia::Pixmap, x0: u32, y0: u32, scale: u32) {
    let (w, h) = (canvas.width(), canvas.height());
    for y in 0..src.height() * scale {
        for x in 0..src.width() * scale {
            let (cx, cy) = (x0 + x, y0 + y);
            if cx >= w || cy >= h {
                continue;
            }
            let s = src.pixel(x / scale, y / scale).expect("src");
            let d = canvas.pixel(cx, cy).expect("dst");
            let inv = 255 - u32::from(s.alpha());
            let mix = |s: u8, d: u8| (u32::from(s) + u32::from(d) * inv / 255).min(255) as u8;
            let c = tiny_skia::PremultipliedColorU8::from_rgba(mix(s.red(), d.red()), mix(s.green(), d.green()), mix(s.blue(), d.blue()), 255)
                .expect("color");
            canvas.pixels_mut()[(cy * w + cx) as usize] = c;
        }
    }
}

/// Усі розміри обох плиток: у натуральну величину й ×8 (до 64 — 256 ×8 було б завелике) на двох тлах.
fn preview() -> tiny_skia::Pixmap {
    let pad = 24;
    let big: Vec<u32> = SIZES.iter().copied().filter(|&s| s <= 64).collect();
    let row1: u32 = SIZES.iter().map(|s| s + pad).sum::<u32>() + pad;
    let row8: u32 = big.iter().map(|s| s * 8 + pad).sum::<u32>() + pad;
    let width = row1.max(row8);
    let block = pad + 256 + pad + 64 * 8 + pad; // 1:1, потім ×8
    let height = block * 4; // два тла × дві плитки
    let mut canvas = tiny_skia::Pixmap::new(width, height).expect("canvas");
    let mut top = 0;
    for bg in [[0x0b, 0x0b, 0x0c], [0xe9, 0xe9, 0xeb]] {
        for tile in [LIGHT, DARK] {
            let rect = tiny_skia::Rect::from_xywh(0.0, top as f32, width as f32, block as f32).expect("rect");
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(bg[0], bg[1], bg[2], 255);
            canvas.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
            let mut x = pad;
            for &s in &SIZES {
                blit(&mut canvas, &render(s, tile), x, top + pad, 1);
                x += s + pad;
            }
            let mut x = pad;
            for &s in &big {
                blit(&mut canvas, &render(s, tile), x, top + pad + 256 + pad, 8);
                x += s * 8 + pad;
            }
            top += block;
        }
    }
    canvas
}

fn main() {
    let assets = Path::new("crates/opti-app/assets");
    let logo = Path::new("docs/design/logo");
    fs::create_dir_all(assets).expect("assets");
    fs::create_dir_all(logo).expect("logo");
    fs::write(assets.join("eye-tile-light.ico"), ico(LIGHT)).expect("ico");
    fs::write(assets.join("eye-tile-dark.ico"), ico(DARK)).expect("ico");
    fs::write(logo.join("eye.svg"), svg(256, DARK)).expect("svg");
    preview().save_png(logo.join("preview.png")).expect("png");
}
