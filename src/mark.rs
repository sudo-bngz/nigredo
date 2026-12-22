use crate::chance::Chance;
use crate::geometry::{Bounds, Contour, Point, pt};
use crate::{pen, tools};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// A line whose width follows the weight of the hand.
    Ink,
    /// A closed silhouette.
    Form,
    /// Soft stains dropped along the way.
    Blot,
    /// Angular splinters strung between points of the trail.
    Shard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Black,
    White,
}

impl Ink {
    pub fn other(self) -> Self {
        match self {
            Self::Black => Self::White,
            Self::White => Self::Black,
        }
    }

    pub fn level(self) -> u8 {
        match self {
            Self::Black => 0,
            Self::White => 255,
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
    /// Draw only the contour. Has no effect on [`Tool::Ink`].
    pub outline: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tool: Tool::Ink,
            ink: Ink::Black,
            mirror: Mirror::Off,
            size: 24.0,
            chaos: 0.3,
            opacity: 1.0,
            outline: false,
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
    pub outline: Option<f32>,
}

impl Shape {
    pub fn bounds(&self) -> Option<Bounds> {
        let b = Bounds::of(self.contours.iter().flat_map(|c| c.points.iter().copied()))?;
        // Room for the stroke, its mitres and antialiasing.
        Some(b.grow(1.0 + self.outline.map_or(0.0, |w| w * 4.0)))
    }
}

impl Mark {
    /// `index` is the position of the mark in the drawing.
    pub fn expand(&self, seed: u64, index: usize) -> Vec<Shape> {
        let s = &self.settings;
        let trail = pen::trail(&self.samples);
        if trail.is_empty() {
            return Vec::new();
        }
        let mut chance = Chance::new(seed, index as u64);
        let bodies = match s.tool {
            Tool::Ink => tools::ink(&trail, s, &mut chance),
            Tool::Form => tools::form(&trail, s, &mut chance),
            Tool::Blot => tools::blot(&trail, s, &mut chance),
            Tool::Shard => tools::shard(&trail, s, &mut chance),
        };
        let outline = (s.outline && s.tool != Tool::Ink).then_some(1.25);
        let mut shapes = Vec::new();
        for &(flip_x, flip_y) in s.mirror.flips() {
            let place = |p: &Point| {
                pt(
                    if flip_x { 2.0 * self.centre.x - p.x } else { p.x },
                    if flip_y { 2.0 * self.centre.y - p.y } else { p.y },
                )
            };
            shapes.extend(bodies.iter().map(|body| {
                Shape {
                    contours: body
                        .iter()
                        .map(|c| Contour {
                            points: c.points.iter().map(place).collect(),
                            smooth: c.smooth,
                        })
                        .collect(),
                    ink: s.ink,
                    opacity: s.opacity,
                    outline,
                }
            }));
        }
        shapes
    }
}
