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
        zeno::Style::Stroke(stroke) => stroke.width * stroke.miter_limit.max(1.0) + 2.0,
        _ => 2.0,
    };
    let visible = cull_subpaths(
        commands,
        (x_start - path_x_start) as f32 - reach,
        (y_start - path_y_start) as f32 - reach,
        (x_end - path_x_start) as f32 + reach,
        (y_end - path_y_start) as f32 + reach,
    );
    let commands = visible.as_slice();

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
