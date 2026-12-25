//! Hears a sound as it comes, and tells the same of it as of a track: how loud its
//! parts are, and where the hits are. Nothing of it is kept.
//!
//! How loud the room is does not matter: each part is measured against the loudest
//! that it was in the last seconds.

use crate::track::{Filter, Part};

/// What was just heard of each part, from 0 to 1, in the order of [`Part::ALL`].
pub type Heard = [f32; Part::ALL.len()];

/// Below this there is only the hiss of the input: level, bass, mids, highs.
const HISS: [f32; 4] = [0.004, 0.003, 0.002, 0.001];

pub struct Listener {
    /// Samples between two measures: a hundredth of a second.
    hop: usize,
    /// Bass, the two halves of the mids, highs.
    filters: [Filter; 4],
    /// The sum of the squares since the last measure, and how many there are.
    squares: [f32; 4],
    count: usize,
    /// The last three measures, the newest first.
    powers: [[f32; 4]; 3],
    /// The one before, not yet melted with its neighbour.
    raw: [f32; 4],
    tops: [f32; 4],
    levels: [f32; 4],
    hits: [Hit; 2],
}

/// Finds where a part jumps up.
#[derive(Clone, Copy, Default)]
struct Hit {
    /// How much it grows as a rule.
    usual: f32,
    /// Hundredths of a second since the last one.
    since: u32,
    glow: f32,
}

impl Hit {
    fn hear(&mut self, rise: f32) {
        self.since = self.since.saturating_add(1);
        // Falls in a quarter of a second.
        self.glow *= 0.887;
        if rise > self.usual * 2.0 + 0.15 && self.since > 9 {
            (self.since, self.glow) = (0, 1.0);
        }
        self.usual += (rise - self.usual) * 0.02;
    }
}

impl Listener {
    pub fn new(rate: f32) -> Self {
        // A telephone has no highs, but must not break anything.
        let hertz = |h: f32| h.min(rate * 0.45);
        Self {
            hop: ((rate / 100.0) as usize).max(1),
            filters: [
                Filter::low_pass(rate, hertz(140.0)),
                Filter::high_pass(rate, hertz(300.0)),
                Filter::low_pass(rate, hertz(3_000.0)),
                Filter::high_pass(rate, hertz(6_000.0)),
            ],
            squares: [0.0; 4],
            count: 0,
            powers: [[0.0; 4]; 3],
            raw: [0.0; 4],
            tops: HISS,
            levels: [0.0; 4],
            hits: [Hit { since: 100, ..Hit::default() }; 2],
        }
    }

    /// Hears one more sample. Says whether there is something new to tell.
    pub fn hear(&mut self, sample: f32) -> bool {
        // One that is not a number would stay in the filters for ever.
        let x = if sample.is_finite() { sample.clamp(-8.0, 8.0) } else { 0.0 };
        let [bass, above, below, highs] = &mut self.filters;
        let parts = [x, bass.next(x), below.next(above.next(x)), highs.next(x)];
        for (sum, v) in self.squares.iter_mut().zip(parts) {
            *sum += v * v;
        }
        self.count += 1;
        if self.count < self.hop {
            return false;
        }
        self.measure();
        true
    }

    fn measure(&mut self) {
        let now = self.squares.map(|s| s / self.count as f32);
        // Over two measures: a low note does not turn round in less.
        let power = std::array::from_fn(|k| ((now[k] + self.raw[k]) / 2.0).sqrt());
        self.powers = [power, self.powers[0], self.powers[1]];
        (self.raw, self.squares, self.count) = (now, [0.0; 4], 0);
        for (k, hiss) in HISS.into_iter().enumerate() {
            // Forgets half of the loudest in six seconds.
            self.tops[k] = (self.tops[k] * 0.998_85).max(power[k]).max(hiss);
            let full = ((power[k] - hiss) / (self.tops[k] - hiss).max(hiss)).clamp(0.0, 1.0);
            self.levels[k] = full.powf(0.8).max(self.levels[k] * 0.87);
        }
        for (hit, k) in self.hits.iter_mut().zip([1, 3]) {
            let rise = (power[k] - self.powers[2][k]) / self.tops[k];
            // Hiss has its own small jumps.
            hit.hear(if power[k] > HISS[k] * 2.0 { rise.max(0.0) } else { 0.0 });
        }
    }

