//! When the layers are in the film, how they come and go, and the knobs that move
//! with it.
//!
//! All of it is kept in the layers, in seconds from the beginning of the film. It
//! only counts while the film runs: the still drawing shows everything at rest.

use serde::{Deserialize, Serialize};

use crate::chance::hash;
use crate::drawing::Clock;
use crate::effect::{Effect, Filter};
use crate::geometry::{Placement, Point};
use crate::layer::Layer;
use crate::patch::{Curve, Kind, Knob, Patch};

/// A span of the film in which a layer is there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub from: f32,
    pub to: f32,
    #[serde(default)]
    pub enter: Transition,
    #[serde(default)]
    pub leave: Transition,
    /// The layer goes round by itself there, as it did on stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<Round>,
}

/// A layer that has its own time in a clip, whatever that of the film is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    /// A moment of the film at which it begins again. It can be before the clip.
    pub zero: f32,
    /// How many seconds of the film a round takes.
    pub takes: f32,
    /// How many seconds of the layer are in it.
    pub length: f32,
    /// How many beats it has, or 0 when it has nothing to do with the stage.
    #[serde(default)]
    pub beats: f32,
    /// How many loops of the stage it is, for what lasts longer than one.
    #[serde(default = "once", skip_serializing_if = "is_once")]
    pub times: u32,
}

fn once() -> u32 {
    1
}

fn is_once(times: &u32) -> bool {
    *times == 1
}

impl Round {
    /// That of something that begins at this moment, and again each time it ends.
    pub fn own(zero: f32, seconds: f32) -> Self {
        Self { zero, takes: seconds, length: seconds, beats: 0.0, times: 1 }
    }

    /// Whether it was played on stage.
    pub fn is_played(&self) -> bool {
        self.beats > 0.0
    }

    /// The beats per minute of the set that it comes from.
    pub fn tempo(&self) -> f32 {
        (self.beats * 60.0 / self.takes).clamp(20.0, 400.0)
    }

    fn is_safe(&self) -> bool {
        let sane = |v: &f32| (0.05..=36e3).contains(v);
        self.zero.is_finite()
            && [self.takes, self.length].iter().all(sane)
            && (0.0..=36e3).contains(&self.beats)
            && (1..=1000).contains(&self.times)
    }
}

/// The shortest that a clip can be.
pub const SHORTEST: f32 = 0.05;

impl Clip {
    pub fn new(from: f32, to: f32) -> Self {
        let still = Transition::default();
        Self { from, to, enter: still, leave: still, round: None }
    }

    /// The same clip elsewhere in the film.
    pub fn moved_to(self, from: f32) -> Self {
        let by = from - self.from;
        let round = self.round.map(|r| Round { zero: r.zero + by, ..r });
        Self { from, to: self.to + by, round, ..self }
    }

    pub fn length(&self) -> f32 {
        self.to - self.from
    }

    pub fn holds(&self, now: f32) -> bool {
        self.from <= now && now < self.to
    }

    /// How long it comes and goes, which can never be more than it lasts.
    pub fn spans(&self) -> (f32, f32) {
        let long = |t: &Transition| if t.way == Way::Cut { 0.0 } else { t.seconds.max(0.0) };
        let (a, b) = (long(&self.enter), long(&self.leave));
        let fits = (self.length() / (a + b).max(1e-6)).min(1.0);
        (a * fits, b * fits)
    }
}

/// How a layer comes or goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub way: Way,
    pub seconds: f32,
    /// Where it goes to, for those that have a direction.
    #[serde(default)]
    pub side: Side,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    #[default]
    Cut,
    Fade,
    /// Along a line that crosses the sheet.
    Wipe,
    /// In a circle that opens or closes.
    Iris,
    /// Grain by grain.
    Dissolve,
    /// From beside the sheet.
    Slide,
    /// From nothing, or into it.
    Zoom,
    /// The hand makes it again, gesture after gesture.
    Draw,
}

