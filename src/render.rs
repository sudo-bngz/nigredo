//! Rasterises shapes. The canvas is a stack of dried ink: marks are only added.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

use crate::geometry::Step;
use crate::mark::{Colour, Shape};

pub fn paper(width: u32, height: u32, [r, g, b]: Colour) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(Color::from_rgba8(r, g, b, 255));
    Some(pixmap)
}

pub fn draw(pixmap: &mut Pixmap, shape: &Shape, paper: Colour, scale: f32) {
    let mut b = PathBuilder::new();
    for step in shape.contours.iter().flat_map(|c| c.steps()) {
        match step {
            Step::Move(p) => b.move_to(p.x, p.y),
            Step::Line(p) => b.line_to(p.x, p.y),
            Step::Curve(c, p) => b.quad_to(c.x, c.y, p.x, p.y),
            Step::Close => b.close(),
        }
    }
    let Some(path) = b.finish() else {
        return;
    };
    let [r, g, b] = shape.ink.on(paper);
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(r, g, b, (shape.opacity * 255.0).round() as u8);
    let transform = Transform::from_scale(scale, scale);
    match shape.line {
        Some(width) => {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            pixmap.stroke_path(&path, &paint, &stroke, transform, None);
        }
        None => pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None),
    }
}