    pub fn heard(&self) -> Heard {
        let [level, bass, mids, highs] = self.levels;
        Part::ALL.map(|part| match part {
            Part::Level => level,
            Part::Kick => self.hits[0].glow,
            Part::Bass => bass,
            Part::Mids => mids,
            Part::Hats => self.hits[1].glow,
            Part::Highs => highs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{RATE, Track};

    /// What is heard every hundredth of a second.
    fn hear(sound: impl Iterator<Item = f32>) -> Vec<Heard> {
        let mut listener = Listener::new(RATE as f32);
        let mut heard = Vec::new();
        for x in sound {
            if listener.hear(x) {
                heard.push(listener.heard());
            }
        }
        heard
    }

    fn groove(gain: f32) -> Vec<Heard> {
        let sound = Track::groove().sound;
        let mono = sound.as_chunks::<2>().0.iter();
        hear(mono.map(|[l, r]| (f32::from(*l) + f32::from(*r)) / 65_536.0 * gain))
    }

    fn hits(heard: &[Heard], part: Part) -> usize {
        heard.iter().filter(|h| h[part as usize] == 1.0).count()
    }

    #[test]
    fn the_kicks_are_heard_when_they_come() {
        let track = Track::groove();
        // It jumps up on a hit, and falls until the next.
        let read = |i: usize| track.read(Part::Kick, i as f32 / 100.0, 0.25);
        let heard = groove(1.0);
        let kicks: Vec<usize> = (1..heard.len()).filter(|i| read(*i) > read(i - 1)).collect();
        let found: Vec<usize> =
            (0..heard.len()).filter(|i| heard[*i][Part::Kick as usize] == 1.0).collect();
        assert!(kicks.len() > 10);
        // The track is told all at once, and this only as it comes.
        let near = |a: &usize, all: &[usize]| all.iter().any(|b| a.abs_diff(*b) <= 4);
        let missed = kicks.iter().filter(|k| !near(k, &found)).count();
        let wrong = found.iter().filter(|k| !near(k, &kicks)).count();
        assert!(missed <= 1 && wrong <= 1, "{missed} missed, {wrong} wrong, of {}", kicks.len());
    }

    #[test]
    fn a_quiet_room_and_a_loud_one_are_heard_alike() {
        let (loud, quiet) = (groove(1.0), groove(0.1));
        let (a, b) = (hits(&loud, Part::Kick), hits(&quiet, Part::Kick));
        assert!(a > 10 && a.abs_diff(b) <= 2, "{a} {b}");
        let mean = |all: &[Heard]| all.iter().map(|h| h[2]).sum::<f32>() / all.len() as f32;
        assert!((mean(&loud) - mean(&quiet)).abs() < 0.12);
    }

    #[test]
    fn silence_and_hiss_move_nothing() {
        assert!(hear(std::iter::repeat_n(0.0, 50_000)).iter().flatten().all(|v| *v == 0.0));
        let mut seed = 1_u32;
        let hiss = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed as f32 / u32::MAX as f32 - 0.5) * 0.001
        });
        assert!(hear(hiss.take(100_000)).iter().flatten().all(|v| *v < 0.05));
    }

    #[test]
    fn it_rests_when_the_music_stops() {
        let sound = Track::groove().sound;
        let music = sound.as_chunks::<2>().0.iter().map(|[l, _]| f32::from(*l) / 32_768.0);
        let heard = hear(music.chain(std::iter::repeat_n(0.0, RATE as usize)));
        assert!(heard.last().unwrap().iter().all(|v| *v < 0.01));
    }

    #[test]
    fn a_bad_sample_is_forgotten() {
        let bad = [f32::NAN, f32::INFINITY, 1e30].into_iter();
        let heard = hear(bad.chain(std::iter::repeat_n(0.0, 100_000)));
        assert!(heard.iter().flatten().all(|v| v.is_finite()));
        assert!(heard.last().unwrap().iter().all(|v| *v < 0.01));
    }
}