impl Way {
    pub const ALL: [Self; 8] = [
        Self::Cut,
        Self::Fade,
        Self::Wipe,
        Self::Iris,
        Self::Dissolve,
        Self::Slide,
        Self::Zoom,
        Self::Draw,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Fade => "Fade",
            Self::Wipe => "Wipe",
            Self::Iris => "Iris",
            Self::Dissolve => "Dissolve",
            Self::Slide => "Slide",
            Self::Zoom => "Zoom",
            Self::Draw => "Draw",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Cut => "at once",
            Self::Fade => "through opacity",
            Self::Wipe => "along a line",
            Self::Iris => "in a circle",
            Self::Dissolve => "grain by grain",
            Self::Slide => "from beside the sheet",
            Self::Zoom => "from nothing",
            Self::Draw => "the hand draws it again",
        }
    }

    pub fn has_side(self) -> bool {
        matches!(self, Self::Wipe | Self::Slide)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    #[default]
    Right,
    Left,
    Down,
    Up,
}

impl Side {
    pub fn next(self) -> Self {
        match self {
            Self::Right => Self::Down,
            Self::Down => Self::Left,
            Self::Left => Self::Up,
            Self::Up => Self::Right,
        }
    }

    pub fn arrow(self) -> &'static str {
        match self {
            Self::Right => "\u{2192}",
            Self::Left => "\u{2190}",
            Self::Down => "\u{2193}",
            Self::Up => "\u{2191}",
        }
    }

    fn vector(self) -> (f32, f32) {
        match self {
            Self::Right => (1.0, 0.0),
            Self::Left => (-1.0, 0.0),
            Self::Down => (0.0, 1.0),
            Self::Up => (0.0, -1.0),
        }
    }
}

/// What an automation moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    Opacity,
    X,
    Y,
    Size,
    Turn,
    /// A knob of the patches of the layer. It goes by the kind of its module, the
    /// `nth` of that kind, so that it holds for all its marks, whatever made them.
    Knob {
        kind: Kind,
        nth: u8,
        knob: u8,
    },
    /// A knob of an effect of the layer, which goes by its number.
    Effect {
        id: u32,
        filter: Filter,
        knob: u8,
    },
}

const fn own(name: &'static str, low: f32, high: f32, rest: f32, curve: Curve) -> Knob {
    Knob { name, low, high, rest, curve, jack: true }
}

const OPACITY: Knob = own("Opacity", 0.0, 100.0, 100.0, Curve::Linear);
/// In hundredths of the sheet.
const ACROSS: Knob = own("X", -100.0, 100.0, 0.0, Curve::Linear);
const DOWN: Knob = own("Y", -100.0, 100.0, 0.0, Curve::Linear);
const SIZE: Knob = own("Size", 0.1, 10.0, 1.0, Curve::Exponential);
const TURN: Knob = own("Turn", -360.0, 360.0, 0.0, Curve::Linear);

impl Target {
    /// Those of the layer itself.
    pub const OWN: [Self; 5] = [Self::Opacity, Self::X, Self::Y, Self::Size, Self::Turn];

    /// Its name, its range and its curve.
    pub fn knob(&self) -> &'static Knob {
        match self {
            Self::Opacity => &OPACITY,
            Self::X => &ACROSS,
            Self::Y => &DOWN,
            Self::Size => &SIZE,
            Self::Turn => &TURN,
            Self::Knob { kind, knob, .. } => {
                kind.spec().knobs.get(usize::from(*knob)).unwrap_or(&OPACITY)
            }
            Self::Effect { filter, knob, .. } => {
                filter.knob(usize::from(*knob)).unwrap_or(&OPACITY)
            }
        }
    }

    /// Whether there is such a thing. Files can say anything.
    pub fn exists(&self) -> bool {
        match self {
            Self::Knob { kind, knob, .. } => {
                kind.spec().knobs.get(usize::from(*knob)).is_some_and(|k| k.jack)
            }
            Self::Effect { filter, knob, .. } => filter.knob(usize::from(*knob)).is_some(),
            _ => true,
        }
    }
}

/// A line that a knob follows, as positions of the knob from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub target: Target,
    /// Moments and positions, in the order of time. There is always one.
    pub points: Vec<(f32, f32)>,
}

