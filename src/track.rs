//! A piece of music, and what can be told from it: how loud each part of the
//! spectrum is, where the hits are, and the tempo.

use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Frames of sound per second. Everything is brought to this rate.
pub const RATE: u32 = 44_100;
/// How many frames the end of a loop takes to melt into its beginning.
const MELT: usize = 132;
/// Samples between two measures: a hundredth of a second.
const HOP: usize = (RATE / 100) as usize;

/// What a track can be asked for, in the order of the jacks of its module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Part {
    Level,
    Kick,
    Bass,
    Mids,
    Hats,
    Highs,
}

impl Part {
    pub const ALL: [Self; 6] =
        [Self::Level, Self::Kick, Self::Bass, Self::Mids, Self::Hats, Self::Highs];

    pub fn name(self) -> &'static str {
        match self {
            Self::Level => "Level",
            Self::Kick => "Kick",
            Self::Bass => "Bass",
            Self::Mids => "Mids",
            Self::Hats => "Hats",
            Self::Highs => "Highs",
        }
    }
}

pub struct Track {
    pub name: String,
    /// The file it was read from, if there is one.
    pub source: Option<PathBuf>,
    /// Left and right, one after the other.
    pub sound: Vec<i16>,
    /// Every hundredth of a second, from 0 to 1: level, bass, mids, highs.
    levels: Vec<[f32; 4]>,
    /// When the hits are, in seconds.
    kicks: Vec<f32>,
    hats: Vec<f32>,
    /// Beats per minute, as well as it can be told.
    pub tempo: f32,
}

impl std::fmt::Debug for Track {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Track({}, {:.1} s, {:.1} bpm)", self.name, self.seconds(), self.tempo)
    }
}

/// The part of a track that a film is made on.
#[derive(Clone, Debug)]
pub struct Excerpt {
    pub track: Arc<Track>,
    /// Where it begins in the track, in seconds.
    pub from: f32,
    /// After how many seconds it starts again, when the film is longer than the
    /// music.
    pub every: Option<f32>,
}

impl Excerpt {
    /// Where it begins, in frames.
    pub fn first(&self) -> usize {
        (f64::from(self.from.max(0.0)) * f64::from(RATE)).round() as usize
    }

    /// What moment of the track is heard at a moment of the film.
    pub fn at(&self, now: f32) -> f32 {
        self.from + self.every.map_or(now, |every| now.rem_euclid(every.max(0.01)))
    }

    /// One frame of a film that is `round` frames long.
    pub fn frame(&self, round: usize, i: usize) -> [f32; 2] {
        let every = self.every.map_or(round, |s| (f64::from(s) * f64::from(RATE)).round() as usize);
        let turn = every.clamp(1, round.max(1));
        self.track.frame(self.first(), turn, i % round.max(1))
    }

    /// The sound of a loop of this length, repeated for as long as `whole`.
    pub fn sound(&self, length: f32, whole: f32) -> Vec<i16> {
        let frames = |s: f32| (f64::from(s) * f64::from(RATE)).round() as usize;
        let round = frames(length).max(1);
        (0..frames(whole))
            .flat_map(|i| self.frame(round, i))
            .map(|v| (v * 32_768.0) as i16)
            .collect()
    }
}

