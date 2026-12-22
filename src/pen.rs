//! Turns raw samples into a trail with a weight at every point.

use crate::geometry::{Station, round_corners};
use crate::mark::Sample;

/// Speed, in points per second, at which an unpressured line is half as heavy.
const HALF_WEIGHT_SPEED: f32 = 900.0;

/// A tablet gives the weight directly. A mouse has none to give, so it is taken
/// from speed: a slow hand leaves more ink.
///
/// `sound` is how much the weight also follows what was heard.
pub fn trail(samples: &[Sample], sound: f32) -> Vec<Station> {
    let mut out: Vec<Station> = Vec::with_capacity(samples.len());
    let mut previous: Option<&Sample> = None;
    let mut weight = 0.0;
    for s in samples {
        let target = match (s.pressure, previous) {
            (Some(p), _) => p.clamp(0.0, 1.0),
            (None, Some(before)) => {
                let speed = s.at.distance(before.at) / (s.time - before.time).max(1e-3);
                1.0 / (1.0 + speed / HALF_WEIGHT_SPEED)
            }
            (None, None) => 0.5,
        };
        // Speed is noisy, pressure is not.
        let follow = if s.pressure.is_some() { 0.6 } else { 0.2 };
        weight = if previous.is_none() { target } else { weight + (target - weight) * follow };
        previous = Some(s);
        let weight = weight * hearing(s, sound);
        match out.last_mut() {
            Some(last) if last.at.distance(s.at) < 0.75 => last.weight = last.weight.max(weight),
            _ => out.push(Station { at: s.at, weight }),
        }
    }
    round_corners(&round_corners(&out))
}

/// The factor by which sound swells a sample: 1 when it has no influence, near
/// 0 for silence, above 1 for loud passages.
pub fn hearing(sample: &Sample, sound: f32) -> f32 {
    1.0 + (sample.sound * 2.5 - 1.0) * sound
}