impl Lane {
    /// The position at a moment: straight from point to point, and level before
    /// the first and after the last.
    pub fn at(&self, now: f32) -> f32 {
        let next = self.points.partition_point(|p| p.0 <= now);
        let last = next.checked_sub(1).and_then(|i| self.points.get(i));
        match (last, self.points.get(next)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (now - a.0) / (b.0 - a.0).max(1e-6),
            (Some(p), None) | (None, Some(p)) => p.1,
            (None, None) => 0.0,
        }
    }

    /// Adds a point, and returns its place.
    pub fn add(&mut self, at: f32, position: f32) -> usize {
        let i = self.points.partition_point(|p| p.0 <= at);
        self.points.insert(i, (at, position.clamp(0.0, 1.0)));
        i
    }

    /// Moves a point, which stays between those beside it.
    pub fn shift(&mut self, i: usize, at: f32, position: f32) {
        let low = i.checked_sub(1).map_or(0.0, |i| self.points[i].0);
        let high = self.points.get(i + 1).map_or(f32::INFINITY, |p| p.0);
        self.points[i] = (at.clamp(low, high.max(low)), position.clamp(0.0, 1.0));
    }
}

/// A knob that a patch finds turned at some moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub kind: Kind,
    pub nth: u8,
    pub knob: u8,
    pub position: f32,
}

/// How a layer is at some moment of the film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    /// In shares of the sheet.
    pub shift: (f32, f32),
    pub size: f32,
    /// In degrees.
    pub turn: f32,
    /// How much of its gestures is drawn.
    pub drawn: f32,
    pub mask: Option<Mask>,
}

impl Pose {
    /// At its place, with all its gestures.
    pub fn resting(opacity: f32) -> Self {
        Self { opacity, shift: (0.0, 0.0), size: 1.0, turn: 0.0, drawn: 1.0, mask: None }
    }

    /// Brings it to some share of a transition, 1 being the whole layer.
    pub fn cross(&mut self, by: &Transition, share: f32, leaves: bool) {
        let share = share.clamp(0.0, 1.0);
        let eased = share * share * (3.0 - 2.0 * share);
        match by.way {
            Way::Cut => {}
            Way::Fade => self.opacity *= share,
            Way::Slide => {
                // It comes from where it does not go to, and goes on that way.
                let (dx, dy) = by.side.vector();
                let away = if leaves { 1.0 - eased } else { eased - 1.0 };
                self.shift.0 += dx * away;
                self.shift.1 += dy * away;
            }
            Way::Zoom => self.size *= eased.max(0.001),
            Way::Draw => self.drawn = share,
            Way::Wipe | Way::Iris | Way::Dissolve => {
                self.mask = Some(Mask { way: by.way, side: by.side, share, leaves });
            }
        }
    }

    /// Where its shapes go, on a sheet that has this middle and this size.
    pub fn placement(&self, middle: Point, (w, h): (f32, f32)) -> Option<Placement> {
        let rests = self.shift == (0.0, 0.0) && self.size == 1.0 && self.turn == 0.0;
        (!rests).then(|| {
            Placement::new(middle, self.size, self.turn.to_radians(), (false, false))
                .shifted(self.shift.0 * w, self.shift.1 * h)
        })
    }
}

/// What a transition shows of a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    way: Way,
    side: Side,
    /// How much of it is there, from 0 to 1.
    share: f32,
    leaves: bool,
}

