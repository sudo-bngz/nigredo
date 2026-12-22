//! Draws the frames of a film, and still pictures too: one frame.

use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::drawing::{Clock, Drawing};
use crate::layer::{Blend, Layer, Placed, lay};
use crate::mark::{Ink, Mark, Shape};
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
    /// The marks before the first that moves, drawn once, or `None` when they are
    /// in the ground and the others can be drawn on it.
    plate: Option<Pixmap>,
    /// The other marks, from the bottom.
    pieces: Vec<Piece>,
}

enum Piece {
    /// Computed again for each frame.
    Moving(Placed),
    /// Still, but over something that moves.
    Still(Vec<Shape>),
    /// Many still marks, drawn once.
    Dry(Pixmap),
}

/// From how many points on still marks are worth a picture of their own.
const DRY: usize = 10_000;
/// How many such pictures there are at most, since they take room.
const PLATES: usize = 6;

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
        let mut plates = PLATES;
        // The marks from the first that moves. `paper` when paper ink is an ink like
        // another there: elsewhere it erases, which a picture cannot do.
        let mut pieces = |layer: &Layer, still: usize, paper: bool| -> Vec<Piece> {
            let mut out = Vec::new();
            for run in layer.marks[still..].chunk_by(|a, b| a.mark.moves() == b.mark.moves()) {
                if run[0].mark.moves() {
                    out.extend(run.iter().cloned().map(Piece::Moving));
                    continue;
                }
                let shapes = expand(&drawing, run, drawing.clock);
                let contours = shapes.iter().flat_map(|s| &s.contours);
                let large = contours.map(|c| c.points.len()).sum::<usize>() >= DRY;
                let erases = !paper && shapes.iter().any(|s| s.ink == Ink::Paper);
                let dry =
                    (large && !erases && plates > 0).then(|| Pixmap::new(width, height)).flatten();
                out.push(match dry {
                    Some(mut dry) => {
                        plates -= 1;
                        render::draw(&mut dry, &shapes, &view);
                        Piece::Dry(dry)
                    }
                    None => Piece::Still(shapes),
                });
            }
            out
        };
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
                    parts.push(Part { layer: i, plate: None, pieces: pieces(layer, still, true) });
                }
                continue;
            }
            let mut plate = Pixmap::new(width, height)?;
            render::draw(&mut plate, &shapes, &clear(&view));
            if open && ends {
                lay(&mut ground, &plate, layer.opacity, layer.blend, 0..height as usize);
            } else {
                let pieces = pieces(layer, still, false);
                parts.push(Part { layer: i, plate: Some(plate), pieces });
            }
        }
        Some(Self { drawing, view, ground, parts })
    }

    /// The frame at this moment. `wet` is a mark still being made.
    pub fn frame(&self, clock: Clock, wet: Option<&Mark>) -> Pixmap {
        let mut frame = self.ground.clone();
        let scene = self.drawing.scene(clock);
        // All at once, to keep every core busy.
        let moving: Vec<_> = self
            .parts
            .iter()
            .flat_map(|p| &p.pieces)
            .filter_map(|p| if let Piece::Moving(placed) = p { Some(placed) } else { None })
            .collect();
        let made =
            render::share(moving.into_iter(), render::cores(), |p| p.mark.expand_at(scene, p.id));
        let mut made = made.iter();
        for part in &self.parts {
            let layer = &self.drawing.layers[part.layer];
            let wet = wet.filter(|_| part.layer == self.drawing.active);
            let wet = wet.map(|w| w.expand_at(scene, self.drawing.next_id()));
            let mut on = |onto: &mut Pixmap, view: &View| {
                let mut waiting: Vec<&[Shape]> = Vec::new();
                for piece in &part.pieces {
                    match piece {
                        Piece::Moving(_) => waiting.extend(made.next().map(Vec::as_slice)),
                        Piece::Still(shapes) => waiting.push(shapes),
                        Piece::Dry(dry) => {
                            render::draw_all(onto, &waiting, view);
                            waiting.clear();
                            lay(onto, dry, 1.0, Blend::Normal, 0..onto.height() as usize);
                        }
                    }
                }
                waiting.extend(wet.as_deref());
                render::draw_all(onto, &waiting, view);
            };
            match &part.plate {
                None => on(&mut frame, &self.view),
                Some(plate) => {
                    let rows = 0..frame.height() as usize;
                    if part.pieces.is_empty() && wet.is_none() {
                        lay(&mut frame, plate, layer.opacity, layer.blend, rows);
                    } else {
                        let mut plate = plate.clone();
                        on(&mut plate, &clear(&self.view));
                        lay(&mut frame, &plate, layer.opacity, layer.blend, rows);
                    }
                }
            }
        }
        frame
    }
}

/// The shapes of these marks, computed on all cores and kept in order.
pub fn expand(drawing: &Drawing, marks: &[Placed], clock: Clock) -> Vec<Shape> {
    let scene = drawing.scene(clock);
    let made = render::share(marks.iter(), render::cores(), |p| p.mark.expand_at(scene, p.id));
    made.into_iter().flatten().collect()
}
