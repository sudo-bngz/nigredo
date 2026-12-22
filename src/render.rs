//! Rasterises shapes. The canvas is a stack of dried ink: marks are only added.

use std::sync::Mutex;

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint,
    PathBuilder, Pixmap, PixmapMut, Shader, SpreadMode, Stroke, Transform,
};

use crate::geometry::{Bounds, Contour, Point, Step, pt};
use crate::mark::{Colour, Ink, Shape};

pub fn paper(width: u32, height: u32, [r, g, b]: Colour) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(Color::from_rgba8(r, g, b, 255));
    Some(pixmap)
}

/// Which part of the plane is drawn, how large, and on what.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The point that lands on the top left corner.
    pub origin: Point,
    /// Pixels per point.
    pub scale: f32,
    /// `None` for a transparent ground, on which paper ink erases.
    pub paper: Option<Colour>,
}

impl View {
    /// The sheet as it lies on screen.
    pub fn sheet(paper: Colour, scale: f32) -> Self {
        Self { origin: pt(0.0, 0.0), scale, paper: Some(paper) }
    }

    fn row(&self, y: f32) -> f32 {
        (y - self.origin.y) * self.scale
    }
}

/// Draws the shapes in order. The canvas is cut in bands that are painted in
/// parallel, since a folded and echoed mark can hold thousands of shapes.
pub fn draw(pixmap: &mut Pixmap, shapes: &[Shape], view: &View) {
    let ready: Vec<Ready> = shapes.iter().map(|s| Ready::new(s, view)).collect();
    let Some(top) = ready.iter().map(|r| r.top).min_by(f32::total_cmp) else {
        return;
    };
    let bottom = ready.iter().map(|r| r.bottom).fold(top, f32::max);

    let points = shapes.iter().flat_map(|s| &s.contours).map(|c| c.points.len()).sum::<usize>();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    // A few points are drawn before the threads would have started.
    let workers = if points < 300 { 1 } else { cores };

    let row = pixmap.width() as usize * 4;
    let height = pixmap.height() as f32;
    let first = top.floor().clamp(0.0, height) as usize;
    let last = bottom.ceil().clamp(0.0, height) as usize;
    if first >= last {
        return;
    }
    // More bands than workers, because some are emptier than others.
    let parts = if workers == 1 { 1 } else { workers * 4 };
    let rows = (last - first).div_ceil(parts).max(16);
    let width = pixmap.width();
    let area = &mut pixmap.data_mut()[first * row..last * row];
    let bands = Mutex::new(area.chunks_mut(row * rows).enumerate());
    let work = || {
        loop {
            // The lock is held to take a band, not to paint it.
            let next = bands.lock().ok().and_then(|mut b| b.next());
            let Some((i, data)) = next else { break };
            let (top, rows) = (first + i * rows, data.len() / row);
            let Some(mut band) = PixmapMut::from_bytes(data, width, rows as u32) else { break };
            for r in &ready {
                r.paint(&mut band, top as f32, rows as f32, view);
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(work);
        }
        work();
    });
}

/// A shape with the rows it covers, in pixels.
struct Ready<'a> {
    shape: &'a Shape,
    contours: Vec<(f32, f32, &'a Contour)>,
    paint: Paint<'static>,
    top: f32,
    bottom: f32,
}

impl<'a> Ready<'a> {
    fn new(shape: &'a Shape, view: &View) -> Self {
        let margin = shape.margin();
        let contours: Vec<_> = shape
            .contours
            .iter()
            .filter_map(|c| {
                let b = Bounds::of(c.points.iter().copied())?.grow(margin);
                Some((view.row(b.y0), view.row(b.y1), c))
            })
            .collect();
        let top = contours.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
        let bottom = contours.iter().map(|c| c.1).fold(f32::NEG_INFINITY, f32::max);
        let erases = view.paper.is_none() && shape.ink == Ink::Paper;
        let paint = Paint {
            shader: shader(shape, view.paper.unwrap_or([0; 3])),
            blend_mode: if erases { BlendMode::DestinationOut } else { BlendMode::SourceOver },
            anti_alias: true,
            ..Default::default()
        };
        Self { shape, contours, paint, top, bottom }
    }

    /// Paints what falls in a band. A closed contour that stays out of the band
    /// has no part in filling it, so only the others are built.
    fn paint(&self, band: &mut PixmapMut, top: f32, rows: f32, view: &View) {
        let within = |from: f32, to: f32| to >= top && from <= top + rows;
        if !within(self.top, self.bottom) {
            return;
        }
        let mut b = PathBuilder::new();
        for step in
            self.contours.iter().filter(|c| within(c.0, c.1)).flat_map(|(_, _, c)| c.steps())
        {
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
        let transform = Transform::from_scale(view.scale, view.scale)
            .post_translate(-view.origin.x * view.scale, view.row(0.0) - top);
        match self.shape.line {
            Some(width) => {
                let stroke = Stroke {
                    width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                band.stroke_path(&path, &self.paint, &stroke, transform, None);
            }
            None => band.fill_path(&path, &self.paint, FillRule::Winding, transform, None),
        }
    }
}

fn shader(shape: &Shape, paper: Colour) -> Shader<'static> {
    let [r, g, b] = shape.ink.on(paper);
    let colour = |share: f32| {
        Color::from_rgba8(r, g, b, (shape.opacity * share * 255.0).round().clamp(0.0, 255.0) as u8)
    };
    let point = |p: Point| tiny_skia::Point::from_xy(p.x, p.y);
    shape
        .fade
        .and_then(|f| {
            LinearGradient::new(
                point(f.from),
                point(f.to),
                vec![GradientStop::new(0.0, colour(1.0)), GradientStop::new(1.0, colour(f.rest))],
                SpreadMode::Pad,
                Transform::identity(),
            )
        })
        .unwrap_or(Shader::SolidColor(colour(1.0)))
}
