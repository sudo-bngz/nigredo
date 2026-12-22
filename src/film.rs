//! Draws the frames of a film.

use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::drawing::{Clock, Drawing};
use crate::mark::{Mark, Shape};
use crate::render::{self, View};

/// A drawing ready to be filmed. What never moves is drawn once.
pub struct Stage {
    drawing: Arc<Drawing>,
    view: View,
    /// The marks before the first that moves. The ones after it stay on top of
    /// it, so they are drawn again even when they are still.
    still: usize,
    ground: Pixmap,
}

impl Stage {
    pub fn new(drawing: Arc<Drawing>, view: View, width: u32, height: u32) -> Option<Self> {
        let moving = drawing.marks.iter().position(Mark::moves);
        let still = moving.unwrap_or(drawing.marks.len());
        let mut ground = match view.paper {
            Some(paper) => render::paper(width, height, paper)?,
            None => Pixmap::new(width, height)?,
        };
        render::draw(&mut ground, &expand(&drawing, 0..still, drawing.clock), &view);
        Some(Self { drawing, view, still, ground })
    }

    /// The frame at this moment. `wet` is a mark still being made.
    pub fn frame(&self, clock: Clock, wet: Option<&Mark>) -> Pixmap {
        let marks = &self.drawing.marks;
        let mut frame = self.ground.clone();
        let mut shapes = expand(&self.drawing, self.still..marks.len(), clock);
        if let Some(wet) = wet {
            shapes.extend(wet.expand_at(self.drawing.scene(clock), marks.len()));
        }
        render::draw(&mut frame, &shapes, &self.view);
        frame
    }
}

/// The shapes of these marks, computed on all cores and kept in order.
fn expand(drawing: &Drawing, range: std::ops::Range<usize>, clock: Clock) -> Vec<Shape> {
    let work = |range: std::ops::Range<usize>| -> Vec<Shape> {
        range.flat_map(|i| drawing.marks[i].expand_at(drawing.scene(clock), i)).collect()
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if range.len() < 2 || cores == 1 {
        return work(range);
    }
    let part = range.len().div_ceil(cores);
    let parts = range.clone().step_by(part).map(|a| a..(a + part).min(range.end));
    std::thread::scope(|scope| {
        let hands: Vec<_> = parts.map(|r| scope.spawn(|| work(r))).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}
