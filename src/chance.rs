//! Seeded chance. ChaCha is used because its output is specified, so a seed
//! keeps its meaning across platforms and releases.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

pub struct Chance {
    rng: ChaCha8Rng,
    seed: u64,
    mark: u64,
}

impl Chance {
    /// Each mark reads its own stream, so marks never disturb one another.
    pub fn new(seed: u64, mark: u64) -> Self {
        Self::stream(seed, mark, 0)
    }

    /// An independent source for the same mark. What is read from one never
    /// shifts what is read from another.
    pub fn aside(&self, n: u32) -> Self {
        Self::stream(self.seed, self.mark, u64::from(n) + 1)
    }

    fn stream(seed: u64, mark: u64, n: u64) -> Self {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        rng.set_stream(mark | n << 32);
        Self { rng, seed, mark }
    }

    /// Uniform in `0.0..1.0`.
    pub fn unit(&mut self) -> f32 {
        (self.rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// Uniform in `-1.0..1.0`.
    pub fn signed(&mut self) -> f32 {
        self.range(-1.0, 1.0)
    }

    /// Uniform in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f32) as usize).min(n.saturating_sub(1))
    }
}

/// A short seed, easy to read aloud and to write down.
pub fn fresh_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    u64::from(Chance::new(nanos, 0).rng.next_u32() % 1_000_000)
}
