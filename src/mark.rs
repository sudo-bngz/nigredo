use crate::chance::Chance;
use crate::geometry::{Bounds, Contour, Point, pt};
use crate::{pen, tools};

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
    /// Has no effect on [`Tool::Ink`].
    pub line: Option<f32>,
    /// Curves rather than straight segments, for [`Tool::Shape`] and [`Tool::Speed`].
    pub curved: bool,
    /// How far each shape may wander from the chosen colour, `0.0..=1.0`.
    pub drift: f32,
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
    pub line: Option<f32>,
}

impl Shape {
    pub fn bounds(&self) -> Option<Bounds> {
        let b = Bounds::of(self.contours.iter().flat_map(|c| c.points.iter().copied()))?;
        // Room for the stroke and antialiasing.
        Some(b.grow(1.0 + self.line.map_or(0.0, |w| w / 2.0)))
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
            Tool::Shape => tools::shape(&trail, s, &mut chance),
            Tool::Speed => tools::speed(&self.samples, s, &mut chance),
            Tool::Blot => tools::blot(&trail, s, &mut chance),
            Tool::Shard => tools::shard(&trail, s, &mut chance),
        };
        let line = s.line.filter(|_| s.tool != Tool::Ink);
        // Read after the shapes, so that colour never changes them.
        let inks: Vec<Ink> = bodies.iter().map(|_| drift(s.ink, s.drift, &mut chance)).collect();
        let mut shapes = Vec::new();
        for &(flip_x, flip_y) in s.mirror.flips() {
            let place = |p: &Point| {
                pt(
                    if flip_x { 2.0 * self.centre.x - p.x } else { p.x },
                    if flip_y { 2.0 * self.centre.y - p.y } else { p.y },
                )
            };
            shapes.extend(bodies.iter().zip(&inks).map(|(body, &ink)| {
                Shape {
                    contours: body
                        .iter()
                        .map(|c| Contour { points: c.points.iter().map(place).collect(), ..*c })
                        .collect(),
                    ink,
                    opacity: s.opacity,
                    line,
                }
            }));
        }
        shapes
    }
}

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
