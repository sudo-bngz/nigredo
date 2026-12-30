//! Draws the frames of a film, and still pictures too: one frame.

use std::sync::{Arc, OnceLock};

use tiny_skia::Pixmap;

use crate::drawing::{Clock, Drawing};
use crate::effect::{Effect, Lens, apply};
use crate::geometry::{Placement, Point, pt};
use crate::layer::{Blend, Group, Layer, Placed, acts, lay};
use crate::mark::{Ink, Mark, Shape};
use crate::render::{self, View};
use crate::timeline::{Pose, Target, Turned, turned_effects};

/// A drawing ready to be filmed. What never moves is drawn once.
pub struct Stage {
    drawing: Arc<Drawing>,
    view: View,
    /// All that is under the first thing that moves.
    ground: Pixmap,
    /// What is above it, from the bottom.
    items: Vec<Item>,
    /// Everything is there and at rest, whatever the time.
    fixed: bool,
    /// The only frame there is, when nothing moves.
    only: OnceLock<Pixmap>,
}

/// Something that is laid on the sheet.
struct Item {
    /// The place of the group whose layers are laid together first, or `None` for
    /// one layer by itself.
    group: Option<usize>,
    parts: Vec<Part>,
    /// All the group, if it is at rest.
    baked: Option<Pixmap>,
}

struct Part {
    layer: usize,
    /// The marks before the first that moves, drawn once, or `None` when they are
    /// in the ground and the others can be drawn on it.
    plate: Option<Arc<Pixmap>>,
    /// The other marks, from the bottom.
    pieces: Vec<Piece>,
    /// The plate with its effects, if all of it is at rest.
    baked: Option<Pixmap>,
    /// Nothing moves in it, not even its time.
    rests: bool,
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

/// What was already drawn of each layer, not to draw it again when only its
/// effects change, or when a mark comes after the others.
#[derive(Default)]
pub struct Plates {
    /// The latest last.
    list: Vec<Plate>,
}

struct Plate {
    of: PlateOf,
    marks: Vec<Placed>,
    picture: Arc<Pixmap>,
}

type PlateOf = ([u32; 2], View, u64, Clock);

impl Plates {
    fn get(&mut self, drawing: &Drawing, view: &View, size: [u32; 2], marks: &[Placed]) -> Plate {
        let of = (size, *view, drawing.seed, drawing.clock);
        let same = |(a, b): (&Placed, &Placed)| a.id == b.id && Arc::ptr_eq(&a.mark, &b.mark);
        let begins = |p: &Plate| {
            p.of == of && p.marks.len() <= marks.len() && p.marks.iter().zip(marks).all(same)
        };
        let known = self.list.iter().filter(|p| begins(p)).max_by_key(|p| p.marks.len());
        let (done, picture) = match known {
            Some(p) => (p.marks.len(), p.picture.clone()),
            None => (0, Arc::new(render::blank(size))),
        };
        let picture = if done < marks.len() {
            let mut picture = Arc::unwrap_or_clone(picture);
            render::draw(&mut picture, &expand(drawing, &marks[done..], drawing.clock), view);
            Arc::new(picture)
        } else {
            picture
        };
        Plate { of, marks: marks.to_vec(), picture }
    }

    /// Keeps those of the last two sizes: it gets coarser while a knob turns.
    fn keep(&mut self, new: Vec<Plate>) {
        let Some(now) = new.first().map(|p| p.of) else {
            return;
        };
        let last = self.list.iter().rev().map(|p| p.of).find(|of| *of != now);
        self.list.retain(|p| Some(p.of) == last);
        self.list.extend(new);
    }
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
        Self::set(drawing, view, [width, height], live, None)
    }

    /// The same without the film: layers do not come and go, and nothing moves.
    pub fn resting(
        drawing: Arc<Drawing>,
        view: View,
        width: u32,
        height: u32,
        plates: &mut Plates,
    ) -> Option<Self> {
        Self::set(drawing, view, [width, height], true, Some(plates))
    }

