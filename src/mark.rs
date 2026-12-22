use crate::chance::Chance;
use crate::geometry::{Bounds, Contour, Placement, Point};
use crate::{affects, pen, tools};

pub type Colour = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// The horizontal and vertical flips to draw, the original first.
    fn flips(self) -> &'static [(bool, bool)] {
        match self {
            Self::Off => &[(false, false)],
            Self::LeftRight => &[(false, false), (true, false)],
            Self::TopBottom => &[(false, false), (false, true)],
            Self::Both => &[(false, false), (true, false), (false, true), (true, true)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
        let s = &self.settings;
        let trail = pen::trail(&self.samples, s.sound);
        if trail.is_empty() {
            return Vec::new();
        }
        let mut chance = Chance::new(seed, index as u64);
        let mut bodies = match s.tool {
            Tool::Shape => tools::shape(&trail, s, &mut chance),
            Tool::Speed => tools::speed(&self.samples, s, &mut chance),
            Tool::Ink => tools::ink(&trail, s, &mut chance),
            Tool::Blot => tools::blot(&trail, s, &mut chance),
            Tool::Shard => tools::shard(&trail, s, &mut chance),
            Tool::Type => tools::letters(&trail, s, &mut chance),
            Tool::Web => tools::web(&trail, s, &mut chance),
            Tool::Roots => tools::roots(&trail, s, &mut chance),
            Tool::Bristle => tools::bristle(&trail, s, &chance),
            Tool::Mic => tools::mic(&self.samples, s, &mut chance),
        };
        for contour in bodies.iter_mut().flat_map(|b| &mut b.contours) {
            if s.bend > 0.0 {
                affects::bend(contour, s.bend, seed);
            }
            if s.glitch > 0.0 {
                affects::glitch(contour, s.glitch, seed);
            }
        }
        let mut colours = chance.aside(DRIFT);
        let inks: Vec<Ink> = bodies.iter().map(|_| drift(s.ink, s.drift, &mut colours)).collect();
        let heading = chance.aside(FADE).unit() * std::f32::consts::TAU;
        let fades: Vec<Option<Fade>> =
            bodies.iter().map(|b| affects::fade(&b.contours, s.fade, heading)).collect();

        let mut shapes = Vec::new();
        // The echoes lie under the mark itself, the faintest at the bottom.
        for echo in (0..=s.echoes).rev() {
            let scale = 0.86_f32.powi(echo as i32);
            let opacity = s.opacity * 0.72_f32.powi(echo as i32);
            for fold in 0..s.folds.max(1) {
                let turn = std::f32::consts::TAU * fold as f32 / s.folds.max(1) as f32;
                for &flip in s.mirror.flips() {
                    let place = Placement::new(self.centre, scale, turn, flip);
                    shapes.extend(bodies.iter().zip(&inks).zip(&fades).map(|((b, &ink), fade)| {
                        Shape {
                            contours: b
                                .contours
                                .iter()
                                .map(|c| Contour {
                                    points: c.points.iter().map(|&p| place.apply(p)).collect(),
                                    ..*c
                                })
                                .collect(),
                            ink,
                            opacity: opacity * b.tone,
                            line: b.line.map(|w| w * scale),
                            fade: fade.map(|f| Fade {
                                from: place.apply(f.from),
                                to: place.apply(f.to),
                                ..f
                            }),
                        }
                    }));
                }
            }
        }
        shapes
    }
}

/// Which [`Chance::aside`] each affect reads. The tools use the ones below.
const DRIFT: u32 = 1000;
const FADE: u32 = 1001;

fn drift(ink: Ink, amount: f32, chance: &mut Chance) -> Ink {
    let Ink::Colour(colour) = ink else {
        return ink;
    };
    if amount <= 0.0 {
        return ink;
    }
    // A shared shift moves the lightness, the separate ones move the hue.
    let shared = chance.signed() * 90.0;
    Ink::Colour(colour.map(|c| {
        let moved = f32::from(c) + (shared + chance.signed() * 130.0) * amount;
        moved.round().clamp(0.0, 255.0) as u8
    }))
}
