//! Seeded chance. ChaCha is used because its output is specified, so a seed
//! keeps its meaning across platforms and releases.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

pub struct Chance {
    rng: ChaCha8Rng,
    seed: u64,
    stream: u64,
}

impl Chance {
    /// Each module reads its own stream for each mark, so that none of them
    /// ever disturbs another. `module` is below 4096.
    pub fn new(seed: u64, mark: u64, module: u32) -> Self {
        Self::stream(seed, mark | u64::from(module & 0xfff) << 32)
    }

    /// An independent source for the same module and mark. What is read from
    /// one never shifts what is read from another.
    pub fn aside(&self, n: u32) -> Self {
        Self::stream(self.seed, self.stream | (u64::from(n) + 1) << 44)
    }

    fn stream(seed: u64, stream: u64) -> Self {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        rng.set_stream(stream);
        Self { rng, seed, stream }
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
    u64::from(Chance::new(nanos, 0, 0).rng.next_u32() % 1_000_000)
}

/// A fixed random number in `0.0..1.0` for a pair of integers.
pub fn hash(x: i64, y: i64, seed: u64) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    // The finisher of SplitMix64.
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}