impl Mask {
    /// Multiplies some rows of a picture by what the mask lets through.
    pub fn apply(&self, rows: &mut [u8], top: usize, (width, height): (usize, usize)) {
        /// How soft the edge is, as a share of the way.
        const SOFT: f32 = 0.06;
        let (w, h) = (width as f32, height as f32);
        let (dx, dy) = self.side.vector();
        // A leaving layer goes the way it came: what came first leaves first.
        let done = if self.leaves { 1.0 - self.share } else { self.share };
        let edge = done * (1.0 + SOFT);
        let far = w.hypot(h) / 2.0;
        // The grain is the same at every size.
        let grain = (h / 160.0).max(1.0);
        for (i, row) in rows.chunks_exact_mut(width * 4).enumerate() {
            let y = (top + i) as f32 + 0.5;
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                let x = x as f32 + 0.5;
                let through = match self.way {
                    Way::Iris => {
                        let away = (x - w / 2.0).hypot(y - h / 2.0) / far;
                        ((self.share * (1.0 + SOFT) - away) / SOFT).clamp(0.0, 1.0)
                    }
                    Way::Dissolve => {
                        let cell = |v: f32| (v / grain) as i64;
                        f32::from(hash(cell(x), cell(y), 7) < self.share)
                    }
                    _ => {
                        let along = (x / w - 0.5) * dx + (y / h - 0.5) * dy + 0.5;
                        let passed = ((edge - along) / SOFT).clamp(0.0, 1.0);
                        if self.leaves { 1.0 - passed } else { passed }
                    }
                };
                if through < 1.0 {
                    *pixel = pixel.map(|v| (f32::from(v) * through + 0.5) as u8);
                }
            }
        }
    }
}

/// How lines lay a layer at some moment.
fn lined(lanes: &[Lane], now: f32, opacity: f32) -> Pose {
    let read = |t: Target| lanes.iter().find(|l| l.target == t).map(|l| t.knob().value(l.at(now)));
    Pose {
        opacity: read(Target::Opacity).map_or(opacity, |v| v / 100.0),
        shift: (
            read(Target::X).unwrap_or(0.0) / 100.0,
            // Up on the line is up on the sheet.
            -read(Target::Y).unwrap_or(0.0) / 100.0,
        ),
        size: read(Target::Size).unwrap_or(1.0),
        turn: read(Target::Turn).unwrap_or(0.0),
        drawn: 1.0,
        mask: None,
    }
}

/// Effects as the lines have them at some moment.
pub fn turned_effects(effects: &[Effect], lanes: &[Lane], now: f32) -> Vec<Effect> {
    let mut list = effects.to_vec();
    for lane in lanes {
        if let Target::Effect { id, filter, knob } = lane.target
            && let Some(e) = list.iter_mut().find(|e| (e.id, e.filter) == (id, filter))
            && let Some(at) = e.knobs.get_mut(usize::from(knob))
        {
            *at = lane.at(now);
        }
    }
    list
}

/// Makes the lines that a file has safe to follow.
pub fn repair_lanes(lanes: &mut Vec<Lane>) {
    let good = |v: f32| v.clamp(0.0, 36_000.0);
    let mut known = Vec::new();
    lanes.retain_mut(|l| {
        l.points.retain(|p| p.0.is_finite() && p.1.is_finite());
        l.points.iter_mut().for_each(|p| *p = (good(p.0), p.1.clamp(0.0, 1.0)));
        l.points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let keeps = !l.points.is_empty() && l.target.exists() && !known.contains(&l.target);
        known.push(l.target);
        keeps
    });
}

impl Layer {
    /// Whether the moment of the film changes anything to it, besides its marks.
    pub fn is_timed(&self) -> bool {
        self.clips.is_some() || !self.lanes.is_empty()
    }

    /// Whether its shapes themselves change, and not only its opacity.
    pub fn is_stirred(&self) -> bool {
        let own = |t: &Target| matches!(t, Target::Opacity | Target::Effect { .. });
        self.lanes.iter().chain(&self.inner).any(|l| !own(&l.target))
    }

    pub fn lane(&self, target: Target) -> Option<&Lane> {
        self.lanes.iter().find(|l| l.target == target)
    }

    /// Its clips, or one for the whole film if it was never cut.
    pub fn spans(&self, length: f32) -> Vec<Clip> {
        self.clips.clone().unwrap_or_else(|| vec![self.fresh_clip(0.0, length)])
    }

    /// The longest of its videos that go at their own speed, or 0.
    pub fn film(&self) -> f32 {
        let imports = self.marks.iter().filter_map(|p| p.mark.import.as_ref());
        imports.filter(|i| !i.fits).map(|i| i.media.seconds).fold(0.0, f32::max)
    }

