use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::drawing::{Clock, Scene};
use crate::geometry::{Bounds, Contour, Placement, Point};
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
}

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
        self.expand_at(Scene { seed, clock: Clock::default(), excerpt: None }, index)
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
        let s = &self.settings;
        let env = Env {
            ink: s.ink,
            opacity: s.opacity,
            line: s.line,
            centre: self.centre,
            scene,
            mark: index as u64,
            turned,
        };
        match &self.patch {
            Some(patch) => patch::play(patch, &self.samples, env),
            // The toolbar is only a patch like another.
            None => patch::play(&Patch::from_settings(s), &self.samples, env),
        }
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
        let start = self.samples.first().map_or(0.0, |s| s.time);
        let samples = self.samples.iter().copied();
        let samples = samples.take_while(|s| s.time - start <= seconds).collect();
        Self { samples, ..self.clone() }
    }

    /// Whether it changes as the clock runs.
    pub fn moves(&self) -> bool {
        match &self.patch {
            Some(patch) => patch.moves(),
            None => Patch::from_settings(&self.settings).moves(),
        }
    }
}