    /// Takes another version of the drawing, if only the times of its layers or the
    /// effects of the sheet have changed: no layer has to be drawn again then.
    pub fn retime(&mut self, drawing: &Arc<Drawing>) -> bool {
        let (a, b) = (&*self.drawing, &**drawing);
        let kind = |l: &Layer| (l.is_timed(), l.is_stirred());
        let same = a.layers.len() == b.layers.len()
            && a.layers.iter().zip(&b.layers).all(|(a, b)| kind(a) == kind(b))
            && {
                // With the same times, are they the same?
                let mut bare = b.clone();
                for (to, from) in bare.layers.iter_mut().zip(&a.layers) {
                    (to.clips, to.lanes) = (from.clips.clone(), from.lanes.clone());
                }
                bare.effects.clone_from(&a.effects);
                bare.lanes.clone_from(&a.lanes);
                bare.is_same(a)
            };
        if same {
            if a.effects != b.effects || a.lanes != b.lanes {
                self.only = OnceLock::new();
            }
            self.drawing = drawing.clone();
        }
        same
    }

    /// The drawing as it is at its own moment.
    pub fn still(drawing: &Drawing, view: &View, width: u32, height: u32) -> Option<Pixmap> {
        let clock = drawing.clock;
        let fixed = !(drawing.plays && drawing.is_timed());
        let drawing = Arc::new(drawing.clone());
        let mut plates = Plates::default();
        let plates = fixed.then_some(&mut plates);
        let stage = Self::set(drawing, *view, [width, height], false, plates)?;
        Some(stage.frame(clock, None))
    }

    fn lens(&self, clock: Clock, whole: bool) -> Lens {
        lens(&self.drawing, &self.view, if self.fixed { self.drawing.clock } else { clock }, whole)
    }

