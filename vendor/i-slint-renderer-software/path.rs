// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! Path rendering support for the software renderer using zeno

use super::PhysicalRect;
use super::draw_functions::{PremultipliedRgbaColor, TargetPixel};
use alloc::vec;
use alloc::vec::Vec;
use zeno::{Cap, Fill, Join, Mask, Stroke, Style};

pub use zeno::Command;

/// Convert Slint's PathDataIterator to zeno's Command format
pub fn convert_path_data_to_zeno(
    path_data: i_slint_core::graphics::PathDataIterator,
    rotation: crate::RotationInfo,
    scale_factor: i_slint_core::lengths::ScaleFactor,
    offset: euclid::Vector2D<f32, i_slint_core::lengths::PhysicalPx>,
) -> Vec<Command> {
    use crate::Transform as _;
    use i_slint_core::lengths::LogicalPoint;
    use lyon_path::Event;
    let mut commands = Vec::new();

    let convert_point = |p| {
        let p = (LogicalPoint::from_untyped(p) * scale_factor + offset).transformed(rotation);
        zeno::Point::new(p.x, p.y)
    };

    for event in path_data.iter() {
        match event {
            Event::Begin { at } => {
                commands.push(Command::MoveTo(convert_point(at)));
            }
            Event::Line { to, .. } => {
                commands.push(Command::LineTo(convert_point(to)));
            }
            Event::Quadratic { ctrl, to, .. } => {
                commands.push(Command::QuadTo(convert_point(ctrl), convert_point(to)));
            }
            Event::Cubic { ctrl1, ctrl2, to, .. } => {
                commands.push(Command::CurveTo(
                    convert_point(ctrl1),
                    convert_point(ctrl2),
                    convert_point(to),
                ));
            }
            Event::End { close, .. } => {
                if close {
                    commands.push(Command::Close);
                }
            }
        }
    }

    commands
}

/// Opti: усе, від чого залежать команди фігури в `draw_path`. За рівних ключів команди ті самі.
#[cfg(feature = "std")]
#[derive(PartialEq)]
pub struct PathKey {
    pub elements: i_slint_core::graphics::PathData,
    pub fit: i_slint_core::items::ImageFit,
    pub stroke_width: f32,
    pub size: [f32; 2],
    pub viewbox: [f32; 4],
    pub scale: f32,
    pub frac: [f32; 2],
    pub rotation: (crate::RenderingRotation, [i16; 2]),
}

/// Opti: команди фігури з минулих кадрів, якщо ключ не змінився. Розбір рядка `commands` і
/// перетворення в `zeno` робилися для кожної фігури щокадру: на схемі «Мережа» бігунці щокадру
/// зачіпають рамку кожної лінії, хоч самі лінії не змінюються, — це була третина часу кадру.
/// `item` — адреса елемента; кеш скидається, коли записів більшає за 128 (зниклі елементи).
#[cfg(feature = "std")]
pub fn cached_commands(
    item: usize,
    key: PathKey,
    make: impl FnOnce() -> Option<alloc::rc::Rc<[Command]>>,
) -> Option<alloc::rc::Rc<[Command]>> {
    type Cache = std::collections::HashMap<usize, (PathKey, alloc::rc::Rc<[Command]>)>;
    std::thread_local! {
        static CACHE: core::cell::RefCell<Cache> = core::cell::RefCell::new(Cache::new());
    }
    let hit =
        CACHE.with_borrow(|c| c.get(&item).filter(|(k, _)| *k == key).map(|(_, v)| v.clone()));
    if hit.is_some() {
        return hit;
    }
    let commands = make()?;
    CACHE.with_borrow_mut(|c| {
        if c.len() >= 128 {
            c.clear();
        }
        c.insert(item, (key, commands.clone()));
    });
    Some(commands)
}

