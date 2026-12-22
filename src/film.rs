//! Draws the frames of a film, and still pictures too: one frame.

use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::drawing::{Clock, Drawing};
use crate::layer::{Layer, Placed, lay};
use crate::mark::{Mark, Shape};
use crate::render::{self, View};

/// A drawing ready to be filmed. What never moves is drawn once.
pub struct Stage {
    drawing: Arc<Drawing>,
    view: View,
    /// All that is under the first thing that moves.
    ground: Pixmap,
    /// The layers above it, from the bottom.
    parts: Vec<Part>,
}

struct Part {
    layer: usize,
    /// The marks before the first that moves. The ones after it stay on top of
    /// it, so they are drawn again even when they are still.
    still: usize,
    /// Those marks, drawn once, or `None` when they are in the ground and the
    /// others can be drawn on it.
    plate: Option<Pixmap>,
}

/// A picture on which paper ink erases.
pub(crate) fn clear(view: &View) -> View {
    View { paper: None, ..*view }
}

impl Stage {
    /// `live` leaves room for a mark in the layer being drawn on.
    pub fn new(
        drawing: Arc<Drawing>,
        view: View,
        width: u32,
        height: u32,
        live: bool,
    ) -> Option<Self> {
        let first_moving =
            |l: &Layer| l.marks.iter().position(|p| p.mark.moves()).unwrap_or(l.marks.len());
        Self::set(drawing, view, [width, height], live, first_moving)
    }

    /// The drawing as it is at its own moment.
    pub fn still(drawing: &Drawing, view: &View, width: u32, height: u32) -> Option<Pixmap> {
        let drawing = Arc::new(drawing.clone());
        // Nothing moves in a still picture, so that all of it is the ground.
        Self::set(drawing, *view, [width, height], false, |l| l.marks.len()).map(|s| s.ground)
    }

    fn set(
        drawing: Arc<Drawing>,
        view: View,
        [width, height]: [u32; 2],
        live: bool,
        still: impl Fn(&Layer) -> usize,
    ) -> Option<Self> {
        let mut ground = match view.paper {
            Some(paper) => render::paper(width, height, paper)?,
            None => Pixmap::new(width, height)?,
        };
        let mut parts: Vec<Part> = Vec::new();
        let mut first = true;
        for (i, layer) in drawing.layers.iter().enumerate().filter(|(_, l)| l.visible) {
            let still = still(layer);
            let waits = live && i == drawing.active;
            // Under the first layer there is only paper, which paper ink shows.
            let plain = layer.is_plain() && (first || !(waits || layer.erases()));
            first = false;
            let shapes = expand(&drawing, &layer.marks[..still], drawing.clock);
            let open = parts.is_empty();
            let ends = still == layer.marks.len() && !waits;
            if open && plain {
                render::draw(&mut ground, &shapes, &view);
                if !ends {
                    parts.push(Part { layer: i, still, plate: None });
                }
                continue;
            }
            let mut plate = Pixmap::new(width, height)?;
            render::draw(&mut plate, &shapes, &clear(&view));
            if open && ends {
                lay(&mut ground, &plate, layer.opacity, layer.blend, 0..height as usize);
            } else {
                parts.push(Part { layer: i, still, plate: Some(plate) });
            }
        }
        Some(Self { drawing, view, ground, parts })
    }

    /// The frame at this moment. `wet` is a mark still being made.
    pub fn frame(&self, clock: Clock, wet: Option<&Mark>) -> Pixmap {
        let mut frame = self.ground.clone();
        let rows = 0..frame.height() as usize;
        for part in &self.parts {
            let layer = &self.drawing.layers[part.layer];
            let mut shapes = expand(&self.drawing, &layer.marks[part.still..], clock);
            if let Some(wet) = wet.filter(|_| part.layer == self.drawing.active) {
                shapes.extend(wet.expand_at(self.drawing.scene(clock), self.drawing.next_id()));
            }
            match &part.plate {
                None => render::draw(&mut frame, &shapes, &self.view),
                Some(plate) if shapes.is_empty() => {
                    lay(&mut frame, plate, layer.opacity, layer.blend, rows.clone());
                }
                Some(plate) => {
                    let mut plate = plate.clone();
                    render::draw(&mut plate, &shapes, &clear(&self.view));
                    lay(&mut frame, &plate, layer.opacity, layer.blend, rows.clone());
                }
            }
        }
        frame
    }
}

/// The shapes of these marks, computed on all cores and kept in order.
pub fn expand(drawing: &Drawing, marks: &[Placed], clock: Clock) -> Vec<Shape> {
    let work = |marks: &[Placed]| -> Vec<Shape> {
        marks.iter().flat_map(|p| p.mark.expand_at(drawing.scene(clock), p.id)).collect()
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if marks.len() < 2 || cores == 1 {
        return work(marks);
    }
    std::thread::scope(|scope| {
        let hands: Vec<_> = marks
            .chunks(marks.len().div_ceil(cores))
            .map(|part| scope.spawn(move || work(part)))
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}