impl Track {
    /// Reads a sound file of any kind that ffmpeg knows.
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        let sound = crate::export::read_sound(path, RATE)?;
        if sound.len() < RATE as usize {
            return Err("there is no sound in it, or less than half a second".into());
        }
        let source = std::path::absolute(path).ok();
        Ok(Self { source, ..Self::new(name.unwrap_or_default(), sound) })
    }

    /// Listens to the whole track at once.
    pub fn new(name: String, sound: Vec<i16>) -> Self {
        let mono: Vec<f32> = sound
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[l, r]| (f32::from(*l) + f32::from(*r)) / 65_536.0)
            .collect();
        let bass = power(&low_pass(&mono, 140.0));
        let mids = power(&low_pass(&high_pass(&mono, 300.0), 3_000.0));
        let highs = power(&high_pass(&mono, 6_000.0));
        let all = power(&mono);
        let kicks = hits(&bass);
        let hats = hits(&highs);
        let tempo = tempo(&bass, &highs);
        let parts = [all, bass, mids, highs].map(even);
        let levels = (0..parts[0].len()).map(|i| std::array::from_fn(|k| parts[k][i])).collect();
        Self { name, source: None, sound, levels, kicks, hats, tempo }
    }

    pub fn seconds(&self) -> f32 {
        (self.sound.len() / 2) as f32 / RATE as f32
    }

    /// What a part does at this moment, from 0 to 1. A hit jumps to 1 and falls
    /// away in `decay` seconds.
    pub fn read(&self, part: Part, at: f32, decay: f32) -> f32 {
        let level = |k: usize| {
            let x = (at * 100.0).max(0.0);
            let i = x as usize;
            let get = |i: usize| self.levels.get(i).map_or(0.0, |l| l[k]);
            get(i) + (get(i + 1) - get(i)) * x.fract()
        };
        let hit = |hits: &[f32]| {
            let next = hits.partition_point(|t| *t <= at);
            // Three times the decay leaves a twentieth.
            next.checked_sub(1).map_or(0.0, |i| (-(at - hits[i]) * 3.0 / decay.max(0.01)).exp())
        };
        match part {
            Part::Level => level(0),
            Part::Bass => level(1),
            Part::Mids => level(2),
            Part::Highs => level(3),
            Part::Kick => hit(&self.kicks),
            Part::Hats => hit(&self.hats),
        }
    }

    /// The nearest kick, if there is one close enough to be the one meant.
    pub fn snap(&self, at: f32) -> f32 {
        let next = self.kicks.partition_point(|t| *t < at);
        [next.checked_sub(1), Some(next)]
            .into_iter()
            .flatten()
            .filter_map(|i| self.kicks.get(i))
            .copied()
            .filter(|t| (t - at).abs() < 0.3)
            .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
            .unwrap_or(at)
    }

    /// One frame of a loop that begins at `first` and is `round` frames long,
    /// from -1 to 1. Its end melts into what comes before its beginning, or it
    /// would click at every turn.
    pub fn frame(&self, first: usize, round: usize, i: usize) -> [f32; 2] {
        let get = |i: usize| {
            [i * 2, i * 2 + 1]
                .map(|i| f32::from(self.sound.get(i).copied().unwrap_or(0)) / 32_768.0)
        };
        let i = i % round.max(1);
        let here = get(first + i);
        let left = round - i;
        if left > MELT || left > first {
            return here;
        }
        let (before, share) = (get(first - left), left as f32 / MELT as f32);
        [0, 1].map(|c| here[c] * share + before[c] * (1.0 - share))
    }

    /// How loud each of `count` equal parts is, for a picture of the track.
    pub fn outline(&self, count: usize) -> Vec<f32> {
        let long = self.levels.len();
        let part = |i: usize| (i * long / count).min(long)..((i + 1) * long / count).min(long);
        let mean = |l: &[[f32; 4]]| l.iter().map(|l| l[0]).sum::<f32>() / l.len().max(1) as f32;
        (0..count).map(|i| mean(&self.levels[part(i)])).collect()
    }

    /// Where the music begins: the first kick, if there is any.
    pub fn first_kick(&self) -> f32 {
        self.kicks.first().copied().unwrap_or(0.0)
    }

    /// A groove that comes with the program: four bars that loop.
    pub fn groove() -> Self {
        Self::new("Groove".into(), groove())
    }
}

/// A second-order filter, with the usual coefficients.
pub(crate) struct Filter {
    b: [f32; 3],
    a: [f32; 2],
    /// The last two samples that came in, and those that went out.
    x: [f32; 2],
    y: [f32; 2],
}

