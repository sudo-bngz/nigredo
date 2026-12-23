//! The canvas on screen: the layers, the wet mark in its own, and their texture.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use nigredo::film::expand;
use nigredo::geometry::Bounds;
use nigredo::layer::{self, lay};
use nigredo::render::View;
use nigredo::{Blend, Clock, Drawing, Placed, Shape, render};
use tiny_skia::Pixmap;

/// What was already drawn of each layer, not to draw it again when only its
/// opacity or its place changes.
#[derive(Default)]
pub struct Plates {
    of: Option<([u32; 2], View, u64, Clock)>,
    list: Vec<(Vec<Placed>, Arc<Pixmap>)>,
}

impl Plates {
    pub fn clear(&mut self) {
        self.list.clear();
    }

    fn of(&mut self, pixels: [u32; 2], view: &View, drawing: &Drawing) {
        let now = Some((pixels, *view, drawing.seed, drawing.clock));
        if self.of != now {
            self.of = now;
            self.list.clear();
        }
    }

    fn get(&mut self, drawing: &Drawing, marks: &[Placed]) -> Option<Arc<Pixmap>> {
        if let Some((_, plate)) = self.list.iter().find(|(m, _)| same(m, marks)) {
            return Some(plate.clone());
        }
        let ([width, height], view, ..) = self.of?;
        let mut plate = Pixmap::new(width, height)?;
        render::draw(&mut plate, &expand(drawing, marks, drawing.clock), &view);
        let plate = Arc::new(plate);
        self.list.push((marks.to_vec(), plate.clone()));
        Some(plate)
    }

    /// Keeps only those of the layers there are.
    fn tidy(&mut self, wanted: &[&[Placed]]) {
        self.list.retain(|(m, _)| wanted.iter().any(|w| same(m, w)));
    }
}

/// The very same marks. A mark that is kept here is copied before it changes, so
/// that comparing addresses is enough.
pub fn same(a: &[Placed], b: &[Placed]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| a.id == b.id && Arc::ptr_eq(&a.mark, &b.mark))
}

pub struct Surface {
    /// The paper, and the layers under the one being drawn on.
    under: Pixmap,
    /// The dried marks of the layer being drawn on.
    mine: Arc<Pixmap>,
    /// How it lies on the others, or `None` when it is hidden.
    look: Option<(f32, Blend)>,
    /// Both together, if a wet mark can be drawn straight on them.
    base: Option<Pixmap>,
    above: Vec<(Arc<Pixmap>, f32, Blend)>,
    shown: Pixmap,
    /// The drawing's, and the same without paper, for the layers.
    view: View,
    clear: View,
    /// Whether paper ink can be drawn as it should.
    erases: bool,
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
    /// `pending` leaves the last mark out: it is still wet.
    pub fn new(
        ctx: &Context,
        pixels: [u32; 2],
        view: View,
        drawing: &Drawing,
        pending: bool,
        plates: &mut Plates,
    ) -> Option<Self> {
        let clear = View { paper: None, ..view };
        plates.of(pixels, &clear, drawing);
        let rows = 0..pixels[1] as usize;
        let mut under = render::paper(pixels[0], pixels[1], view.paper?)?;
        let (mut mine, mut look, mut above) = (None, None, Vec::new());
        let mut alone = true;
        let mut wanted = Vec::new();
        for (i, layer) in drawing.layers.iter().enumerate() {
            let active = i == drawing.active;
            let dry = layer.marks.len() - usize::from(active && pending && !layer.marks.is_empty());
            let marks = &layer.marks[..dry];
            wanted.push(marks);
            let seen = drawing.shows(layer);
            if !seen && !active {
                continue;
            }
            let plate = plates.get(drawing, marks)?;
            if active {
                look = seen.then_some((layer.opacity, layer.blend));
                mine = Some(plate);
            } else if mine.is_none() {
                lay(&mut under, &plate, layer.opacity, layer.blend, rows.clone());
                alone &= marks.is_empty();
            } else {
                above.push((plate, layer.opacity, layer.blend));
            }
        }
        plates.tidy(&wanted);
        let mine = mine?;
        // With a layer under it, paper ink has to open this one.
        let erases = alone || !drawing.layers[drawing.active].is_plain();
        let base = (look == Some((1.0, Blend::Normal))).then(|| {
            let mut base = under.clone();
            lay(&mut base, &mine, 1.0, Blend::Normal, rows.clone());
            base
        });
        let size = pixels.map(|v| v as usize);
        let blank = ColorImage::from_rgba_premultiplied(size, under.data());
        let texture = ctx.load_texture("canvas", blank, TextureOptions::NEAREST);
        let shown = under.clone();
        let mut surface =
            Self { under, mine, look, base, above, shown, view, clear, erases, texture, wet: None };
        surface.refresh(rows, None);
        surface.upload(Area { x0: 0, y0: 0, x1: size[0], y1: size[1] });
        Some(surface)
    }

