use std::sync::Arc;

use crate::chance::fresh_seed;
use crate::effect::Effect;
use crate::geometry::{Bounds, Point, pt};
use crate::layer::{Group, Layer, Placed, acts};
use crate::live::Pad;
use crate::mark::{Colour, Mark, Shape};
use crate::render::{self, View};
use crate::timeline::{Lane, Round, Target};
use crate::track::Excerpt;

/// The moment of the film. A still drawing stays at 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    /// Seconds since the beginning of the loop.
    pub now: f32,
    /// Seconds before everything is back where it was.
    pub length: f32,
}

impl Default for Clock {
    fn default() -> Self {
        Self { now: 0.0, length: 8.0 }
    }
}

impl Clock {
    /// How far something has gone at this speed, in turns. The speed is adjusted
    /// so that a loop holds a whole number of turns, hence no jump at its end.
    pub fn turns(&self, speed: f32) -> f32 {
        self.whole(speed) as f32 * self.share()
    }

    /// The turns made in a whole loop: at least one, unless it stands still.
    pub fn whole(&self, speed: f32) -> i64 {
        if speed.abs() < 0.005 {
            return 0;
        }
        let turns = (speed * self.length).round() as i64;
        if turns == 0 { speed.signum() as i64 } else { turns }
    }

    /// The part of the loop already gone, from 0 to 1.
    pub fn share(&self) -> f32 {
        self.now / self.length.max(0.01)
    }
}

/// What a mark needs to know besides itself.
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a> {
    pub seed: u64,
    pub clock: Clock,
    pub excerpt: Option<&'a Excerpt>,
    /// The film goes: gestures that loop are where they are at this moment. At rest
    /// they are whole.
    pub plays: bool,
}

#[derive(Clone, Debug)]
pub struct Drawing {
    pub seed: u64,
    pub paper: Colour,
    /// From the bottom to the top. There is always at least one.
    pub layers: Vec<Layer>,
    pub groups: Vec<Group>,
    /// The only layers and groups to be seen while one works, or none for all of
    /// them. No file keeps it.
    pub solo: Vec<Pad>,
    /// What is played together in front of people.
    pub scenes: Vec<crate::live::Scene>,
    /// The knobs that turn while it is played.
    pub dials: [crate::dial::Dial; crate::dial::DIALS],
    /// What is done to the whole sheet, its paper included.
    pub effects: Vec<Effect>,
    /// What moves in the whole sheet as the film goes: its effects, and its light,
    /// which is its opacity.
    pub lanes: Vec<Lane>,
    /// The layer being drawn on.
    pub active: usize,
    pub clock: Clock,
    /// The music it moves to.
    pub excerpt: Option<Excerpt>,
    /// It is a moment of the film: layers come and go, and knobs move. A still
    /// drawing shows all of it at rest.
    pub plays: bool,
}

impl Default for Drawing {
    fn default() -> Self {
        Self::with_seed(fresh_seed())
    }
}

impl Drawing {
    pub fn with_seed(seed: u64) -> Self {
        Self {
            seed,
            paper: [255; 3],
            layers: vec![Layer::new("Layer 1")],
            groups: Vec::new(),
            solo: Vec::new(),
            scenes: Vec::new(),
            dials: Default::default(),
            effects: Vec::new(),
            lanes: Vec::new(),
            active: 0,
            clock: Clock::default(),
            excerpt: None,
            plays: false,
        }
    }

