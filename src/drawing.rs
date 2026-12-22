use crate::chance::fresh_seed;
use crate::mark::{Colour, Mark, Shape};

#[derive(Clone, Debug)]
pub struct Drawing {
    pub seed: u64,
    pub paper: Colour,
    pub marks: Vec<Mark>,
}

impl Default for Drawing {
    fn default() -> Self {
        Self::with_seed(fresh_seed())
    }
}

impl Drawing {
    pub fn with_seed(seed: u64) -> Self {
        Self { seed, paper: [255; 3], marks: Vec::new() }
    }

    /// Keeps every gesture and gives chance another turn.
    pub fn reroll(&mut self) {
        self.seed = fresh_seed();
    }

    pub fn shapes(&self) -> impl Iterator<Item = Shape> + '_ {
        self.marks.iter().enumerate().flat_map(|(i, m)| m.expand(self.seed, i))
    }
}
