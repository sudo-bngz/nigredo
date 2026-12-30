use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::drawing::{Clock, Scene};
use crate::geometry::{Bounds, Contour, Placement, Point, pt};
use crate::media::Media;
use crate::patch::{self, Env, Patch};
use crate::timeline::Turned;

pub type Colour = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    /// A freehand shape, or a plain line when only its line is drawn.
    Shape,
    /// A shape thrown ahead of the hand, further when it moves faster.
    Speed,
    /// A line whose width follows the weight of the hand.
    Ink,
    /// Soft stains dropped along the way.
    Blot,
    /// Angular splinters strung between points of the trail.
    Shard,
    /// Letters scattered along the way.
    Type,
    /// Threads tied between nearby points of the trail.
    Web,
    /// Branches growing out of the trail.
    Roots,
    /// The separate hairs of a dry brush.
    Bristle,
    /// A line shaken by sound.
    Mic,
    /// A plain round brush.
    Brush,
    /// Straight from where the hand began to where it is.
    Line,
    /// From one corner to the other.
    Rectangle,
    /// The same, round, or with a few sides.
    Ellipse,
    /// Exactly what the trail goes round.
    Fill,
}

impl Tool {
    /// The tools that do what they are told, and nothing more: chance has no part.
    pub fn is_plain(self) -> bool {
        matches!(self, Self::Brush | Self::Line | Self::Rectangle | Self::Ellipse | Self::Fill)
    }

    /// Whether only the two ends of the trail count.
    pub fn is_stretched(self) -> bool {
        matches!(self, Self::Line | Self::Rectangle | Self::Ellipse)
    }
}

/// With as many sides, an ellipse is round.
pub const ROUND: u32 = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ink {
    Colour(Colour),
    /// The colour of the paper, whatever it becomes later: it uncovers.
    Paper,
}

impl Ink {
    pub fn on(self, paper: Colour) -> Colour {
        match self {
            Self::Colour(c) => c,
            Self::Paper => paper,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mirror {
    Off,
    LeftRight,
    TopBottom,
    Both,
}

impl Mirror {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::LeftRight,
            Self::LeftRight => Self::TopBottom,
            Self::TopBottom => Self::Both,
            Self::Both => Self::Off,
        }
    }
}

/// The names of these are also those of the files, so they stay.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub tool: Tool,
    pub ink: Ink,
    pub mirror: Mirror,
    /// Reach of the tool, in points.
    pub size: f32,
    /// How far chance may stray from the gesture, `0.0..=1.0`.
    pub chaos: f32,
    pub opacity: f32,
    /// Width of the line when only the line is drawn, or `None` to fill.
    /// Tools that draw strokes of their own ignore it, though [`Tool::Web`] and
    /// [`Tool::Bristle`] take the width.
    pub line: Option<f32>,
    /// Curves rather than straight segments, for [`Tool::Shape`] and [`Tool::Speed`].
    pub curved: bool,
    /// How far each shape may wander from the chosen colour, `0.0..=1.0`.
    pub drift: f32,
    /// How many times the mark is turned around the centre. 1 for once.
    pub folds: u32,
    /// Smaller, fainter copies receding to the centre.
    pub echoes: u32,
    /// How far a slow noise field bends everything, `0.0..=1.0`.
    pub bend: f32,
    /// How far horizontal slices slip out of place, `0.0..=1.0`.
    pub glitch: f32,
    /// How much of the ink is gone at the far side of a shape, `0.0..=1.0`.
    pub fade: f32,
    /// How much sound decides the weight of the hand, `0.0..=1.0`.
    pub sound: f32,
    /// How round the corners of a rectangle are, `0.0..=1.0`.
    pub round: f32,
    /// How many sides an ellipse has, or [`ROUND`].
    pub sides: u32,
    /// Whether the weight of the hand makes a plain brush wider.
    pub pressed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tool: Tool::Shape,
            ink: Ink::Colour([0, 0, 0]),
            mirror: Mirror::Off,
            size: 24.0,
            chaos: 0.3,
            opacity: 1.0,
            line: None,
            curved: true,
            drift: 0.0,
            folds: 1,
            echoes: 0,
            bend: 0.0,
            glitch: 0.0,
            fade: 0.0,
            sound: 0.0,
            round: 0.0,
            sides: ROUND,
            pressed: false,
        }
    }
}

/// One reading of the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub at: Point,
    /// Seconds, from any origin.
    pub time: f32,
    /// `None` when the device cannot measure it.
    pub pressure: Option<f32>,
    /// How loud it was, `0.0..=1.0`.
    pub sound: f32,
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub settings: Settings,
    /// What makes the ink, or `None` for what the settings say. The colour, the
    /// opacity and the style always come from the settings.
    pub patch: Option<Arc<Patch>>,
    pub samples: Vec<Sample>,
    /// Where the mirrors cross. Kept with the mark, so resizing the window
    /// later does not move its reflections.
    pub centre: Point,
    /// When it draws itself again as the film goes, or `None` for a mark that stays.
    pub again: Option<Again>,
    /// Where it was moved to after it was drawn, with all that its patch makes of it.
    pub place: Option<Placement>,
    /// The mark that this one is a copy of: chance does the same to both.
    pub twin: Option<usize>,
    /// What comes from a file, and is laid between the first and the last sample.
    pub import: Option<Import>,
}