    pub fn scene(&self, clock: Clock) -> Scene<'_> {
        Scene { seed: self.seed, clock, excerpt: self.excerpt.as_ref(), plays: self.plays }
    }

    /// Whether something of it depends on the moment of the film, besides marks.
    pub fn is_timed(&self) -> bool {
        !self.lanes.is_empty() || self.visible().any(Layer::is_timed)
    }

    /// Puts everything at the same bars when the tempo changes.
    pub fn stretch(&mut self, by: f32) {
        self.layers.iter_mut().for_each(|l| l.stretch(by));
        self.lanes.iter_mut().flat_map(|l| &mut l.points).for_each(|p| p.0 *= by);
    }

    /// How bright the whole sheet is at a moment of the film.
    pub fn light_at(&self, now: f32) -> f32 {
        let lane = self.lanes.iter().find(|l| l.target == Target::Opacity);
        lane.map_or(1.0, |l| l.at(now))
    }

    /// The end of the last clip.
    pub fn ends(&self) -> f32 {
        self.layers.iter().flat_map(|l| l.clips.iter().flatten()).map(|c| c.to).fold(0.0, f32::max)
    }

    /// The loop of the stage, when the film is a set that was played there.
    pub fn round(&self) -> Option<Round> {
        let clips = self.layers.iter().flat_map(|l| l.clips.iter().flatten());
        let round = clips.filter_map(|c| c.round).find(Round::is_played)?;
        let by = round.times as f32;
        Some(Round {
            takes: round.takes / by,
            length: round.length / by,
            beats: round.beats / by,
            times: 1,
            ..round
        })
    }

    /// Adds a mark to the layer being drawn on.
    pub fn draw(&mut self, mark: Mark) {
        let id = self.next_id();
        if let Some(layer) = self.layers.get_mut(self.active) {
            layer.marks.push(Placed { id, maker: None, mark: Arc::new(mark) });
        }
    }

    /// The number that the next mark will have.
    pub fn next_id(&self) -> usize {
        self.placed().map(|p| p.id + 1).max().unwrap_or(0)
    }

    /// All the marks, hidden ones included, from the bottom to the top.
    pub fn placed(&self) -> impl Iterator<Item = &Placed> {
        self.layers.iter().flat_map(|l| &l.marks)
    }

    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(|l| l.marks.is_empty())
    }

    /// The layers that are seen.
    pub fn visible(&self) -> impl Iterator<Item = &Layer> {
        self.layers.iter().filter(|l| self.shows(l))
    }

    /// Whether neither the layer nor its group is hidden, nor left out by others that
    /// are seen alone.
    pub fn shows(&self, layer: &Layer) -> bool {
        self.is_open(layer) && !self.is_left_out(layer)
    }

    /// Whether neither the layer nor its group is hidden.
    pub fn is_open(&self, layer: &Layer) -> bool {
        layer.visible && self.group_of(layer).is_none_or(|g| g.visible)
    }

    /// Whether others are seen alone.
    fn is_left_out(&self, layer: &Layer) -> bool {
        let is = |l: &Layer, pad: &Pad| match pad {
            Pad::Layer(id) => l.id == *id,
            Pad::Group(id) => l.group == Some(*id),
        };
        // One that is gone leaves nobody out.
        let there = |pad: &&Pad| self.layers.iter().any(|l| is(l, pad));
        let mut solo = self.solo.iter().filter(there).peekable();
        solo.peek().is_some() && !solo.any(|pad| is(layer, pad))
    }

    pub fn group_of(&self, layer: &Layer) -> Option<&Group> {
        self.group(layer.group?)
    }

    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The places of the layers of a group, from the bottom.
    pub fn members(&self, id: u32) -> Vec<usize> {
        let all = self.layers.iter().enumerate();
        all.filter(|(_, l)| l.group == Some(id)).map(|(i, _)| i).collect()
    }

    /// Whether some picture is changed once it is drawn, beyond laying layers.
    pub fn has_effects(&self) -> bool {
        acts(&self.effects)
            || self
                .visible()
                .any(|l| acts(&l.effects) || self.group_of(l).is_some_and(|g| !g.is_plain()))
    }

    /// Puts the layers of each group beside each other, and forgets the groups
    /// that have none. The highest layer of a group keeps its place.
    pub fn tidy_groups(&mut self) {
        let active = self.active;
        let old = std::mem::take(&mut self.layers);
        let mut out: Vec<(usize, Layer)> = Vec::with_capacity(old.len());
        for (i, mut layer) in old.into_iter().enumerate().rev() {
            if self.groups.iter().all(|g| Some(g.id) != layer.group) {
                layer.group = None;
            }
            // From the top: a layer goes right under the last one of its group.
            let last = layer.group.and_then(|g| out.iter().rposition(|(_, l)| l.group == Some(g)));
            match last {
                Some(k) => out.insert(k + 1, (i, layer)),
                None => out.push((i, layer)),
            }
        }
        out.reverse();
        self.active = out.iter().position(|(i, _)| *i == active).unwrap_or(0);
        self.layers = out.into_iter().map(|(_, l)| l).collect();
        let layers = &self.layers;
        self.groups.retain(|g| layers.iter().any(|l| l.group == Some(g.id)));
    }

    /// Puts these layers together, in their order, over the first `under` ones that
    /// are not among them. `group` is the one they enter, if that changes.
    pub fn carry(&mut self, which: &[usize], under: usize, group: Option<Option<u32>>) {
        let under = (0..under.min(self.layers.len())).filter(|i| !which.contains(i)).count();
        let active = self.active;
        let all = std::mem::take(&mut self.layers).into_iter().enumerate();
        let (taken, mut rest): (Vec<_>, Vec<_>) = all.partition(|(i, _)| which.contains(i));
        rest.splice(under..under, taken);
        for (i, layer) in &mut rest {
            if let Some(group) = group.filter(|_| which.contains(i)) {
                layer.group = group;
            }
        }
        self.active = rest.iter().position(|(i, _)| *i == active).unwrap_or(0);
        self.layers = rest.into_iter().map(|(_, l)| l).collect();
        self.tidy_groups();
    }

    /// Gathers these layers in a new group, and returns its number.
    pub fn gather(&mut self, which: &[usize]) -> u32 {
        let id = self.groups.iter().map(|g| g.id + 1).max().unwrap_or(1);
        let taken = |n: &u32| self.groups.iter().any(|g| g.name == format!("Group {n}"));
        let n = (1..).find(|n| !taken(n)).unwrap_or(1);
        self.groups.push(Group::new(id, format!("Group {n}")));
        for i in which {
            if let Some(layer) = self.layers.get_mut(*i) {
                layer.group = Some(id);
            }
        }
        self.tidy_groups();
        id
    }

    /// Whether it is what `old` was, with more marks after those of each layer.
    pub fn follows(&self, old: &Self) -> bool {
        let shorter = |(l, o): (&Layer, &Layer)| o.marks.len() <= l.marks.len();
        if self.layers.len() != old.layers.len()
            || !self.layers.iter().zip(&old.layers).all(shorter)
        {
            return false;
        }
        let mut then = self.clone();
        for (l, o) in then.layers.iter_mut().zip(&old.layers) {
            l.marks.truncate(o.marks.len());
        }
        then.is_same(old)
    }

    /// The very same drawing, if only the moment is another. Marks are compared
    /// by their address, which costs nothing.
    pub fn is_same(&self, o: &Self) -> bool {
        let layer = |(a, b): (&Layer, &Layer)| {
            let look = |l: &Layer| (l.visible, l.locked, l.opacity, l.blend, l.group);
            look(a) == look(b)
                && a.clips == b.clips
                && a.lanes == b.lanes
                && a.inner == b.inner
                && a.effects == b.effects
                && a.marks.len() == b.marks.len()
                && a.marks
                    .iter()
                    .zip(&b.marks)
                    .all(|(a, b)| a.id == b.id && Arc::ptr_eq(&a.mark, &b.mark))
        };
        let group = |(a, b): (&Group, &Group)| {
            let look = |g: &Group| (g.id, g.visible, g.opacity, g.blend);
            look(a) == look(b) && a.effects == b.effects
        };
        let music = |d: &Self| d.excerpt.as_ref().map(|e| (Arc::as_ptr(&e.track), e.from, e.every));
        (self.seed, self.paper, self.active, self.plays) == (o.seed, o.paper, o.active, o.plays)
            && self.solo == o.solo
            && self.effects == o.effects
            && self.lanes == o.lanes
            && self.groups.len() == o.groups.len()
            && self.groups.iter().zip(&o.groups).all(group)
            && music(self) == music(o)
            && self.layers.len() == o.layers.len()
            && self.layers.iter().zip(&o.layers).all(layer)
    }

    /// The shapes of a mark as they are at this moment, in its layer.
    pub fn expand(&self, layer: &Layer, placed: &Placed) -> Vec<Shape> {
        let turned = if self.plays { layer.turned(self.clock.now) } else { Vec::new() };
        let clock = if self.plays { layer.clock(self.clock) } else { self.clock };
        placed.mark.expand_turned(self.scene(clock), placed.id, &turned)
    }

    /// Whether a mark has ink around this point. Paper ink counts too.
    pub fn touches(&self, layer: &Layer, placed: &Placed, at: Point) -> bool {
        const SIDE: u32 = 9;
        let shapes = self.expand(layer, placed);
        let near = |b: Bounds| {
            let reach = SIDE as f32;
            at.x > b.x0 - reach && at.x < b.x1 + reach && at.y > b.y0 - reach && at.y < b.y1 + reach
        };
        let shapes: Vec<Shape> =
            shapes.into_iter().filter(|s| s.bounds().is_some_and(near)).collect();
        let Some(mut spot) = tiny_skia::Pixmap::new(SIDE, SIDE) else {
            return false;
        };
        let half = SIDE as f32 / 2.0;
        let origin = pt(at.x - half, at.y - half);
        // With a paper, paper ink is an ink like another.
        render::draw(&mut spot, &shapes, &View { origin, scale: 1.0, paper: Some(self.paper) });
        spot.pixels().iter().any(|p| p.alpha() > 20)
    }

    /// The space that a mark takes.
    pub fn bounds(&self, layer: &Layer, placed: &Placed) -> Option<Bounds> {
        let shapes = self.expand(layer, placed);
        shapes.iter().filter_map(Shape::bounds).reduce(Bounds::union)
    }

    /// Keeps every gesture and gives chance another turn.
    pub fn reroll(&mut self) {
        self.seed = fresh_seed();
    }

    pub fn shapes(&self) -> impl Iterator<Item = Shape> + '_ {
        let there = |l: &&Layer| !self.plays || l.pose(self.clock.now).is_some();
        let layers = self.visible().filter(there);
        layers.flat_map(|l| l.marks.iter().flat_map(|p| self.expand(l, p)))
    }

    /// Whether anything changes as the clock runs.
    pub fn moves(&self) -> bool {
        let lives = |list: &[Effect]| list.iter().any(Effect::lives);
        lives(&self.effects)
            || self.visible().any(|l| {
                !l.marks.is_empty()
                    && (l.is_timed()
                        || lives(&l.effects)
                        || self.group_of(l).is_some_and(|g| lives(&g.effects))
                        || l.marks.iter().any(|p| p.mark.moves()))
            })
    }
}