    pub fn texture(&self) -> &TextureHandle {
        &self.texture
    }

    /// Whether it still shows this, and can take the ink of the hand.
    pub fn fits(&self, pixels: [u32; 2], view: &View) -> bool {
        self.view == *view && [self.shown.width(), self.shown.height()] == pixels
    }

    /// Gets ready for paper ink, which the shortcut of a plain layer paints
    /// instead of erasing.
    pub fn expect(&mut self, paper: bool) {
        if paper && !self.erases {
            self.base = None;
            self.erases = true;
        }
    }

    /// Shows a mark still being made, in place of its previous state.
    pub fn show_wet(&mut self, shapes: &[Shape]) {
        let now = self.area(shapes);
        let Some(dirty) = union(self.wet, now) else {
            return;
        };
        self.refresh(dirty.y0..dirty.y1, Some(shapes));
        self.wet = now;
        self.upload(dirty);
    }

    /// Fixes a finished mark for good.
    pub fn dry(&mut self, shapes: &[Shape]) {
        render::draw(Arc::make_mut(&mut self.mine), shapes, &self.clear);
        if let Some(base) = &mut self.base {
            render::draw(base, shapes, &self.view);
        }
        if let Some(dirty) = union(self.wet.take(), self.area(shapes)) {
            self.refresh(dirty.y0..dirty.y1, None);
            self.upload(dirty);
        }
    }

    /// Puts all the layers together again on these rows.
    fn refresh(&mut self, rows: Range<usize>, wet: Option<&[Shape]>) {
        let row = self.shown.width() as usize * 4;
        let bytes = rows.start * row..rows.end * row;
        let ground = self.base.as_ref().unwrap_or(&self.under);
        self.shown.data_mut()[bytes.clone()].copy_from_slice(&ground.data()[bytes]);
        let wet = wet.filter(|_| self.look.is_some());
        if self.base.is_some() {
            if let Some(wet) = wet {
                render::draw(&mut self.shown, wet, &self.view);
            }
        } else if let Some((opacity, blend)) = self.look {
            match wet {
                Some(wet) => {
                    let mut mine = (*self.mine).clone();
                    render::draw(&mut mine, wet, &self.clear);
                    lay(&mut self.shown, &mine, opacity, blend, rows.clone());
                }
                None => lay(&mut self.shown, &self.mine, opacity, blend, rows.clone()),
            }
        }
        for (plate, opacity, blend) in &self.above {
            layer::lay(&mut self.shown, plate, *opacity, *blend, rows.clone());
        }
    }

    fn area(&self, shapes: &[Shape]) -> Option<Area> {
        let b = shapes.iter().filter_map(Shape::bounds).reduce(Bounds::union)?;
        let View { origin, scale, .. } = self.view;
        let clip = |v: f32, max: u32| (v * scale).clamp(0.0, max as f32) as usize;
        let (w, h) = (self.shown.width(), self.shown.height());
        let area = Area {
            x0: clip(b.x0 - origin.x, w),
            y0: clip(b.y0 - origin.y, h),
            x1: clip(b.x1 - origin.x + 1.0, w),
            y1: clip(b.y1 - origin.y + 1.0, h),
        };
        (area.x0 < area.x1 && area.y0 < area.y1).then_some(area)
    }

    fn upload(&mut self, a: Area) {
        let size = [a.x1 - a.x0, a.y1 - a.y0];
        let width = self.shown.width() as usize;
        let mut bytes = Vec::with_capacity(size[0] * size[1] * 4);
        for y in a.y0..a.y1 {
            bytes.extend_from_slice(
                &self.shown.data()[(y * width + a.x0) * 4..(y * width + a.x1) * 4],
            );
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