/// Common rendering logic for both filled and stroked paths
fn render_path_with_style<T: TargetPixel>(
    commands: &[Command],
    path_geometry: &PhysicalRect,
    clip_geometry: &PhysicalRect,
    color: PremultipliedRgbaColor,
    style: zeno::Style,
    buffer: &mut impl crate::target_pixel_buffer::TargetPixelBuffer<TargetPixel = T>,
) {
    let path_width = path_geometry.size.width as isize;
    let path_height = path_geometry.size.height as isize;
    let path_x_start = path_geometry.origin.x as isize;
    let path_y_start = path_geometry.origin.y as isize;

    if path_width <= 0 || path_height <= 0 {
        return;
    }

    // Opti: маска лише для перетину зміненої області з рамкою фігури (а не для всієї фігури).
    // Оригінал виділяв і розтеризував маску розміром з усю фігуру для кожної зміненої частини, тож
    // вартість росла з розміром фігури, а не зміненої області (на схемі «Мережа» — сотні кіл на
    // весь розмір схеми щокадру). Покриття пікселів те саме: зсув цілий.
    let x_start = (clip_geometry.origin.x as isize).max(0).max(path_x_start);
    let y_start = (clip_geometry.origin.y as isize).max(0).max(path_y_start);
    let x_end = (clip_geometry.max_x() as isize)
        .min(buffer.line_slice(0).len() as isize)
        .min(path_x_start + path_width);
    let y_end = (clip_geometry.max_y() as isize).min(buffer.num_lines() as isize).min(path_y_start + path_height);
    if x_end <= x_start || y_end <= y_start {
        return;
    }
    let win_width = (x_end - x_start) as usize;
    let win_height = (y_end - y_start) as usize;

    // Контури (підшляхи), що поза вікном з запасом на товщину лінії, не растеризуються: фігура з сотнями
    // кіл (точкові лінії схеми «Мережа») інакше розбирала б усі кола для кожної зміненої частини.
    let reach = match &style {
        zeno::Style::Stroke(stroke) => stroke_reach(stroke.width, stroke.miter_limit),
        _ => FILL_REACH,
    };
    let visible = cull_subpaths(
        commands,
        (x_start - path_x_start) as f32 - reach,
        (y_start - path_y_start) as f32 - reach,
        (x_end - path_x_start) as f32 + reach,
        (y_end - path_y_start) as f32 + reach,
    );
    let commands = visible.as_slice();
    // Opti: у цьому вікні жодного контуру — маска була б порожня.
    if commands.is_empty() {
        return;
    }

    let mut mask_buffer = vec![0u8; win_width * win_height];
    Mask::new(commands)
        .size(win_width as u32, win_height as u32)
        .offset((-(x_start - path_x_start) as f32, -(y_start - path_y_start) as f32))
        .style(style)
        .render_into(&mut mask_buffer, None);

    for screen_y in y_start..y_end {
        let line = buffer.line_slice(screen_y as usize);
        let row = &mask_buffer[(screen_y - y_start) as usize * win_width..][..win_width];
        let line_slice = &mut line[x_start as usize..x_end as usize];
        for (pixel, &coverage) in line_slice.iter_mut().zip(row) {
            if coverage > 0 {
                // Scale all color components by coverage to maintain premultiplication
                let coverage_factor = coverage as u16;
                let alpha_color = PremultipliedRgbaColor {
                    red: ((color.red as u16 * coverage_factor) / 255) as u8,
                    green: ((color.green as u16 * coverage_factor) / 255) as u8,
                    blue: ((color.blue as u16 * coverage_factor) / 255) as u8,
                    alpha: ((color.alpha as u16 * coverage_factor) / 255) as u8,
                };
                T::blend(pixel, alpha_color);
            }
        }
    }
}

/// Opti: запас навколо контуру, у межах якого заливка ще дає пікселі.
pub const FILL_REACH: f32 = 2.0;

/// Opti: те саме для обведення завтовшки `width`.
pub fn stroke_reach(width: f32, miter_limit: f32) -> f32 {
    width * miter_limit.max(1.0) + 2.0
}

