use crate::chance::fresh_seed;
use crate::mark::{Colour, Mark, Shape};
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
}

#[derive(Clone, Debug)]
pub struct Drawing {
    pub seed: u64,
    pub paper: Colour,
    pub marks: Vec<Mark>,
    pub clock: Clock,
    /// The music it moves to.
    pub excerpt: Option<Excerpt>,
}

impl Default for Drawing {
    fn default() -> Self {
        Self::with_seed(fresh_seed())
    }
}

impl Drawing {
    pub fn with_seed(seed: u64) -> Self {
        Self { seed, paper: [255; 3], marks: Vec::new(), clock: Clock::default(), excerpt: None }
    }

    pub fn scene(&self, clock: Clock) -> Scene<'_> {
        Scene { seed: self.seed, clock, excerpt: self.excerpt.as_ref() }
    }

    /// Keeps every gesture and gives chance another turn.
    pub fn reroll(&mut self) {
        self.seed = fresh_seed();
    }

    pub fn shapes(&self) -> impl Iterator<Item = Shape> + '_ {
        self.marks.iter().enumerate().flat_map(|(i, m)| m.expand_at(self.scene(self.clock), i))
    }

    /// Whether anything changes as the clock runs.
    pub fn moves(&self) -> bool {
        self.marks.iter().any(Mark::moves)
    }
}