/// A picture or a video on the sheet.
#[derive(Clone, Debug)]
pub struct Import {
    pub media: Arc<Media>,
    /// A video goes a whole number of times in the loop, instead of at its own speed.
    pub fits: bool,
}

impl Import {
    /// Which frame is seen at a moment.
    fn frame(&self, clock: Clock) -> usize {
        let long = self.media.seconds;
        if long <= 0.0 {
            return 0;
        }
        let now = if self.fits {
            let times = (clock.length / long).round().max(1.0);
            clock.share() * times * long
        } else {
            clock.now
        };
        self.media.frame_at(now)
    }
}

/// A frame that fills a shape of four corners, from its top left one.
#[derive(Clone, Debug)]
pub struct Picture {
    pub media: Arc<Media>,
    pub frame: usize,
}

impl PartialEq for Picture {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.media, &o.media) && self.frame == o.frame
    }
}

/// A gesture that comes back at its time in the loop. Times are shares of the loop,
/// so that it stays with the music whatever the tempo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Again {
    /// When it begins.
    pub at: f32,
    /// How much of the loop goes by in a second of the hand.
    pub pace: f32,
    /// How many times it comes in a loop.
    pub times: u32,
    /// How long it takes to fade once it is whole, or `None` to stay until it begins
    /// again.
    pub fades: Option<f32>,
    /// Gestures of the same turn have the same number.
    pub pass: u32,
}

impl Again {
    /// What is seen at this moment, from 0 to 1, of a gesture that takes this many
    /// seconds: how many of them were drawn, and how much ink is left. A long one
    /// can begin again before it ends.
    fn seen(&self, now: f32, lasts: f32) -> Vec<(f32, f32)> {
        let every = 1.0 / self.times.max(1) as f32;
        let age = (now - self.at).rem_euclid(every);
        let whole = lasts * self.pace;
        let Some(fades) = self.fades else {
            return vec![(age / self.pace, 1.0)];
        };
        let fades = fades.max(1e-4);
        let turns = (0..64).map(|k| age + k as f32 * every);
        let turns = turns.take_while(|age| *age < whole + fades);
        let mut out: Vec<(f32, f32)> = turns
            .map(|age| (age / self.pace, 1.0 - ((age - whole) / fades).clamp(0.0, 1.0)))
            .collect();
        // The latest over the others.
        out.reverse();
        out
    }
}

/// Contours painted together, in one ink.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub contours: Vec<Contour>,
    pub ink: Ink,
    pub opacity: f32,
    /// Stroke width, or `None` for a filled shape.
    pub line: Option<f32>,
    pub fade: Option<Fade>,
    /// What fills it instead of its ink.
    pub picture: Option<Picture>,
}

/// Ink running out from one point to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub from: Point,
    pub to: Point,
    /// The share of the ink left at the end.
    pub rest: f32,
}

impl Shape {
    /// The same elsewhere. `scale` is that of the placement, for its line.
    pub fn placed(&self, place: &Placement, scale: f32) -> Self {
        let move_all = |c: &Contour| Contour {
            points: c.points.iter().map(|&p| place.apply(p)).collect(),
            ..*c
        };
        Self {
            contours: self.contours.iter().map(move_all).collect(),
            line: self.line.map(|w| w * scale),
            fade: self.fade.map(|f| Fade { from: place.apply(f.from), to: place.apply(f.to), ..f }),
            picture: self.picture.clone(),
            ..*self
        }
    }

    pub fn bounds(&self) -> Option<Bounds> {
        let b = Bounds::of(self.contours.iter().flat_map(|c| c.points.iter().copied()))?;
        Some(b.grow(self.margin()))
    }

    /// Room for the stroke and antialiasing.
    pub(crate) fn margin(&self) -> f32 {
        1.0 + self.line.map_or(0.0, |w| w / 2.0)
    }
}

impl Mark {
    /// `index` is the position of the mark in the drawing.
    pub fn expand(&self, seed: u64, index: usize) -> Vec<Shape> {
        self.expand_at(Scene { seed, clock: Clock::default(), excerpt: None, plays: false }, index)
    }

    /// The same in the film.
    pub fn expand_at(&self, scene: Scene, index: usize) -> Vec<Shape> {
        self.expand_turned(scene, index, &[])
    }

    /// The patch that draws it: the toolbar is only a patch like another.
    pub fn own_patch(&self) -> Patch {
        self.patch.as_ref().map_or_else(|| Patch::from_settings(&self.settings), |p| (**p).clone())
    }