/// Opti: підшляхи, що можуть дати пікселі в `clip` (екранні координати) із запасом `reach`.
pub fn cull_to(
    commands: &[Command],
    path_geometry: &PhysicalRect,
    clip: &PhysicalRect,
    reach: f32,
) -> Vec<Command> {
    let (x, y) = (path_geometry.origin.x as f32, path_geometry.origin.y as f32);
    cull_subpaths(
        commands,
        clip.origin.x as f32 - x - reach,
        clip.origin.y as f32 - y - reach,
        clip.max_x() as f32 - x + reach,
        clip.max_y() as f32 - y + reach,
    )
}

/// Opti: лишає лише підшляхи, чия рамка (за всіма точками, а не лише кінцевими) перетинає
/// `[x0, x1] x [y0, y1]`; решта не дасть жодного пікселя у вікні.
fn cull_subpaths(commands: &[Command], x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Command> {
    const EMPTY: (f32, f32, f32, f32) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut out = Vec::new();
    let mut start = 0;
    let mut bounds = EMPTY;
    let keep = |b: (f32, f32, f32, f32)| b.0 <= x1 && b.2 >= x0 && b.1 <= y1 && b.3 >= y0;
    for (i, command) in commands.iter().enumerate() {
        if matches!(command, Command::MoveTo(_)) {
            if i > start && keep(bounds) {
                out.extend_from_slice(&commands[start..i]);
            }
            start = i;
            bounds = EMPTY;
        }
        let points: &[zeno::Point] = match command {
            Command::MoveTo(a) | Command::LineTo(a) => core::slice::from_ref(a),
            Command::QuadTo(a, b) => &[*a, *b],
            Command::CurveTo(a, b, c) => &[*a, *b, *c],
            _ => &[],
        };
        for p in points {
            bounds = (bounds.0.min(p.x), bounds.1.min(p.y), bounds.2.max(p.x), bounds.3.max(p.y));
        }
    }
    if commands.len() > start && keep(bounds) {
        out.extend_from_slice(&commands[start..]);
    }
    out
}

/// Render a filled path
///
/// * `commands` - The path commands to render
/// * `path_geometry` - The full bounding box of the path in screen coordinates
/// * `clip_geometry` - The clipped region where the path should be rendered (intersection of path and clip)
/// * `color` - The color to render the path
/// * `buffer` - The target pixel buffer
pub fn render_filled_path<T: TargetPixel>(
    commands: &[Command],
    path_geometry: &PhysicalRect,
    clip_geometry: &PhysicalRect,
    color: PremultipliedRgbaColor,
    buffer: &mut impl crate::target_pixel_buffer::TargetPixelBuffer<TargetPixel = T>,
) {
    render_path_with_style(
        commands,
        path_geometry,
        clip_geometry,
        color,
        zeno::Style::Fill(Fill::NonZero),
        buffer,
    );
}

/// Render a stroked path
///
/// * `commands` - The path commands to render
/// * `path_geometry` - The full bounding box of the path in screen coordinates
/// * `clip_geometry` - The clipped region where the path should be rendered (intersection of path and clip)
/// * `color` - The color to render the path
/// * `stroke_width` - The width of the stroke
/// * `buffer` - The target pixel buffer
pub fn render_stroked_path<T: TargetPixel>(
    commands: &[Command],
    path_geometry: &PhysicalRect,
    clip_geometry: &PhysicalRect,
    color: PremultipliedRgbaColor,
    stroke_width: f32,
    stroke_line_cap: i_slint_core::items::LineCap,
    stroke_line_join: i_slint_core::items::LineJoin,
    stroke_miter_limit: f32,
    buffer: &mut impl crate::target_pixel_buffer::TargetPixelBuffer<TargetPixel = T>,
) {
    let mut stroke = Stroke::new(stroke_width);
    stroke
        .cap(match stroke_line_cap {
            i_slint_core::items::LineCap::Round => Cap::Round,
            i_slint_core::items::LineCap::Square => Cap::Square,
            i_slint_core::items::LineCap::Butt | _ => Cap::Butt,
        })
        .join(match stroke_line_join {
            i_slint_core::items::LineJoin::Round => Join::Round,
            i_slint_core::items::LineJoin::Bevel => Join::Bevel,
            i_slint_core::items::LineJoin::Miter | _ => Join::Miter,
        })
        .miter_limit(stroke_miter_limit);
    let style = Style::Stroke(stroke);
    render_path_with_style(commands, path_geometry, clip_geometry, color, style, buffer);
}

/// Opti: фігура, намальована цілком, і та сама, намальована частинами зміненої області з «непарними»
/// межами, мусять дати ті самі пікселі з точністю до ±1 (правка #4: маска лише для вікна й відкидання
/// підшляхів у `cull_subpaths`). Якщо тут з'явиться більша відмінність — правка зламана.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::TargetPixelSlice;

    const W: usize = 200;
    const H: usize = 120;
    /// Покриття пікселя в zeno залежить від того, де починається вікно маски, тож на окремих
    /// пікселях (не лише на межах частин) виходить різниця в одну градацію з 255: її не видно, це не шов.
    const MAX_BYTE_DIFF: u8 = 1;
    /// Скільки байтів можуть відрізнятися (найгірше розбиття дало 157; запас удвічі).
    const MAX_DIFFERING_BYTES: usize = 320;

    fn rect(x: i16, y: i16, w: i16, h: i16) -> PhysicalRect {
        PhysicalRect::new(euclid::point2(x, y), euclid::size2(w, h))
    }

    /// Коло з чотирьох кубічних кривих (так само, як дві дуги Slint після перетворення).
    fn circle(out: &mut Vec<Command>, cx: f32, cy: f32, r: f32) {
        const K: f32 = 0.552_284_8;
        let p = |x: f32, y: f32| zeno::Point::new(cx + x * r, cy + y * r);
        out.push(Command::MoveTo(p(1.0, 0.0)));
        out.push(Command::CurveTo(p(1.0, K), p(K, 1.0), p(0.0, 1.0)));
        out.push(Command::CurveTo(p(-K, 1.0), p(-1.0, K), p(-1.0, 0.0)));
        out.push(Command::CurveTo(p(-1.0, -K), p(-K, -1.0), p(0.0, -1.0)));
        out.push(Command::CurveTo(p(K, -1.0), p(1.0, -K), p(1.0, 0.0)));
        out.push(Command::Close);
    }

    /// Команди (відносно рамки фігури 180 x 100): заливка-«крапля», товста крива й ряд малих кіл.
    fn shapes() -> (Vec<Command>, Vec<Command>, Vec<Command>) {
        let p = zeno::Point::new;
        let blob = vec![
            Command::MoveTo(p(20.3, 30.7)),
            Command::CurveTo(p(60.1, -5.0), p(120.9, 10.2), p(160.4, 40.6)),
            Command::CurveTo(p(190.0, 80.0), p(90.5, 120.0), p(40.2, 85.9)),
            Command::Close,
        ];
        let curve = vec![
            Command::MoveTo(p(5.0, 10.0)),
            Command::CurveTo(p(95.0, 10.0), p(95.0, 90.0), p(175.0, 90.0)),
        ];
        let mut dots = Vec::new();
        for i in 0..60 {
            let t = i as f32 / 59.0;
            circle(&mut dots, 4.0 + 172.0 * t, 50.0 + 40.0 * (t * 6.3).sin(), 1.0 + (i % 3) as f32 * 0.5);
        }
        (blob, curve, dots)
    }

    /// Малює всі фігури в одну область вікна.
    fn draw(buf: &mut TargetPixelSlice<PremultipliedRgbaColor>, clip: &PhysicalRect) {
        let geometry = rect(10, 10, 180, 100);
        let (blob, curve, dots) = shapes();
        let translucent = PremultipliedRgbaColor { red: 180, green: 120, blue: 60, alpha: 200 };
        let solid = PremultipliedRgbaColor { red: 230, green: 230, blue: 230, alpha: 255 };
        render_filled_path(&blob, &geometry, clip, translucent, buf);
        for width in [1.0, 3.0, 7.5] {
            render_stroked_path(
                &curve,
                &geometry,
                clip,
                translucent,
                width,
                i_slint_core::items::LineCap::Round,
                i_slint_core::items::LineJoin::Round,
                4.0,
                buf,
            );
        }
        render_filled_path(&dots, &geometry, clip, solid, buf);
    }

    fn background() -> Vec<PremultipliedRgbaColor> {
        vec![PremultipliedRgbaColor { red: 20, green: 24, blue: 28, alpha: 255 }; W * H]
    }

    #[test]
    fn pieces_with_odd_edges_match_the_whole_shape() {
        let mut whole = background();
        draw(&mut TargetPixelSlice { data: &mut whole, pixel_stride: W }, &rect(0, 0, W as i16, H as i16));
        let bytes = |v: &[PremultipliedRgbaColor]| bytemuck::cast_slice::<_, u8>(v).to_vec();
        assert!(bytes(&whole) != bytes(&background()), "фігури нічого не намалювали");

        // Межі частин навмисно не збігаються з нічим: ні з рамкою фігури (10, 10, 180 x 100), ні одна з одною.
        let splits: [(&[i16], &[i16]); 4] = [
            (&[91], &[]),
            (&[], &[37]),
            (&[37, 101], &[23, 59]),
            (&[13, 14, 61, 129, 177], &[11, 47, 48, 99]),
        ];
        for (xs, ys) in splits {
            let cuts = |cuts: &[i16], len: i16| -> Vec<i16> {
                [0].into_iter().chain(cuts.iter().copied()).chain([len]).collect()
            };
            let (xs, ys) = (cuts(xs, W as i16), cuts(ys, H as i16));
            let mut pieces = background();
            let mut buf = TargetPixelSlice { data: &mut pieces, pixel_stride: W };
            for y in ys.windows(2) {
                for x in xs.windows(2) {
                    draw(&mut buf, &rect(x[0], y[0], x[1] - x[0], y[1] - y[0]));
                }
            }
            let (a, b): (&[u8], &[u8]) = (bytemuck::cast_slice(&whole), bytemuck::cast_slice(&pieces));
            let diff = a.iter().zip(b).filter(|(a, b)| a != b).count();
            let largest = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            // Справжній шов дав би різницю в кілька градацій і цілі лінії пікселів.
            assert!(largest <= MAX_BYTE_DIFF, "частини {xs:?} x {ys:?}: різниця {largest}");
            assert!(diff <= MAX_DIFFERING_BYTES, "частини {xs:?} x {ys:?}: {diff} байтів відрізняються (найбільша різниця {largest})");
        }
    }

    #[test]
    fn cached_commands_are_reused_until_the_key_changes() {
        let key = |commands: &str| PathKey {
            elements: i_slint_core::graphics::PathData::Commands(commands.into()),
            fit: Default::default(),
            stroke_width: 0.0,
            size: [10.0, 10.0],
            viewbox: [0.0; 4],
            scale: 1.0,
            frac: [0.0; 2],
            rotation: (Default::default(), [11, 11]),
        };
        let made = core::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(alloc::rc::Rc::from(vec![Command::Close]))
        };
        let item = 0x1234;
        cached_commands(item, key("M 0 0 L 1 1"), make).unwrap();
        cached_commands(item, key("M 0 0 L 1 1"), make).unwrap();
        assert_eq!(made.get(), 1);
        cached_commands(item, key("M 0 0 L 2 2"), make).unwrap();
        assert_eq!(made.get(), 2);
    }
}
