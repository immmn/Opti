//! Drawing into a rectangle of the scene: sprites, lines, soft discs. All points are counted from the
//! scene picture's top left corner, whatever part of it the rectangle covers.

use super::layers::Sprite;

/// Left, top, right, bottom.
pub type Area = [i32; 4];

pub fn union(a: Area, b: Area) -> Area {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

pub fn cross(a: Area, b: Area) -> Area {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

pub fn is_empty(a: Area) -> bool {
    a[0] >= a[2] || a[1] >= a[3]
}

pub fn size(a: Area) -> i32 {
    if is_empty(a) {
        0
    } else {
        (a[2] - a[0]) * (a[3] - a[1])
    }
}

/// How much of a pixel to paint, 0–256.
pub const FULL: u32 = 256;

pub fn cover(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * FULL as f32) as u32
}

pub struct View<'a> {
    pub area: Area,
    pub px: &'a mut [[u8; 3]],
}

impl View<'_> {
    fn row(&mut self, y: i32, from: i32, to: i32) -> &mut [[u8; 3]] {
        let start = (y - self.area[1]) * (self.area[2] - self.area[0]) - self.area[0];
        &mut self.px[(start + from) as usize..(start + to) as usize]
    }

    /// Lays a sprite with its origin at `at`; `cover` says how much of each pixel, inside `within`.
    pub fn paint(&mut self, s: &Sprite, at: [i32; 2], within: Area, cover: impl Fn(i32, i32) -> u32) {
        let (left, top) = (at[0] + s.x, at[1] + s.y);
        let a = cross(cross(self.area, within), [left, top, left + s.w, top + s.h]);
        if is_empty(a) {
            return;
        }
        for y in a[1]..a[3] {
            let from = (y - top) * s.w - left;
            let source = &s.px[(from + a[0]) as usize..(from + a[2]) as usize];
            for ((x, d), p) in (a[0]..).zip(self.row(y, a[0], a[2])).zip(source) {
                if p[3] == 0 {
                    continue;
                }
                let k = cover(x, y);
                let keep = 255 - ((u32::from(p[3]) * k) >> 8);
                for i in 0..3 {
                    // The sum passes 255 by a rounding step at most.
                    d[i] = (((u32::from(p[i]) * k) >> 8) + (u32::from(d[i]) * keep + 127) / 255).min(255) as u8;
                }
            }
        }
    }

    /// Lays a sprite whose light is partly out: `power` of the way from `off` to `lit`, two pictures of the
    /// same shape.
    pub fn glow(
        &mut self,
        [lit, off]: [&Sprite; 2],
        power: f32,
        at: [i32; 2],
        within: Area,
        cover: impl Fn(i32, i32) -> u32,
    ) {
        let k = self::cover(power);
        if k == FULL || off.px.len() != lit.px.len() {
            return self.paint(lit, at, within, cover);
        }
        if k == 0 {
            return self.paint(off, at, within, cover);
        }
        let (left, top) = (at[0] + lit.x, at[1] + lit.y);
        let a = cross(cross(self.area, within), [left, top, left + lit.w, top + lit.h]);
        for y in a[1]..a[3] {
            if is_empty(a) {
                return;
            }
            let from = (y - top) * lit.w - left;
            let line = (from + a[0]) as usize..(from + a[2]) as usize;
            let source = lit.px[line.clone()].iter().zip(&off.px[line]);
            for ((x, d), (p, q)) in (a[0]..).zip(self.row(y, a[0], a[2])).zip(source) {
                if p[3] == 0 {
                    continue;
                }
                let part = cover(x, y);
                let keep = 255 - ((u32::from(p[3]) * part) >> 8);
                for i in 0..3 {
                    let v = (u32::from(p[i]) * k + u32::from(q[i]) * (FULL - k)) >> 8;
                    d[i] = (((v * part) >> 8) + (u32::from(d[i]) * keep + 127) / 255).min(255) as u8;
                }
            }
        }
    }

    pub fn over(&mut self, s: &Sprite, at: [i32; 2], alpha: f32) {
        let k = cover(alpha);
        if k > 0 {
            self.paint(s, at, self.area, |_, _| k);
        }
    }

    /// Gives every pixel of `within` with its place.
    /// Puts ready pixels into row `y` from column `x` on, as much of them as is in the area.
    pub fn copy(&mut self, y: i32, x: i32, px: &[[u8; 3]]) {
        let [x0, y0, x1, y1] = self.area;
        let (from, to) = (x.max(x0), (x + px.len() as i32).min(x1));
        if (y0..y1).contains(&y) && from < to {
            self.row(y, from, to).copy_from_slice(&px[(from - x) as usize..(to - x) as usize]);
        }
    }

    pub fn each(&mut self, within: Area, mut f: impl FnMut(i32, i32, &mut [u8; 3])) {
        let a = cross(self.area, within);
        if is_empty(a) {
            return;
        }
        for y in a[1]..a[3] {
            for (x, d) in (a[0]..).zip(self.row(y, a[0], a[2])) {
                f(x, y, d);
            }
        }
    }

    /// Mixes a colour into the pixels of `within`; `alpha` gives its strength at a pixel's centre.
    pub fn tint(&mut self, within: Area, color: [f32; 3], alpha: impl Fn(f32, f32) -> f32) {
        let a = cross(self.area, within);
        if is_empty(a) {
            return;
        }
        for y in a[1]..a[3] {
            for (x, d) in (a[0]..).zip(self.row(y, a[0], a[2])) {
                let k = alpha(x as f32 + 0.5, y as f32 + 0.5);
                if k > 0.0 {
                    for i in 0..3 {
                        let v = f32::from(d[i]);
                        d[i] = (v + (color[i] - v) * k + 0.5) as u8;
                    }
                }
            }
        }
    }

    /// A straight stroke with smooth sides and flat ends.
    pub fn stroke(&mut self, [a, b]: [[f32; 2]; 2], width: f32, color: [f32; 3], alpha: f32) {
        let (dx, dy, r) = (b[0] - a[0], b[1] - a[1], width / 2.0 + 0.5);
        let square = dx * dx + dy * dy;
        if square == 0.0 {
            return;
        }
        let length = square.sqrt();
        let low = |i: usize| (a[i].min(b[i]) - r).floor() as i32;
        let high = |i: usize| (a[i].max(b[i]) + r).ceil() as i32;
        self.tint([low(0), low(1), high(0), high(1)], color, |x, y| {
            let (px, py) = (x - a[0], y - a[1]);
            if !(0.0..1.0).contains(&((px * dx + py * dy) / square)) {
                return 0.0;
            }
            (r - (px * dy - py * dx).abs() / length).clamp(0.0, 1.0) * alpha
        });
    }
}