    /// The same with some knobs elsewhere than the patch has them.
    pub fn expand_turned(&self, scene: Scene, index: usize, turned: &[Turned]) -> Vec<Shape> {
        if let Some(again) = self.again.filter(|_| scene.plays) {
            let now = scene.clock.now / scene.clock.length.max(1e-3);
            let mut out = Vec::new();
            for (seconds, ink) in again.seen(now, self.lasts()) {
                let mut part = Self { again: None, place: None, twin: None, ..self.first(seconds) };
                part.settings.opacity *= ink;
                out.extend(part.expand_turned(scene, index, turned));
            }
            return out;
        }
        let s = &self.settings;
        let index = self.twin.unwrap_or(index);
        let env = Env {
            ink: s.ink,
            opacity: s.opacity,
            line: s.line,
            centre: self.centre,
            scene,
            mark: index as u64,
            turned,
        };
        let shapes = match &self.patch {
            _ if self.import.is_some() => self.laid(scene.clock).into_iter().collect(),
            Some(patch) => patch::play(patch, &self.samples, env),
            // The toolbar is only a patch like another.
            None => patch::play(&Patch::from_settings(s), &self.samples, env),
        };
        let Some(place) = &self.place else {
            return shapes;
        };
        let scale = place.scale();
        shapes.iter().map(|s| s.placed(place, scale)).collect()
    }

    /// The picture that it holds, before it was moved.
    fn laid(&self, clock: Clock) -> Option<Shape> {
        let import = self.import.as_ref()?;
        let (a, b) = (self.samples.first()?.at, self.samples.last()?.at);
        let corners = vec![a, pt(b.x, a.y), b, pt(a.x, b.y)];
        let picture = Picture { media: import.media.clone(), frame: import.frame(clock) };
        Some(Shape {
            contours: vec![Contour { points: corners, smooth: false, closed: true }],
            // Seen while a video is read, or when it is missing.
            ink: Ink::Colour([128; 3]),
            opacity: self.settings.opacity,
            line: None,
            fade: None,
            picture: Some(picture),
        })
    }

    /// How long the hand took. A tap still takes a moment.
    pub fn lasts(&self) -> f32 {
        match (self.samples.first(), self.samples.last()) {
            (Some(a), Some(b)) => (b.time - a.time).max(0.12),
            _ => 0.0,
        }
    }

    /// What was drawn in the first seconds.
    pub fn first(&self, seconds: f32) -> Self {
        if self.import.is_some() {
            return self.clone();
        }
        let start = self.samples.first().map_or(0.0, |s| s.time);
        let samples = self.samples.iter().copied();
        let samples = samples.take_while(|s| s.time - start <= seconds).collect();
        Self { samples, ..self.clone() }
    }

    /// Whether it changes as the clock runs.
    pub fn moves(&self) -> bool {
        if self.again.is_some() {
            return true;
        }
        if let Some(import) = &self.import {
            return import.media.is_film();
        }
        match &self.patch {
            Some(patch) => patch.moves(),
            None => Patch::from_settings(&self.settings).moves(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of the hand, from the quarter of a loop of four seconds.
    fn again(times: u32, fades: Option<f32>) -> Again {
        Again { at: 0.25, pace: 0.25, times, fades, pass: 1 }
    }

    fn near(a: &[(f32, f32)], b: &[(f32, f32)]) {
        let same = |((a, x), (b, y)): (&(f32, f32), &(f32, f32))| {
            (a - b).abs() < 1e-3 && (x - y).abs() < 1e-3
        };
        assert!(a.len() == b.len() && a.iter().zip(b).all(same), "{a:?} and {b:?}");
    }

    #[test]
    fn a_gesture_comes_back_at_its_time() {
        // It stays until it begins again.
        near(&again(1, None).seen(0.25, 0.5), &[(0.0, 1.0)]);
        near(&again(1, None).seen(0.3, 0.5), &[(0.2, 1.0)]);
        near(&again(1, None).seen(0.2, 0.5), &[(3.8, 1.0)]);
        // It fades in an eighth of the loop, half a second.
        let fades = again(1, Some(0.125));
        near(&fades.seen(0.375, 0.5), &[(0.5, 1.0)]);
        near(&fades.seen(0.4375, 0.5), &[(0.75, 0.5)]);
        near(&fades.seen(0.6, 0.5), &[]);
        near(&fades.seen(0.1, 0.5), &[]);
        // Four times in a loop, a beat apart.
        near(&again(4, Some(0.125)).seen(0.8, 0.5), &[(0.2, 1.0)]);
    }

    #[test]
    fn a_long_gesture_begins_again_before_it_ends() {
        // Three seconds of the hand, every two.
        near(&again(2, Some(0.125)).seen(0.35, 3.0), &[(2.4, 1.0), (0.4, 1.0)]);
    }
}
