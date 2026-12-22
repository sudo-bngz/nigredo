//! Listens to an audio input and keeps only how loud it is.
//!
//! The input is open while something on the toolbar needs it, and closed as soon
//! as nothing does. No sound is ever stored.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Data, FromSample, Sample, SampleFormat, SizedSample};

pub struct Ear {
    /// Closes the input when dropped.
    _stream: cpal::Stream,
    level: Arc<AtomicU32>,
    lost: Arc<AtomicU32>,
}

impl Ear {
    /// Opens the input with this name, or the system's default one.
    pub fn open(name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = match name {
            Some(name) => host
                .input_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.to_string() == name)
                .ok_or_else(|| format!("{name} is gone"))?,
            None => host.default_input_device().ok_or("no audio input")?,
        };
        let config = device.default_input_config().map_err(|e| e.to_string())?;
        let format = config.sample_format();
        let read: fn(&Data, usize) -> f32 = match format {
            SampleFormat::F32 => loudness::<f32>,
            SampleFormat::I16 => loudness::<i16>,
            SampleFormat::I24 => loudness::<cpal::I24>,
            SampleFormat::I32 => loudness::<i32>,
            SampleFormat::U16 => loudness::<u16>,
            SampleFormat::U8 => loudness::<u8>,
            other => return Err(format!("unsupported audio format {other}")),
        };
        let channels = usize::from(config.channels()).max(1);
        let rate = config.sample_rate() as f32;
        let level = Arc::new(AtomicU32::new(0));
        let lost = Arc::new(AtomicU32::new(0));
        let (heard, failed) = (level.clone(), lost.clone());
        let stream = device
            .build_input_stream_raw(
                config.into(),
                format,
                move |data, _| {
                    let now = read(data, channels);
                    let before = f32::from_bits(heard.load(Ordering::Relaxed));
                    // Rises at once and falls over a tenth of a second, whatever
                    // the size of the buffer.
                    let seconds = (data.len() / channels) as f32 / rate;
                    let fallen = before * (-seconds / 0.1).exp();
                    heard.store(now.max(fallen).to_bits(), Ordering::Relaxed);
                },
                move |e| {
                    use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
                    if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                        failed.store(1, Ordering::Relaxed);
                    }
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, level, lost })
    }

    /// Between 0 and 1. A gain of 1 suits a line input at its usual level.
    pub fn level(&self, gain: f32) -> f32 {
        let rms = f32::from_bits(self.level.load(Ordering::Relaxed));
        1.0 - (-rms * gain * 6.0).exp()
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed) != 0
    }
}

pub fn inputs() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|all| all.map(|d| d.to_string()).collect())
        .unwrap_or_default()
}

/// The root mean square of the loudest channel. Averaging the channels instead
/// would make one synth on an eight-input interface almost silent.
fn loudness<T: SizedSample>(data: &Data, channels: usize) -> f32
where
    f32: FromSample<T>,
{
    let samples = data.as_slice::<T>().unwrap_or_default();
    let frames = (samples.len() / channels).max(1) as f32;
    (0..channels)
        .map(|c| {
            let channel = samples.iter().skip(c).step_by(channels);
            let power: f32 = channel.map(|s| f32::from_sample(*s).powi(2)).sum();
            (power / frames).sqrt()
        })
        .fold(0.0, f32::max)
}