/// How much of a pixel lies inside a convex outline whose corners go clockwise on screen.
pub fn inside(corners: &[[f32; 2]], x: f32, y: f32) -> f32 {
    let mut least = 1.0f32;
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length > 0.0 {
            least = least.min(((y - a[1]) * dx - (x - a[0]) * dy) / length + 0.5);
        }
    }
    least.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(alpha: u8) -> Sprite {
        Sprite { x: 0, y: 0, w: 4, h: 4, px: vec![[alpha; 4]; 16] }
    }

    #[test]
    fn a_view_of_a_part_draws_the_same_pixels() {
        let mut whole = vec![[10u8, 20, 30]; 100];
        let mut part = vec![[10u8, 20, 30]; 12];
        let at = [3, 2];
        View { area: [0, 0, 10, 10], px: &mut whole }.over(&sprite(200), at, 0.7);
        View { area: [4, 3, 8, 6], px: &mut part }.over(&sprite(200), at, 0.7);
        for y in 3..6 {
            assert_eq!(whole[y * 10 + 4..y * 10 + 8], part[(y - 3) * 4..(y - 3) * 4 + 4]);
        }
    }

    #[test]
    fn drawing_outside_is_cut_off() {
        let mut px = vec![[0u8; 3]; 9];
        let mut view = View { area: [0, 0, 3, 3], px: &mut px };
        view.over(&sprite(255), [-2, -2], 1.0);
        view.over(&sprite(255), [50, 0], 1.0);
        view.stroke([[-20.0, 1.5], [40.0, 1.5]], 1.0, [9.0; 3], 1.0);
        assert_eq!(px[0], [255; 3]);
        assert_eq!(px[5], [9; 3]);
        assert_eq!(px[8], [0; 3]);
    }

    #[test]
    fn an_outline_knows_its_inside() {
        let square = [[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0]];
        assert_eq!(inside(&square, 5.0, 5.0), 1.0);
        assert_eq!(inside(&square, 5.0, 1.0), 0.0);
        assert_eq!(inside(&square, 2.0, 5.0), 0.5);
    }
}
