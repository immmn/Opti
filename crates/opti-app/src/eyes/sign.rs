use super::*;
use std::borrow::Cow;

/// A transparent menu sign. Choose the simplified cut by the physical icon size.
pub fn sign(id: &str, size: u32, dark: bool) -> Option<Pixmap> {
    let i = index(id)?;
    let mut pm = Pixmap::new(size, size)?;
    draw(&mut pm, i, dark, 1., 2);
    Some(pm)
}

/// The sign as it takes shape: 0 — the lids, 1 — with the iris, 2 — with the star.
pub(super) fn stage(i: usize, size: u32, dark: bool, stage: usize) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("not empty");
    draw(&mut pm, i, dark, 1., stage);
    pm
}

fn draw(pm: &mut Pixmap, i: usize, dark: bool, scale: f32, stage: usize) {
    let data = ART[i].split_once("sign ").expect("sign").1;
    let mut lines = data.lines();
    let (color, glow) = lines.next().expect("colours").split_once(' ').expect("glow");
    let [menu, white, tray, slit, tail, star] = std::array::from_fn(|_| lines.next().expect("sign path"));
    let size = pm.width();
    let large = size > 24;
    let r = if large { 20. } else { 8. };
    let half = size as f32 / 2.;
    let k = scale * half / r;
    let center = Transform::from_translate(half, half).pre_scale(k, k);
    let offset = center.pre_translate(-r, -r);
    let detail = if large { center } else { center.pre_scale(0.4, 0.4) };
    let mut fill = |d: &str, c: &str, ts| draw_path(pm, &path(d), &solid(c), 0., ts);
    let (outer, inner) = if large { (menu, white) } else { (tray, slit) };
    if i == 5 {
        let outline = if dark { "ffffff" } else { "000000" };
        fill(outer, outline, offset);
        fill(inner, if dark { "777777" } else { "ffffff" }, offset);
        if size > 16 {
            fill(tail, outline, detail.pre_translate(-20., -20.));
        }
        if stage == 0 {
            return;
        }
        fill("M -8 -3 L -3 -8 L 3 -8 L 8 -3 L 8 3 L 3 8 L -3 8 L -8 3 Z", color, detail);
        if large {
            fill(
                "M -7 0 L -3 -7 L -4 -2 L 1 -7 L 7 -2 L 2 -3 L 7 1 L 3 7 L 4 2 L -1 7 L -7 2 L -2 3 Z",
                "888888",
                detail,
            );
        }
        if stage == 1 {
            return;
        }
        fill("M 0 -7 L 2.3 -2.3 L 7 0 L 2.3 2.3 L 0 7 L -2.3 2.3 L -7 0 L -2.3 -2.3 Z", "ffffff", detail);
        return;
    }
    fill(outer, if dark { "f4faff" } else { "10243f" }, offset);
    fill(inner, if dark { "162337" } else { "ffffff" }, offset);
    let accent = if dark { glow } else { color };
    if large {
        fill(tail, accent, offset);
    }
    if stage == 0 {
        return;
    }
    let circle = PathBuilder::from_circle(0., 0., if large { 8. } else { 3.1 }).expect("pupil");
    draw_path(pm, &circle, &solid(color), 0., center);
    if large {
        draw_path(
            pm,
            &path("M -8 1 L -6 -5 L -4 -5 L 0 -9 L 4 -6 L 7 -5 L 9 1 L 5 6 L 0 9 L -5 6 Z"),
            &solid(color),
            0.,
            center,
        );
        draw_path(
            pm,
            &path("M -7 0 L -2 -2 L -4 -6 L 0 -2 L 4 -6 L 2 -1 L 7 1 L 2 2 L 0 7 L -2 2 Z"),
            &solid(glow),
            0.,
            center,
        );
    }
    if size == 24 {
        draw_path(pm, &path("M -2.8 0 C -2.8 -1.55 -1.55 -2.8 0 -2.8 Q 1.2 -2.8 2 -2"), &solid(glow), 0.7, center);
        draw_path(pm, &path(tail), &solid(accent), 0., detail.pre_translate(-20., -20.));
    }
    if stage == 1 {
        return;
    }
    if large || size == 24 {
        let scale = if large { 0.126 } else { 0.068 };
        draw_path(pm, &path(star), &solid("ffffff"), 0., center.pre_scale(scale, scale));
    } else {
        draw_path(
            pm,
            &path("M 0 -2.5 L 0.7 -0.7 L 2.3 0 L 0.7 0.7 L 0 2.5 L -0.7 0.7 L -2.3 0 L -0.7 -0.7 Z"),
            &solid("ffffff"),
            0.,
            center,
        );
    }
}

fn solid(hex: &str) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(color(hex)), ..Default::default() }
}

/// Windows reads each size as a 32-bit DIB with straight BGRA, bottom row first.
pub fn icon(id: &str, dark: bool) -> Cow<'static, [u8]> {
    let Some(i) = index(id) else {
        return Cow::Borrowed(opti_win::winicon::for_theme(!dark, crate::ICONS));
    };
    let sizes = [16u32, 20, 24, 28, 32, 40, 48, 56, 64, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    ico.resize(6 + 16 * sizes.len(), 0);
    // Same 22% corners and inset as tools/icongen.
    let tile = path(
        "M 22 0 L 78 0 C 90.15 0 100 9.85 100 22 L 100 78 C 100 90.15 90.15 100 78 100
         L 22 100 C 9.85 100 0 90.15 0 78 L 0 22 C 0 9.85 9.85 0 22 0 Z",
    );
    let paint = solid(if dark { "111112" } else { "f4f4f5" });
    for (j, size) in sizes.into_iter().enumerate() {
        let mut pm = Pixmap::new(size, size).expect("icon size");
        let k = size as f32 / 100.;
        draw_path(&mut pm, &tile, &paint, 0., Transform::from_scale(k, k));
        draw(&mut pm, i, dark, 0.72, 2);
        let start = ico.len();
        for field in [40, size, size * 2, 1 | (32 << 16), 0, 0, 0, 0, 0, 0] {
            ico.extend(field.to_le_bytes());
        }
        for row in pm.pixels().chunks_exact(size as usize).rev() {
            for p in row {
                let c = p.demultiply();
                ico.extend([c.blue(), c.green(), c.red(), c.alpha()]);
            }
        }
        ico.resize(ico.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
        let entry = 6 + j * 16;
        let len = (ico.len() - start) as u32;
        ico[entry..entry + 8].copy_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico[entry + 8..entry + 12].copy_from_slice(&len.to_le_bytes());
        ico[entry + 12..entry + 16].copy_from_slice(&(start as u32).to_le_bytes());
    }
    Cow::Owned(ico)
}
