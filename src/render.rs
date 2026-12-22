//! Rasterises shapes. The canvas is a stack of dried ink: marks are only added.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::mark::Shape;

pub fn paper(width: u32, height: u32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(Color::WHITE);
    Some(pixmap)
}

pub fn draw(pixmap: &mut Pixmap, shape: &Shape, scale: f32) {
    let mut b = PathBuilder::new();
    for c in &shape.contours {
        let Some((&last, &first)) = c.points.last().zip(c.points.first()) else {
            continue;
        };
        if c.smooth {
            let start = last.lerp(first, 0.5);
            b.move_to(start.x, start.y);
            for (i, p) in c.points.iter().enumerate() {
                let end = p.lerp(c.points[(i + 1) % c.points.len()], 0.5);
                b.quad_to(p.x, p.y, end.x, end.y);
            }
        } else {
            b.move_to(first.x, first.y);
            for p in &c.points[1..] {
                b.line_to(p.x, p.y);
            }
        }
        b.close();
    }
    let Some(path) = b.finish() else {
        return;
    };
    let level = shape.ink.level();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(level, level, level, (shape.opacity * 255.0).round() as u8);
    let transform = Transform::from_scale(scale, scale);
    match shape.outline {
        Some(width) => {
            let stroke = Stroke { width, ..Default::default() };
            pixmap.stroke_path(&path, &paint, &stroke, transform, None);
        }
        None => pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None),
    }
}