    fn set(
        drawing: Arc<Drawing>,
        view: View,
        [width, height]: [u32; 2],
        live: bool,
        rests: Option<&mut Plates>,
    ) -> Option<Self> {
        let fixed = rests.is_some();
        // With someone at the knobs, what is drawn is kept.
        let mut kept = rests.filter(|_| live);
        let mut fresh: Vec<Plate> = Vec::new();
        let mut ground = match view.paper {
            Some(paper) => render::paper(width, height, paper)?,
            None => Pixmap::new(width, height)?,
        };
        let moves = |l: &Layer, p: &Placed| !fixed && (l.is_stirred() || p.mark.moves());
        let lives = |list: &[Effect]| !fixed && list.iter().any(Effect::lives);
        let mut plates = PLATES;
        // The marks from the first that moves. `paper` when paper ink is an ink like
        // another there: elsewhere it erases, which a picture cannot do.
        let mut pieces = |layer: &Layer, still: usize, paper: bool| -> Vec<Piece> {
            let mut out = Vec::new();
            for run in layer.marks[still..].chunk_by(|a, b| moves(layer, a) == moves(layer, b)) {
                if moves(layer, &run[0]) {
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
        let rows = 0..height as usize;
        let mut items: Vec<Item> = Vec::new();
        let mut first = true;
        let seen: Vec<usize> =
            (0..drawing.layers.len()).filter(|i| drawing.shows(&drawing.layers[*i])).collect();
        // A group that does nothing is as if it were not there.
        let apart = |i: usize| {
            let id = drawing.layers[i].group?;
            drawing.groups.iter().position(|g| g.id == id && !g.is_plain())
        };
        for run in seen.chunk_by(|a, b| apart(*a).is_some() && apart(*a) == apart(*b)) {
            let group = apart(run[0]);
            let mut parts = Vec::new();
            for &i in run {
                let layer = &drawing.layers[i];
                let still = layer.marks.iter().position(|p| moves(layer, p));
                let still = still.unwrap_or(layer.marks.len());
                let waits = live && i == drawing.active;
                // Under the first layer there is only paper, which paper ink shows.
                let timed = layer.is_timed() && !fixed;
                let plain = group.is_none()
                    && !timed
                    && layer.is_plain()
                    && (first || !(waits || layer.erases()));
                first = false;
                let shapes = || expand(&drawing, &layer.marks[..still], drawing.clock);
                let open = items.is_empty() && group.is_none();
                let quiet = still == layer.marks.len() && !lives(&layer.effects);
                let rests = quiet && !timed;
                if open && plain && kept.is_none() {
                    render::draw(&mut ground, &shapes(), &view);
                    if !rests || waits {
                        let pieces = pieces(layer, still, true);
                        parts.push(Part { layer: i, plate: None, pieces, baked: None, rests });
                    }
                    continue;
                }
                let plate = match &mut kept {
                    Some(plates) => {
                        let bare = clear(&view);
                        let plate = plates.get(&drawing, &bare, [width, height], &layer.marks);
                        let picture = plate.picture.clone();
                        fresh.push(plate);
                        picture
                    }
                    None => {
                        let mut plate = Pixmap::new(width, height)?;
                        render::draw(&mut plate, &shapes(), &clear(&view));
                        Arc::new(plate)
                    }
                };
                // Lines may turn the knobs of its effects.
                let turns = layer.lanes.iter().any(|l| matches!(l.target, Target::Effect { .. }));
                let bakes = quiet && acts(&layer.effects) && (fixed || !turns);
                let baked = bakes.then(|| {
                    let mut baked = (*plate).clone();
                    apply(&mut baked, &layer.effects, &lens(&drawing, &view, drawing.clock, false));
                    baked
                });
                if open && rests && !waits {
                    let plate = baked.as_ref().unwrap_or(&*plate);
                    lay(&mut ground, plate, layer.opacity, layer.blend, rows.clone());
                } else {
                    let pieces = pieces(layer, still, false);
                    parts.push(Part { layer: i, plate: Some(plate), pieces, baked, rests });
                }
            }
            let Some(g) = group else {
                items.extend(parts.into_iter().map(|p| Item {
                    group: None,
                    parts: vec![p],
                    baked: None,
                }));
                continue;
            };
            let g_ref = &drawing.groups[g];
            let rests = !lives(&g_ref.effects) && parts.iter().all(|p| p.rests);
            let baked = if rests {
                let mut all = Pixmap::new(width, height)?;
                for p in &parts {
                    let layer = &drawing.layers[p.layer];
                    if let Some(plate) = p.baked.as_ref().or(p.plate.as_deref()) {
                        lay(&mut all, plate, layer.opacity, layer.blend, rows.clone());
                    }
                }
                apply(&mut all, &g_ref.effects, &lens(&drawing, &view, drawing.clock, false));
                Some(all)
            } else {
                None
            };
            let waits = live && run.contains(&drawing.active);
            match baked {
                Some(all) if items.is_empty() && !waits => {
                    lay(&mut ground, &all, g_ref.opacity, g_ref.blend, rows.clone());
                }
                baked => items.push(Item { group: Some(g), parts, baked }),
            }
        }
        if let Some(plates) = kept {
            plates.keep(fresh);
        }
        Some(Self { drawing, view, ground, items, fixed, only: OnceLock::new() })
    }

    /// Whether every frame is the same.
    fn rests(&self) -> bool {
        let lives = |list: &[Effect]| list.iter().any(Effect::lives);
        let quiet = |i: &Item| i.baked.is_some() || i.parts.iter().all(|p| p.rests);
        let sheet = lives(&self.drawing.effects) || !self.drawing.lanes.is_empty();
        self.fixed || !sheet && self.items.iter().all(quiet)
    }

    /// The frame at this moment. `wet` is a mark still being made.
    pub fn frame(&self, clock: Clock, wet: Option<&Mark>) -> Pixmap {
        if wet.is_none() && self.rests() {
            return self.only.get_or_init(|| self.shoot(clock, None)).clone();
        }
        self.shoot(clock, wet)
    }

    fn shoot(&self, clock: Clock, wet: Option<&Mark>) -> Pixmap {
        let mut frame = self.ground.clone();
        let clock = if self.fixed { self.drawing.clock } else { clock };
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        let sheet = (width as f32 / self.view.scale, height as f32 / self.view.scale);
        let middle = pt(self.view.origin.x + sheet.0 / 2.0, self.view.origin.y + sheet.1 / 2.0);
        let here = |i: &Item| {
            wet.filter(|_| i.parts.iter().any(|p| p.layer == self.drawing.active)).is_some()
        };
        // A group at rest has nothing to be computed.
        let used = |i: &Item| i.baked.is_none() || here(i);
        // How each layer is now, and the knobs that are turned in it.
        let casts: Vec<Vec<Cast>> = (self.items.iter())
            .map(|item| {
                let parts = item.parts.iter().filter(|_| used(item));
                parts.map(|part| self.cast(part, clock, middle, sheet)).collect()
            })
            .collect();
        // All at once, to keep every core busy.
        let mut jobs: Vec<(&Cast, &Placed)> = Vec::new();
        for (item, casts) in self.items.iter().zip(&casts) {
            for (part, cast) in item.parts.iter().zip(casts).filter(|(_, c)| c.pose.is_some()) {
                match &cast.anew {
                    Some(marks) => jobs.extend(marks.iter().map(|p| (cast, p))),
                    None => jobs.extend(part.pieces.iter().filter_map(|p| match p {
                        Piece::Moving(placed) => Some((cast, placed)),
                        _ => None,
                    })),
                }
            }
        }
        let made = render::share(jobs.into_iter(), render::cores(), |(cast, p)| {
            let mut scene = self.drawing.scene(cast.clock);
            scene.plays |= !self.fixed;
            let mut shapes = p.mark.expand_turned(scene, p.id, &cast.turned);
            for (place, size) in &cast.places {
                shapes.iter_mut().for_each(|s| *s = s.placed(place, *size));
            }
            shapes
        });
        let mut made = made.iter();
        for (item, casts) in self.items.iter().zip(&casts) {
            let Some(g) = item.group.map(|g| &self.drawing.groups[g]) else {
                for (part, cast) in item.parts.iter().zip(casts) {
                    self.put(&mut frame, part, cast, &mut made, wet);
                }
                continue;
            };
            let rows = 0..height;
            if let Some(all) = item.baked.as_ref().filter(|_| !used(item)) {
                lay(&mut frame, all, g.opacity, g.blend, rows);
                continue;
            }
            let Some(mut all) = Pixmap::new(width as u32, height as u32) else {
                continue;
            };
            for (part, cast) in item.parts.iter().zip(casts) {
                self.put(&mut all, part, cast, &mut made, wet);
            }
            apply(&mut all, &g.effects, &self.lens(clock, false));
            lay(&mut frame, &all, g.opacity, g.blend, rows);
        }
        let d = &self.drawing;
        let lined = !self.fixed && !d.lanes.is_empty();
        let effects = lined.then(|| turned_effects(&d.effects, &d.lanes, clock.now));
        let effects = effects.as_ref().unwrap_or(&d.effects);
        apply(&mut frame, effects, &self.lens(clock, self.view.paper.is_some()));
        if lined {
            dim(&mut frame, d.light_at(clock.now));
        }
        frame
    }

    fn cast(&self, part: &Part, clock: Clock, middle: Point, sheet: (f32, f32)) -> Cast {
        let layer = &self.drawing.layers[part.layer];
        if self.fixed {
            let pose = Some(Pose::resting(layer.opacity));
            let effects = layer.effects.clone();
            return Cast {
                clock,
                pose,
                places: Vec::new(),
                anew: None,
                turned: Vec::new(),
                effects,
            };
        }
        let pose = layer.pose(clock.now);
        // First as its own rounds have it, then as the film does.
        let both = [layer.inner_pose(clock.now), pose].into_iter().flatten();
        let places = both.filter_map(|p| Some((p.placement(middle, sheet)?, p.size)));
        let places: Vec<_> = places.filter(|_| pose.is_some()).collect();
        let half = pose.filter(|p| p.drawn < 1.0);
        let anew = (!places.is_empty() || half.is_some()).then(|| match half {
            Some(pose) => first_gestures(&layer.marks, pose.drawn),
            None => layer.marks.clone(),
        });
        let (turned, effects) = (layer.turned(clock.now), layer.effects_at(clock.now));
        Cast { clock: layer.clock(clock), pose, places, anew, turned, effects }
    }

    /// Lays a layer over what is there already.
    fn put(
        &self,
        frame: &mut Pixmap,
        part: &Part,
        cast: &Cast,
        made: &mut std::slice::Iter<'_, Vec<Shape>>,
        wet: Option<&Mark>,
    ) {
        let layer = &self.drawing.layers[part.layer];
        let (width, height) = (frame.width() as usize, frame.height() as usize);
        let wet = wet.filter(|_| part.layer == self.drawing.active);
        let wet = wet.map(|w| w.expand_at(self.drawing.scene(cast.clock), self.drawing.next_id()));
        let there = cast.pose.is_some();
        if !there && wet.is_none() {
            return;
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
            on(frame, &self.view);
            return;
        };
        let opacity = cast.pose.map_or(layer.opacity, |p| p.opacity);
        let mask = cast.pose.and_then(|p| p.mask);
        let rows = 0..height;
        let ready = there && cast.anew.is_none();
        // What was drawn once serves as it is.
        let kept = part.baked.as_ref().or((!acts(&cast.effects)).then_some(&**plate));
        let kept = kept.filter(|_| ready && part.pieces.is_empty() && wet.is_none());
        if let (Some(kept), None) = (kept, mask) {
            lay(frame, kept, opacity, layer.blend, rows);
            return;
        }
        let mut plate = match kept {
            Some(kept) => kept.clone(),
            None => {
                // Its shapes went elsewhere: what was drawn at its place is no use.
                let new = || Pixmap::new(width as u32, height as u32);
                let fresh = if ready { None } else { new() };
                let mut plate = fresh.unwrap_or_else(|| (**plate).clone());
                on(&mut plate, &clear(&self.view));
                apply(&mut plate, &cast.effects, &self.lens(cast.clock, false));
                plate
            }
        };
        if let Some(mask) = mask {
            let bands = plate.data_mut().chunks_mut(width * 4 * 32).enumerate();
            render::share(bands, render::cores(), |(i, band)| {
                mask.apply(band, i * 32, (width, height));
            });
        }
        lay(frame, &plate, opacity, layer.blend, rows);
    }
}

/// Takes light away from a whole picture.
fn dim(frame: &mut Pixmap, light: f32) {
    if light < 1.0 {
        let by = (light.max(0.0) * 256.0) as u32;
        for pixel in frame.data_mut().as_chunks_mut::<4>().0 {
            for v in &mut pixel[..3] {
                *v = ((u32::from(*v) * by) >> 8) as u8;
            }
        }
    }
}

fn lens(drawing: &Drawing, view: &View, clock: Clock, whole: bool) -> Lens {
    Lens {
        scale: view.scale,
        origin: view.origin,
        paper: drawing.paper,
        whole,
        seed: drawing.seed,
        clock,
    }
}

/// What a layer does in a frame.
struct Cast {
    /// Its own time.
    clock: Clock,
    /// `None` when it is not in the film at this moment.
    pose: Option<Pose>,
    /// Where its shapes go, one move after the other, and their scale.
    places: Vec<(Placement, f32)>,
    /// All its marks, when nothing that is already drawn can serve.
    anew: Option<Vec<Placed>>,
    turned: Vec<Turned>,
    effects: Vec<Effect>,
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

/// Lays the pictures of the layers on the paper as the drawing has them, with
/// their effects and their groups. Each comes with the place of its layer.
pub fn assemble(
    drawing: &Drawing,
    mut sheet: Pixmap,
    layers: Vec<(usize, Pixmap)>,
    view: &View,
    clock: Clock,
) -> Pixmap {
    let (width, height) = (sheet.width(), sheet.height());
    let rows = 0..height as usize;
    let bare = lens(drawing, view, clock, false);
    let group = |i: usize| drawing.group_of(&drawing.layers[i]).filter(|g| !g.is_plain());
    let mut open: Option<(&Group, Pixmap)> = None;
    let close = |sheet: &mut Pixmap, open: Option<(&Group, Pixmap)>| {
        if let Some((g, mut all)) = open {
            apply(&mut all, &g.effects, &bare);
            lay(sheet, &all, g.opacity, g.blend, rows.clone());
        }
    };
    for (i, mut plate) in layers {
        let (layer, mine) = (&drawing.layers[i], group(i));
        apply(&mut plate, &layer.effects_at(clock.now), &bare);
        if open.as_ref().map(|o| o.0.id) != mine.map(|g| g.id) {
            close(&mut sheet, open.take());
            open = mine.map(|g| (g, render::blank([width, height])));
        }
        let onto = open.as_mut().map_or(&mut sheet, |o| &mut o.1);
        lay(onto, &plate, layer.opacity, layer.blend, rows.clone());
    }
    close(&mut sheet, open);
    apply(&mut sheet, &drawing.effects, &lens(drawing, view, clock, view.paper.is_some()));
    sheet
}
