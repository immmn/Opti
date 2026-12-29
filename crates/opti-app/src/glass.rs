//! Glass cards of the "Living PC" theme: the blurred backdrop behind the card, a white sheen, light on
//! the edges and a soft shadow, all in one image. The software renderer has neither blur nor shadows,
//! and an image that is drawn once is only copied later.
//!
//! Nothing is blurred here either: the backdrop itself draws its waves with soft edges (`Sky`).

use crate::backdrop::{grain, mix, rgb, smooth, Rgb, Sky};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Room for the shadow around the card, in logical pixels. In the image it is
/// `(MARGIN * scale).round()` physical pixels on every side; the image goes that much further out.
pub const MARGIN: f32 = 36.0;

/// How the glass looks in one mode. Lengths are logical pixels, alphas `0.0..=1.0`.
struct Look {
    /// The backdrop seen through the glass: CSS `saturate` and `brightness`.
    saturate: f32,
    brightness: f32,
    /// The white sheen: alpha at the start, at `sheen_middle` of the way and at the end.
    sheen: [f32; 3],
    sheen_middle: f32,
    /// White light along the inner edge: at the top left and at the bottom right.
    light: [f32; 2],
    /// Colour of the shadow and of the 1 px line around the card.
    shade: Rgb,
    line: f32,
    shadow: f32,
    shadow_drop: f32,
    shadow_blur: f32,
}

const DAY: Look = Look {
    saturate: 1.5,
    brightness: 1.0,
    sheen: [0.82, 0.56, 0.72],
    sheen_middle: 0.5,
    light: [1.0, 0.7],
    shade: rgb(0x1b4568),
    line: 0.1,
    shadow: 0.16,
    shadow_drop: 12.0,
    shadow_blur: 30.0,
};
const NIGHT: Look = Look {
    saturate: 1.4,
    brightness: 0.62,
    sheen: [0.2, 0.07, 0.13],
    sheen_middle: 0.45,
    light: [0.47, 0.24],
    shade: rgb(0x020c24),
    line: 0.0,
    shadow: 0.35,
    shadow_drop: 14.0,
    shadow_blur: 34.0,
};

/// Width of the light along the inner edge: at the top left and at the bottom right.
const LIGHT_WIDTH: [f32; 2] = [1.5, 1.0];
/// Direction of the sheen, as in `linear-gradient(150deg, …)`: from the top left down.
const SHEEN_DEG: f32 = 150.0;
/// Blur of the backdrop behind the glass (CSS `blur`, the standard deviation of a Gaussian).
const BLUR: f32 = 22.0;
/// A smoothstep this many standard deviations wide has the shape of a Gaussian edge.
const EDGE_WIDTH: f32 = 4.0;

/// A glass card for the rectangle `area` (x, y, width, height in physical pixels of the window, each
/// rounded to whole ones) with its shadow. `radius` is logical. The image is larger than the card,
/// see `MARGIN`.
pub fn plate(window: (u32, u32), area: [f32; 4], radius: f32, scale: f32, dark: bool) -> Image {
    Image::from_rgba8_premultiplied(pixels(window, area, radius, scale, dark))
}