    /// A clip that nobody has changed yet. A video begins with it.
    pub fn fresh_clip(&self, from: f32, to: f32) -> Clip {
        let film = self.film();
        Clip { round: (film > 0.0).then(|| Round::own(from, film)), ..Clip::new(from, to) }
    }

    /// Puts a clip on the layer. Whatever was in its place makes room.
    pub fn put_clip(&mut self, clip: Clip, length: f32) -> usize {
        let mut clips = Vec::new();
        for old in self.spans(length) {
            if old.to <= clip.from || old.from >= clip.to {
                clips.push(old);
                continue;
            }
            if old.from < clip.from {
                clips.push(Clip { to: clip.from, leave: Transition::default(), ..old });
            }
            if old.to > clip.to {
                clips.push(Clip { from: clip.to, enter: Transition::default(), ..old });
            }
        }
        clips.retain(|c| c.length() >= SHORTEST);
        let at = clips.partition_point(|c| c.from < clip.from);
        clips.insert(at, clip);
        self.clips = Some(clips);
        at
    }

    /// Leaves nothing of its clips in this span.
    pub fn cut_out(&mut self, from: f32, to: f32) {
        if to - from >= SHORTEST {
            let hole = self.put_clip(Clip::new(from, to), 0.0);
            if let Some(clips) = &mut self.clips {
                clips.remove(hole);
            }
        }
    }

    /// Its effects as the lines have them at this moment.
    pub fn effects_at(&self, now: f32) -> Vec<Effect> {
        match self.inner_at(now) {
            Some(own) => {
                let list = turned_effects(&self.effects, &self.inner, own);
                turned_effects(&list, &self.lanes, now)
            }
            None => turned_effects(&self.effects, &self.lanes, now),
        }
    }

    /// The lines of its loop on stage: those of its rounds if it was played there,
    /// where the others are what the hand did.
    pub fn loop_lanes(&self) -> &[Lane] {
        let played = self.clips.iter().flatten().any(|c| c.round.is_some_and(|r| r.is_played()));
        if played { &self.inner } else { &self.lanes }
    }

    /// Its own time, where it has lines that follow it.
    fn inner_at(&self, now: f32) -> Option<f32> {
        if self.inner.is_empty() {
            return None;
        }
        let clip = self.clips.iter().flatten().find(|c| c.holds(now))?;
        clip.round.map(|_| self.clock(Clock { now, length: 1.0 }).now)
    }

    /// How the lines of its rounds lay it, before the others do.
    pub fn inner_pose(&self, now: f32) -> Option<Pose> {
        Some(lined(&self.inner, self.inner_at(now)?, 1.0))
    }

    /// The time of its marks and of its effects at a moment of the film: another
    /// one than that of the film in the clips where it goes round by itself.
    pub fn clock(&self, film: Clock) -> Clock {
        let clip = self.clips.iter().flatten().find(|c| c.holds(film.now));
        clip.and_then(|c| c.round).map_or(film, |r| {
            let share = ((film.now - r.zero) / r.takes).rem_euclid(1.0);
            Clock { now: share * r.length, length: r.length }
        })
    }

    /// The knobs that are turned at this moment.
    pub fn turned(&self, now: f32) -> Vec<Turned> {
        let read = |lanes: &[Lane], now: f32| -> Vec<Turned> {
            let knobs = lanes.iter().filter_map(|l| match l.target {
                Target::Knob { kind, nth, knob } => {
                    Some(Turned { kind, nth, knob, position: l.at(now) })
                }
                _ => None,
            });
            knobs.collect()
        };
        let mut all = read(&self.lanes, now);
        if let Some(own) = self.inner_at(now) {
            let same = |a: &Turned, b: &Turned| (a.kind, a.nth, a.knob) == (b.kind, b.nth, b.knob);
            let more = read(&self.inner, own).into_iter();
            let more: Vec<_> = more.filter(|t| !all.iter().any(|o| same(o, t))).collect();
            all.extend(more);
        }
        all
    }

