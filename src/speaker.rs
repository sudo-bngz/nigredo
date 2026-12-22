//! Plays the excerpt of a track, and tells which moment is being heard: the
//! film follows the sound, for the ear forgives less than the eye.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Data, FromSample, SampleFormat, SizedSample};
use nigredo::track::{Excerpt, RATE, Track};

#[derive(Default)]
struct Deck {
    excerpt: Option<Excerpt>,
    /// Frames of the track in one round of the loop.
    round: usize,
    /// Where in the round it was started, in frames.
    origin: f64,
    /// How many were played since.
    played: f64,
    /// When the last buffer was asked for, how many had been played before it,
    /// and how many frames later it is heard.
    asked: Option<(Instant, f64, f64)>,
    volume: f32,
}

pub struct Speaker {
    /// Goes quiet when dropped.
    _stream: cpal::Stream,
    deck: Arc<Mutex<Deck>>,
    lost: Arc<AtomicBool>,
    /// What is on: the track, where it begins, and the length of the loop.
    on: Option<(Arc<Track>, f32, Option<f32>, f32)>,
}

impl Speaker {
    pub fn open() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("no audio output")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let format = config.sample_format();
        let fill: fn(&mut Data, usize, f64, &mut Deck) = match format {
            SampleFormat::F32 => fill::<f32>,
            SampleFormat::I16 => fill::<i16>,
            SampleFormat::I24 => fill::<cpal::I24>,
            SampleFormat::I32 => fill::<i32>,
            SampleFormat::U16 => fill::<u16>,
            SampleFormat::U8 => fill::<u8>,
            other => return Err(format!("unsupported audio format {other}")),
        };
        let channels = usize::from(config.channels()).max(1);
        // Frames of the track for one frame of the output.
        let pace = f64::from(RATE) / f64::from(config.sample_rate());
        let deck = Arc::new(Mutex::new(Deck::default()));
        let lost = Arc::new(AtomicBool::new(false));
        let (played, failed) = (deck.clone(), lost.clone());
        let stream = device
            .build_output_stream_raw(
                config.into(),
                format,
                move |data, info| {
                    let time = info.timestamp();
                    let late = time.playback.duration_since(time.callback).as_secs_f64();
                    let mut deck = hold(&played);
                    deck.asked = Some((Instant::now(), deck.played, late * f64::from(RATE)));
                    fill(data, channels, pace, &mut deck);
                },
                move |e| {
                    use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
                    if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                        failed.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, deck, lost, on: None })
    }

    /// Keeps this excerpt playing in a loop, and returns the moment that is
    /// heard. A change starts it again from `at`.
    pub fn play(&mut self, excerpt: &Excerpt, length: f32, at: f32, volume: f32) -> f32 {
        let rate = f64::from(RATE);
        let mut deck = hold(&self.deck);
        deck.volume = volume;
        let same = self.on.as_ref().is_some_and(|(track, from, every, long)| {
            let same = (*from, *every, *long) == (excerpt.from, excerpt.every, length);
            same && Arc::ptr_eq(track, &excerpt.track)
        });
        if !same {
            self.on = Some((excerpt.track.clone(), excerpt.from, excerpt.every, length));
            deck.round = ((f64::from(length) * rate).round() as usize).max(1);
            deck.origin = f64::from(at) * rate;
            deck.played = 0.0;
            deck.asked = None;
            deck.excerpt = Some(excerpt.clone());
            return at;
        }
        let Some((when, before, late)) = deck.asked else {
            return at;
        };
        let heard = (before - late + when.elapsed().as_secs_f64() * rate).max(0.0);
        ((deck.origin + heard).rem_euclid(deck.round as f64) / rate) as f32
    }

    pub fn rest(&mut self) {
        if self.on.take().is_some() {
            hold(&self.deck).excerpt = None;
        }
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

/// Nothing can be left half done in a deck, so a panic elsewhere is no harm.
fn hold(deck: &Mutex<Deck>) -> MutexGuard<'_, Deck> {
    deck.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fill<T: SizedSample + FromSample<f32>>(
    data: &mut Data,
    channels: usize,
    pace: f64,
    deck: &mut Deck,
) {
    for frame in data.as_slice_mut::<T>().unwrap_or_default().chunks_mut(channels) {
        let mut heard = [0.0; 2];
        if let Some(excerpt) = &deck.excerpt {
            let at = (deck.origin + deck.played).rem_euclid(deck.round as f64);
            let (i, part) = (at as usize, at.fract() as f32);
            let a = excerpt.frame(deck.round, i);
            let b = excerpt.frame(deck.round, i + 1);
            heard = [0, 1].map(|c| (a[c] + (b[c] - a[c]) * part) * deck.volume);
            deck.played += pace;
        }
        for (c, out) in frame.iter_mut().enumerate() {
            // One channel gets both sides, and those after the second nothing.
            *out = T::from_sample(match (channels, c) {
                (1, _) => (heard[0] + heard[1]) / 2.0,
                (_, 0 | 1) => heard[c],
                _ => 0.0,
            });
        }
    }
}
