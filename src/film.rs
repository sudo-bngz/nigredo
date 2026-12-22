//! Draws the frames of a film, and still pictures too: one frame.

use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::drawing::{Clock, Drawing};
use crate::geometry::{Placement, pt};
use crate::layer::{Blend, Layer, Placed, lay};
use crate::mark::{Ink, Mark, Shape};
use crate::render::{self, View};
use crate::timeline::{Pose, Turned};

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
        let first_moving = |l: &Layer| {
            let moves = |p: &Placed| l.is_stirred() || p.mark.moves();
            l.marks.iter().position(moves).unwrap_or(l.marks.len())
        };
        Self::set(drawing, view, [width, height], live, false, first_moving)
    }

    /// Takes another version of the drawing, if only the times of its layers have
    /// changed: nothing has to be drawn again then.
    pub fn retime(&mut self, drawing: &Arc<Drawing>) -> bool {
        let (a, b) = (&*self.drawing, &**drawing);
        let look = |l: &Layer| (l.visible, l.opacity, l.blend, l.is_timed(), l.is_stirred());
        let music =
            |d: &Drawing| d.excerpt.as_ref().map(|e| (Arc::as_ptr(&e.track), e.from, e.every));
        let same = (a.seed, a.paper, a.active) == (b.seed, b.paper, b.active)
            && music(a) == music(b)
            && a.layers.len() == b.layers.len()
            && a.layers.iter().zip(&b.layers).all(|(a, b)| {
                look(a) == look(b)
                    && a.marks.len() == b.marks.len()
                    && a.marks
                        .iter()
                        .zip(&b.marks)
                        .all(|(a, b)| a.id == b.id && Arc::ptr_eq(&a.mark, &b.mark))
            });
        if same {
            self.drawing = drawing.clone();
        }
        same
    }

    /// The drawing as it is at its own moment.
    pub fn still(drawing: &Drawing, view: &View, width: u32, height: u32) -> Option<Pixmap> {
        let drawing = Arc::new(drawing.clone());
        if drawing.plays && drawing.layers.iter().any(Layer::is_timed) {
            let clock = drawing.clock;
            return Self::new(drawing, *view, width, height, false).map(|s| s.frame(clock, None));
        }
        // Nothing moves in a still picture, so that all of it is the ground.
        Self::set(drawing, *view, [width, height], false, true, |l| l.marks.len()).map(|s| s.ground)
    }

    fn set(
        drawing: Arc<Drawing>,
        view: View,
        [width, height]: [u32; 2],
        live: bool,
        // In a still picture everything is there, whatever the time.
        fixed: bool,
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
            let moves = |p: &Placed| layer.is_stirred() || p.mark.moves();
            for run in layer.marks[still..].chunk_by(|a, b| moves(a) == moves(b)) {
                if moves(&run[0]) {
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
            let timed = layer.is_timed() && !fixed;
            let plain = !timed && layer.is_plain() && (first || !(waits || layer.erases()));
            first = false;
            let shapes = expand(&drawing, &layer.marks[..still], drawing.clock);
            let open = parts.is_empty();
            let ends = still == layer.marks.len() && !waits && !timed;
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
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        let sheet = (width as f32 / self.view.scale, height as f32 / self.view.scale);
        let middle = pt(self.view.origin.x + sheet.0 / 2.0, self.view.origin.y + sheet.1 / 2.0);
        // How each layer is now, and the knobs that are turned in it.
        let casts: Vec<Cast> = (self.parts.iter())
            .map(|part| {
                let layer = &self.drawing.layers[part.layer];
                let pose = layer.pose(clock.now);
                let place = pose.and_then(|p| Some((p.placement(middle, sheet)?, p.size)));
                let half = pose.filter(|p| p.drawn < 1.0);
                let anew = (place.is_some() || half.is_some()).then(|| match half {
                    Some(pose) => first_gestures(&layer.marks, pose.drawn),
                    None => layer.marks.clone(),
                });
                Cast { pose, place, anew, turned: layer.turned(clock.now) }
            })
            .collect();
        // All at once, to keep every core busy.
        let mut jobs: Vec<(&Cast, &Placed)> = Vec::new();
        for (part, cast) in self.parts.iter().zip(&casts).filter(|(_, c)| c.pose.is_some()) {
            match &cast.anew {
                Some(marks) => jobs.extend(marks.iter().map(|p| (cast, p))),
                None => jobs.extend(part.pieces.iter().filter_map(|p| match p {
                    Piece::Moving(placed) => Some((cast, placed)),
                    _ => None,
                })),
            }
        }
        let made = render::share(jobs.into_iter(), render::cores(), |(cast, p)| {
            let mut shapes = p.mark.expand_turned(scene, p.id, &cast.turned);
            if let Some((place, size)) = &cast.place {
                shapes.iter_mut().for_each(|s| *s = s.placed(place, *size));
            }
            shapes
        });
        let mut made = made.iter();
        for (part, cast) in self.parts.iter().zip(&casts) {
            let layer = &self.drawing.layers[part.layer];
            let wet = wet.filter(|_| part.layer == self.drawing.active);
            let wet = wet.map(|w| w.expand_at(scene, self.drawing.next_id()));
            let there = cast.pose.is_some();
            if !there && wet.is_none() {
                continue;
            }
            let mut on = |onto: &mut Pixmap, view: &View| {
                let mut waiting: Vec<&[Shape]> = Vec::new();
                if let Some(marks) = cast.anew.as_ref().filter(|_| there) {
                    for shapes in made.by_ref().take(marks.len()) {
                        waiting.push(shapes);
                    }
                }
                for piece in part.pieces.iter().filter(|_| there && cast.anew.is_none()) {
                    match piece {
                        Piece::Moving(_) => {
                            if let Some(shapes) = made.next() {
                                waiting.push(shapes);
                            }
                        }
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
            let Some(plate) = &part.plate else {
                on(&mut frame, &self.view);
                continue;
            };
            let opacity = cast.pose.map_or(layer.opacity, |p| p.opacity);
            let mask = cast.pose.and_then(|p| p.mask);
            let rows = 0..height;
            let ready = there && cast.anew.is_none();
            if ready && part.pieces.is_empty() && wet.is_none() && mask.is_none() {
                lay(&mut frame, plate, opacity, layer.blend, rows);
                continue;
            }
            // Its shapes went elsewhere: what was drawn at its place is no use.
            let fresh = if ready { None } else { Pixmap::new(width as u32, height as u32) };
            let mut plate = fresh.unwrap_or_else(|| plate.clone());
            on(&mut plate, &clear(&self.view));
            if let Some(mask) = mask {
                let bands = plate.data_mut().chunks_mut(width * 4 * 32).enumerate();
                render::share(bands, render::cores(), |(i, band)| {
                    mask.apply(band, i * 32, (width, height));
                });
            }
            lay(&mut frame, &plate, opacity, layer.blend, rows);
        }
        frame
    }
}

/// What a layer does in a frame.
struct Cast {
    /// `None` when it is not in the film at this moment.
    pose: Option<Pose>,
    /// Where its shapes go, and their scale.
    place: Option<(Placement, f32)>,
    /// All its marks, when nothing that is already drawn can serve.
    anew: Option<Vec<Placed>>,
    turned: Vec<Turned>,
}

/// The marks as they were after this share of the time that the hand took.
fn first_gestures(marks: &[Placed], share: f32) -> Vec<Placed> {
    // The pauses between marks are left out.
    let mut left = marks.iter().map(|p| p.mark.lasts()).sum::<f32>() * share;
    let mut out = Vec::new();
    for placed in marks {
        let lasts = placed.mark.lasts();
        if left >= lasts {
            out.push(placed.clone());
        } else if left > 0.0 {
            let mark = Arc::new(placed.mark.first(left));
            out.push(Placed { mark, ..placed.clone() });
        }
        left -= lasts;
    }
    out
}

/// The shapes of these marks, computed on all cores and kept in order.
pub fn expand(drawing: &Drawing, marks: &[Placed], clock: Clock) -> Vec<Shape> {
    let scene = drawing.scene(clock);
    let made = render::share(marks.iter(), render::cores(), |p| p.mark.expand_at(scene, p.id));
    made.into_iter().flatten().collect()
}