impl Filter {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self { b: b.map(|v| v / a[0]), a: [a[1] / a[0], a[2] / a[0]], x: [0.0; 2], y: [0.0; 2] }
    }

    pub fn low_pass(rate: f32, hertz: f32) -> Self {
        let (sin, cos) = (TAU * hertz / rate).sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let b = (1.0 - cos) / 2.0;
        Self::new([b, 1.0 - cos, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    pub fn high_pass(rate: f32, hertz: f32) -> Self {
        let (sin, cos) = (TAU * hertz / rate).sin_cos();
        let alpha = sin / std::f32::consts::SQRT_2;
        let b = (1.0 + cos) / 2.0;
        Self::new([b, -1.0 - cos, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    pub fn next(&mut self, x: f32) -> f32 {
        let ([b0, b1, b2], [a1, a2]) = (self.b, self.a);
        let ([x1, x2], [y1, y2]) = (self.x, self.y);
        let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        (self.x, self.y) = ([x, x1], [y, y1]);
        y
    }

    fn through(mut self, sound: &[f32]) -> Vec<f32> {
        sound.iter().map(|x| self.next(*x)).collect()
    }
}

fn low_pass(sound: &[f32], hertz: f32) -> Vec<f32> {
    Filter::low_pass(RATE as f32, hertz).through(sound)
}

fn high_pass(sound: &[f32], hertz: f32) -> Vec<f32> {
    Filter::high_pass(RATE as f32, hertz).through(sound)
}

/// The root mean square, every hundredth of a second and over two of them: a
/// low note does not turn round in less.
fn power(sound: &[f32]) -> Vec<f32> {
    let squares: Vec<f32> =
        sound.chunks(HOP).map(|c| c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).collect();
    (0..squares.len()).map(|i| ((squares[i] + squares[i.saturating_sub(1)]) / 2.0).sqrt()).collect()
}

/// The value that only this share of the others stays under.
fn percentile(values: &[f32], share: f32) -> f32 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    sorted.get(((sorted.len() as f32 - 1.0) * share).max(0.0) as usize).copied().unwrap_or(0.0)
}

/// Brings a part to the range from 0 to 1, whatever its place in the mix, and
/// lets it fall softly.
fn even(power: Vec<f32>) -> Vec<f32> {
    let top = percentile(&power, 0.98).max(1e-4);
    let mut held = 0.0_f32;
    power
        .iter()
        .map(|p| {
            let now = (p / top).min(1.0).powf(0.8);
            held = now.max(held * 0.87);
            held
        })
        .collect()
}

/// How much a part grows from one moment to the next.
fn rise(power: &[f32]) -> Vec<f32> {
    let top = percentile(power, 0.98).max(1e-4);
    // There is silence before the track: it can begin with a hit.
    let before = |i: usize| i.checked_sub(2).map_or(0.0, |i| power[i]);
    (0..power.len()).map(|i| ((power[i] - before(i)) / top).max(0.0)).collect()
}

/// Where a part jumps up, in seconds.
fn hits(power: &[f32]) -> Vec<f32> {
    let rise = rise(power);
    let mut hits: Vec<f32> = Vec::new();
    for i in 0..rise.len() {
        let near = &rise[i.saturating_sub(4)..(i + 5).min(rise.len())];
        let around = &rise[i.saturating_sub(60)..(i + 60).min(rise.len())];
        let usual = around.iter().sum::<f32>() / around.len() as f32;
        let peak = near.iter().all(|r| *r <= rise[i]);
        // The rise is seen once it is over: the hit is a little before.
        let at = (i as f32 / 100.0 - 0.015).max(0.0);
        if peak && rise[i] > usual * 2.0 + 0.15 && hits.last().is_none_or(|l| at - l > 0.09) {
            hits.push(at);
        }
    }
    hits
}

/// The tempo whose beats fall best on the rises of the track.
fn tempo(bass: &[f32], highs: &[f32]) -> f32 {
    let rises: Vec<f32> = rise(bass).iter().zip(rise(highs)).map(|(b, h)| b + h * 0.4).collect();
    // Two minutes tell as much as the whole.
    let rises = &rises[..rises.len().min(12_000)];
    // How alike the track is to itself, shifted by that many measures.
    let alike = |shift: f32| -> f32 {
        let (i, part) = (shift as usize, shift.fract());
        if i + 1 >= rises.len() {
            return 0.0;
        }
        let count = rises.len() - i - 1;
        let sum: f32 = (0..count)
            .map(|k| rises[k] * (rises[k + i] * (1.0 - part) + rises[k + i + 1] * part))
            .sum();
        sum / count as f32
    };
    let score = |bpm: f32| {
        let beat = 6_000.0 / bpm;
        // Half and double tempos look alike: the nearest to dancing wins.
        let usual = (-((bpm / 122.0).log2() / 0.6).powi(2)).exp();
        (alike(beat) + alike(beat * 2.0) + alike(beat * 4.0)) * usual
    };
    let best = |from: f32, to: f32, step: f32, score: &dyn Fn(f32) -> f32| {
        let count = ((to - from) / step) as u32;
        let all = (0..=count).map(|i| from + i as f32 * step);
        all.map(|b| (b, score(b))).fold((120.0, 0.0), |a, b| if b.1 > a.1 { b } else { a }).0
    };
    let rough = best(70.0, 190.0, 0.5, &score);
    // Many beats further, a small error becomes a large shift.
    let far = [32.0, 16.0, 8.0, 4.0];
    let far = far.into_iter().find(|n| n * 6_000.0 / rough < rises.len() as f32 * 0.6);
    let Some(far) = far else { return rough };
    let fine = best(rough - 1.0, rough + 1.0, 0.05, &|bpm| alike(far * 6_000.0 / bpm));
    // Machines keep whole tempos.
    if (fine - fine.round()).abs() < 0.12 { fine.round() } else { fine }
}

/// Four bars at 124: kick, hats, a bass line and a stab with its echoes.
fn groove() -> Vec<i16> {
    const BEATS: usize = 16;
    let beat = 60.0 / 124.0;
    let length = (BEATS as f32 * beat * RATE as f32).round() as usize;
    let mut sound = vec![[0.0_f32; 2]; length];
    let mut noise = crate::chance::Chance::new(124, 0, 0);
    // What rings past the end comes back at the beginning.
    let mut strike = |at: f32, seconds: f32, pan: f32, voice: &mut dyn FnMut(f32) -> f32| {
        let first = (at * beat * RATE as f32).round() as usize;
        for i in 0..(seconds * RATE as f32) as usize {
            let v = voice(i as f32 / RATE as f32);
            let [l, r] = &mut sound[(first + i) % length];
            *l += v * (1.0 - pan.max(0.0));
            *r += v * (1.0 + pan.min(0.0));
        }
    };
    for n in 0..BEATS {
        strike(n as f32, 0.32, 0.0, &mut |t| {
            // The pitch falls from a click to a thud.
            let turns = 48.0 * t + 3.6 * (1.0 - (-t * 32.0).exp());
            (turns * TAU).sin() * (-t * 10.0).exp() * 0.85
        });
        let mut last = 0.0;
        strike(n as f32 + 0.5, 0.14, 0.15, &mut |t| {
            let now = noise.signed();
            let bright = now - last;
            last = now;
            bright * (-t * 30.0).exp() * 0.2
        });
    }
    for n in (0..BEATS * 4).filter(|n| n % 4 != 0) {
        let mut last = 0.0;
        let loud = if n % 2 == 0 { 0.07 } else { 0.04 };
        strike(n as f32 / 4.0, 0.05, -0.2, &mut |t| {
            let now = noise.signed();
            let bright = now - last;
            last = now;
            bright * (-t * 90.0).exp() * loud
        });
    }
    let line = [(0.75, 43.65), (1.5, 43.65), (2.25, 51.91), (3.5, 38.89)];
    for bar in 0..BEATS / 4 {
        for (at, hertz) in line {
            let mut soft = 0.0;
            strike((bar * 4) as f32 + at, 0.3, 0.0, &mut |t| {
                let saw = 1.0 - 2.0 * (t * hertz * 2.0).fract();
                soft += (saw - soft) * 0.045;
                (soft + (t * hertz * TAU).sin() * 0.7) * (-t * 9.0).exp() * 0.42
            });
        }
    }
    for bar in [0, 2] {
        for echo in 0..6 {
            let loud = 0.17 * 0.62_f32.powi(echo);
            let pan = if echo % 2 == 0 { -0.5 } else { 0.5 };
            let at = (bar * 4) as f32 + 1.75 + echo as f32 * 0.75;
            let dark = 0.16 * 0.75_f32.powi(echo);
            let mut soft = 0.0;
            strike(at, 0.35, pan, &mut |t| {
                let chord = [174.61, 207.65, 261.63, 311.13];
                let saw: f32 = chord.iter().map(|h| 1.0 - 2.0 * (t * h).fract()).sum();
                soft += (saw / 4.0 - soft) * dark;
                soft * (-t * 13.0).exp() * (1.0 - (-t * 400.0).exp()) * loud * 3.0
            });
        }
    }
    sound
        .into_iter()
        .flatten()
        // Rounds the peaks instead of cutting them.
        .map(|v| ((v * PI / 2.6).tanh() * 30_000.0) as i16)
        .collect()
}
