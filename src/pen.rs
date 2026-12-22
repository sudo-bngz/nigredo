//! Turns raw samples into a trail.

use crate::geometry::{Station, round_corners};
use crate::mark::Sample;

/// Speed, in points per second, at which an unpressured line is half as heavy.
const HALF_WEIGHT_SPEED: f32 = 900.0;

/// What each sample says of the hand. A tablet gives the weight directly. A
/// mouse has none to give, so it is taken from speed: a slow hand leaves more
/// ink.
pub fn weigh(samples: &[Sample]) -> Vec<Station> {
    let mut out: Vec<Station> = Vec::with_capacity(samples.len());
    let mut previous: Option<&Sample> = None;
    let (mut weight, mut speed) = (0.0, 0.0);
    for s in samples {
        if let Some(before) = previous {
            let now = s.at.distance(before.at) / (s.time - before.time).max(1e-3);
            let target = s.pressure.unwrap_or(1.0 / (1.0 + now / HALF_WEIGHT_SPEED));
            // Speed is noisy, pressure is not.
            let follow = if s.pressure.is_some() { 0.6 } else { 0.2 };
            weight += (target.clamp(0.0, 1.0) - weight) * follow;
            speed += (now - speed) * 0.3;
        } else {
            weight = s.pressure.unwrap_or(0.5).clamp(0.0, 1.0);
        }
        previous = Some(s);
        match out.last_mut() {
            // The hand rests: the place keeps the heaviest and the loudest.
            Some(last) if last.at.distance(s.at) < 0.75 => {
                last.weight = last.weight.max(weight);
                last.sound = last.sound.max(s.sound);
            }
            last => {
                let along = last.map_or(0.0, |l| l.along + l.at.distance(s.at));
                let sound = s.sound;
                out.push(Station { at: s.at, weight, time: s.time, speed, sound, along });
            }
        }
    }
    out
}

/// The same trail without its corners.
pub fn round(trail: &[Station]) -> Vec<Station> {
    round_corners(&round_corners(trail))
}