fn pixels(window: (u32, u32), area: [f32; 4], radius: f32, scale: f32, dark: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let look = if dark { &NIGHT } else { &DAY };
    let shade = if dark { look.shade } else { crate::backdrop::shade() };
    let [left, top, w, h] = area.map(|v| v.round() as i32);
    let (w, h) = (w.max(1), h.max(1));
    let margin = (MARGIN * scale).round() as i32;
    let sky = Sky::new(window.0.max(1), window.1.max(1), dark, left, w as u32, BLUR * EDGE_WIDTH * scale);

    let half = (w as f32 / 2.0, h as f32 / 2.0);
    let narrow = half.0.min(half.1);
    let radius = (radius * scale).min(narrow);
    // CSS `box-shadow` blurs with half its length as the deviation; a blur also rounds the corners more.
    let deviation = look.shadow_blur / 2.0 * scale;
    let shadow_radius = (radius + deviation).min(narrow);
    let shadow_step = 1.0 / (EDGE_WIDTH * deviation);
    let light_step = 1.0 / (2.0 * scale);
    let [light_a, light_b] = LIGHT_WIDTH.map(|v| v * scale);
    let fade = margin as f32 / 2.0;

    let (sin, cos) = SHEEN_DEG.to_radians().sin_cos();
    let length = w as f32 * sin.abs() + h as f32 * cos.abs();
    let (gray, own) = ((1.0 - look.saturate) * look.brightness, look.saturate * look.brightness);

    let (width, height) = (w + 2 * margin, h + 2 * margin);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width as u32, height as u32);
    for (row, line) in buffer.make_mut_slice().chunks_exact_mut(width as usize).enumerate() {
        let row = row as i32;
        // Measured from the middle of the card.
        let y = (row - margin) as f32 + 0.5 - half.1;
        for (col, out) in line.iter_mut().enumerate() {
            let col = col as i32;
            let x = (col - margin) as f32 + 0.5 - half.0;
            let d = distance(x, y, half, radius);
            let card = (0.5 - d).clamp(0.0, 1.0);

            // Around the card: the line over the shadow, premultiplied. The shadow is wider than the
            // margin, so it also fades out towards the end of the image.
            let (mut color, mut alpha) = ([0.0; 3], 0.0);
            if card < 1.0 {
                let blurred =
                    smooth(0.5 - distance(x, y - look.shadow_drop * scale, half, shadow_radius) * shadow_step);
                let shadow = look.shadow * blurred * (1.0 - smooth(d / fade - 1.0));
                let line = look.line * (0.5 + scale - d).clamp(0.0, 1.0);
                alpha = (line + shadow * (1.0 - line)) * (1.0 - card);
                color = shade.map(|v| v * alpha);
            }
            if card > 0.0 {
                let behind = sky.at((col - margin).clamp(0, w - 1) as usize, top + row - margin);
                let gray = (0.213 * behind[0] + 0.715 * behind[1] + 0.072 * behind[2]) * gray;
                let t = 0.5 + (x * sin - y * cos) / length;
                let [from, middle, to] = look.sheen;
                let sheen = if t < look.sheen_middle {
                    from + (middle - from) * t / look.sheen_middle
                } else {
                    middle + (to - middle) * (t - look.sheen_middle) / (1.0 - look.sheen_middle)
                };
                let mut glass = mix(behind.map(|v| (gray + v * own).clamp(0.0, 255.0)), WHITE, sheen);
                // Light falls on the inner edge only.
                if d > -4.0 * scale {
                    let edge = |shift: f32| smooth(0.5 + distance(x - shift, y - shift, half, radius) * light_step);
                    glass = mix(glass, WHITE, look.light[1] * edge(-light_b));
                    glass = mix(glass, WHITE, look.light[0] * edge(light_a));
                }
                for (under, over) in color.iter_mut().zip(glass) {
                    *under += over * card;
                }
                alpha += card;
            }
            let a = (alpha * 255.0 + 0.5) as u8;
            // A premultiplied channel is never above the alpha.
            let noise = 0.5 + grain(col, row);
            let [r, g, b] = color.map(|v| ((v + noise) as u8).min(a));
            *out = Rgba8Pixel { r, g, b, a };
        }
    }
    buffer
}

const WHITE: Rgb = [255.0; 3];

/// Signed distance from a point to the edge of a rounded box around zero (negative inside).
#[inline]
fn distance(x: f32, y: f32, half: (f32, f32), radius: f32) -> f32 {
    let (qx, qy) = (x.abs() - half.0 + radius, y.abs() - half.1 + radius);
    let corner = if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() } else { qx.max(qy) };
    corner - radius
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (u32, u32) = (1120, 752);

    #[test]
    fn the_shadow_ends_inside_the_image() {
        for dark in [false, true] {
            for scale in [1.0, 1.25, 2.0] {
                let image = pixels(WINDOW, [300.0, 200.0, 194.0, 104.0], 26.0, scale, dark);
                let margin = (MARGIN * scale) as usize;
                let (w, h) = (image.width() as usize, image.height() as usize);
                assert_eq!((w, h), (194 + 2 * margin, 104 + 2 * margin));
                let alpha = |x: usize, y: usize| image.as_slice()[y * w + x].a;
                assert!((0..w).all(|x| alpha(x, 0) == 0 && alpha(x, h - 1) == 0));
                assert!((0..h).all(|y| alpha(0, y) == 0 && alpha(w - 1, y) == 0));
                // The shadow falls down: none to speak of above the card, some below; the card is opaque.
                assert!(alpha(w / 2, h - margin + 4) > alpha(w / 2, margin - 5));
                assert_eq!(alpha(w / 2, h / 2), 255);
                assert!(alpha(margin, margin) < 255, "the corner is round");
                assert!(image.as_slice().iter().all(|p| p.r <= p.a && p.g <= p.a && p.b <= p.a));
            }
        }
    }

    #[test]
    fn any_area_gives_an_image() {
        let size = |area| {
            let image = pixels(WINDOW, area, 28.0, 1.0, false);
            (image.width() - 72, image.height() - 72)
        };
        assert_eq!(size([10.4, 20.6, 193.4, 103.5]), (193, 104));
        // Partly and fully outside the window, smaller than its corners, empty.
        assert_eq!(size([1000.0, 700.0, 301.0, 99.0]), (301, 99));
        assert_eq!(size([-50.0, -50.0, 101.0, 101.0]), (101, 101));
        assert_eq!(size([5000.0, -900.0, 7.0, 3.0]), (7, 3));
        assert_eq!(size([0.0, 0.0, 0.0, 0.0]), (1, 1));
    }
}
