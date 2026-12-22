//! The canvas on screen: dried ink, the wet mark above it, and their texture.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use nigredo::geometry::Bounds;
use nigredo::{Colour, Drawing, Shape, render};
use tiny_skia::Pixmap;

pub struct Surface {
    dry: Pixmap,
    shown: Pixmap,
    paper: Colour,
    scale: f32,
    texture: TextureHandle,
    /// Where the wet mark was last drawn, in pixels.
    wet: Option<Area>,
}

#[derive(Clone, Copy)]
struct Area {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Area {
    fn union(self, o: Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
}

impl Surface {
    pub fn new(ctx: &Context, pixels: [u32; 2], scale: f32, drawing: &Drawing) -> Option<Self> {
        let mut dry = render::paper(pixels[0], pixels[1], drawing.paper)?;
        for shape in drawing.shapes() {
            render::draw(&mut dry, &shape, drawing.paper, scale);
        }
        let image = ColorImage::from_rgba_premultiplied(
            [pixels[0] as usize, pixels[1] as usize],
            dry.data(),
        );
        let texture = ctx.load_texture("canvas", image, TextureOptions::NEAREST);
        Some(Self { shown: dry.clone(), dry, paper: drawing.paper, scale, texture, wet: None })
    }

    pub fn texture(&self) -> &TextureHandle {
        &self.texture
    }

    pub fn fits(&self, pixels: [u32; 2], scale: f32, paper: Colour) -> bool {
        self.paper == paper
            && [self.dry.width(), self.dry.height()] == pixels
            && self.scale == scale
    }

    /// Shows a mark still being made, in place of its previous state.
    pub fn show_wet(&mut self, shapes: &[Shape]) {
        let now = self.area(shapes);
        let Some(dirty) = union(self.wet, now) else {
            return;
        };
        self.restore(dirty);
        for shape in shapes {
            render::draw(&mut self.shown, shape, self.paper, self.scale);
        }
        self.wet = now;
        self.upload(dirty);
    }

    /// Fixes a finished mark for good.
    pub fn dry(&mut self, shapes: &[Shape]) {
        for shape in shapes {
            render::draw(&mut self.dry, shape, self.paper, self.scale);
        }
        let dirty = union(self.wet.take(), self.area(shapes));
        if let Some(dirty) = dirty {
            self.restore(dirty);
            self.upload(dirty);
        }
    }

    fn area(&self, shapes: &[Shape]) -> Option<Area> {
        let b = shapes.iter().filter_map(Shape::bounds).reduce(Bounds::union)?;
        let clip = |v: f32, max: u32| (v * self.scale).clamp(0.0, max as f32) as usize;
        let (w, h) = (self.dry.width(), self.dry.height());
        let area = Area {
            x0: clip(b.x0, w),
            y0: clip(b.y0, h),
            x1: clip(b.x1 + 1.0, w),
            y1: clip(b.y1 + 1.0, h),
        };
        (area.x0 < area.x1 && area.y0 < area.y1).then_some(area)
    }

    fn rows(&self, a: Area) -> impl Iterator<Item = std::ops::Range<usize>> + use<> {
        let width = self.dry.width() as usize;
        (a.y0..a.y1).map(move |y| (y * width + a.x0) * 4..(y * width + a.x1) * 4)
    }

    fn restore(&mut self, a: Area) {
        for row in self.rows(a) {
            self.shown.data_mut()[row.clone()].copy_from_slice(&self.dry.data()[row]);
        }
    }

    fn upload(&mut self, a: Area) {
        let size = [a.x1 - a.x0, a.y1 - a.y0];
        let mut bytes = Vec::with_capacity(size[0] * size[1] * 4);
        for row in self.rows(a) {
            bytes.extend_from_slice(&self.shown.data()[row]);
        }
        let image = ColorImage::from_rgba_premultiplied(size, &bytes);
        self.texture.set_partial([a.x0, a.y0], image, TextureOptions::NEAREST);
    }
}

fn union(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    }
}