    /// How it is at this moment, or `None` when it is not in the film.
    pub fn pose(&self, now: f32) -> Option<Pose> {
        let inner = self.inner_at(now).and_then(|own| {
            let lane = self.inner.iter().find(|l| l.target == Target::Opacity)?;
            Some(lane.at(own))
        });
        let mut pose = lined(&self.lanes, now, if inner.is_some() { 1.0 } else { self.opacity });
        pose.opacity *= inner.unwrap_or(1.0);
        let Some(clips) = &self.clips else {
            return Some(pose);
        };
        let clip = clips.iter().find(|c| c.holds(now))?;
        let (enter, leave) = clip.spans();
        let (since, left) = (now - clip.from, clip.to - now);
        let (by, share, leaves) = if since < enter {
            (clip.enter, since / enter, false)
        } else if left < leave {
            (clip.leave, left / leave, true)
        } else {
            return Some(pose);
        };
        pose.cross(&by, share, leaves);
        Some(pose)
    }

    /// The modules of its patches that have something to move, from the first mark
    /// to the last, each with its number among those of its kind.
    pub fn devices(&self) -> Vec<(Kind, u8)> {
        let mut out: Vec<(Kind, u8)> = Vec::new();
        let mut seen: Vec<Patch> = Vec::new();
        for placed in &self.marks {
            if placed.mark.import.is_some() {
                continue;
            }
            let patch = placed.mark.own_patch();
            if seen.contains(&patch) {
                continue;
            }
            for (i, m) in patch.modules.iter().enumerate() {
                let nth = patch.modules[..i].iter().filter(|o| o.kind == m.kind).count() as u8;
                let turns = m.kind.spec().knobs.iter().any(|k| k.jack);
                if turns && !m.off && !out.contains(&(m.kind, nth)) {
                    out.push((m.kind, nth));
                }
            }
            seen.push(patch);
        }
        out
    }

    /// Where a target is when nothing moves it: as its last mark has it.
    pub fn rest(&self, target: Target) -> f32 {
        let knob = target.knob();
        match target {
            Target::Opacity => self.opacity,
            Target::Effect { id, knob: i, .. } => {
                let found = self.effects.iter().find(|e| e.id == id);
                found
                    .and_then(|e| e.knobs.get(usize::from(i)).copied())
                    .unwrap_or_else(|| knob.position(knob.rest))
            }
            Target::Knob { kind, nth, knob: i } => {
                let found = self.marks.iter().rev().find_map(|p| {
                    let patch = p.mark.own_patch();
                    let module = patch.modules.iter().filter(|m| m.kind == kind);
                    module
                        .skip(usize::from(nth))
                        .map(|m| m.knobs.get(usize::from(i)).copied())
                        .next()
                });
                found.flatten().unwrap_or_else(|| knob.position(knob.rest))
            }
            _ => knob.position(knob.rest),
        }
    }

    /// Puts everything at the same bars when the tempo changes.
    pub fn stretch(&mut self, by: f32) {
        for clip in self.clips.iter_mut().flatten() {
            for v in [&mut clip.from, &mut clip.to] {
                *v *= by;
            }
            clip.enter.seconds *= by;
            clip.leave.seconds *= by;
            if let Some(r) = &mut clip.round {
                (r.zero, r.takes) = (r.zero * by, r.takes * by);
            }
        }
        self.lanes.iter_mut().flat_map(|l| &mut l.points).for_each(|p| p.0 *= by);
    }

    /// Makes what a file says about time safe to play.
    pub fn repair_time(&mut self) {
        let good = |v: f32| if v.is_finite() { v.clamp(0.0, 36_000.0) } else { 0.0 };
        if let Some(clips) = &mut self.clips {
            for c in clips.iter_mut() {
                (c.from, c.to) = (good(c.from), good(c.to));
                (c.enter.seconds, c.leave.seconds) = (good(c.enter.seconds), good(c.leave.seconds));
                c.round = c.round.filter(Round::is_safe);
            }
            clips.retain(|c| c.length() >= SHORTEST);
            clips.sort_by(|a, b| a.from.total_cmp(&b.from));
            let mut end = 0.0;
            clips.retain(|c| {
                let free = c.from >= end - 1e-3;
                if free {
                    end = c.to;
                }
                free
            });
        }
        repair_lanes(&mut self.lanes);
        repair_lanes(&mut self.inner);
    }
}
