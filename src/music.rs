//! The music of the film: the track being read, and the speaker that plays it.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::Context;
use nigredo::track::{Excerpt, Track};

use crate::speaker::Speaker;

/// How wide the picture of a track is, in points.
pub const OUTLINE: usize = 220;
const KINDS: [&str; 10] = ["wav", "aif", "aiff", "flac", "mp3", "m4a", "aac", "ogg", "opus", "mp4"];

type Read = Result<Track, String>;

pub struct Music {
    /// Beats per minute, as heard or as corrected by hand.
    pub tempo: f32,
    /// How many bars are looped, or 0 for all of them.
    pub bars: u32,
    pub volume: f32,
    /// The picture of the track.
    pub outline: Vec<f32>,
    reading: Option<Receiver<Read>>,
    /// Opened with the first sound, or why it could not be.
    speaker: Option<Result<Speaker, String>>,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            tempo: 120.0,
            bars: 4,
            volume: 0.8,
            outline: Vec::new(),
            reading: None,
            speaker: None,
        }
    }
}

impl Music {
    /// Asks for a file, then reads it.
    pub fn ask(&mut self, ctx: &Context) {
        let dialog = rfd::FileDialog::new().add_filter("Music", &KINDS);
        if let Some(path) = dialog.pick_file() {
            self.open(ctx, path);
        }
    }

    /// Reads a track in the background: a long one takes seconds.
    pub fn open(&mut self, ctx: &Context, path: PathBuf) {
        let (done, reading) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let read = Track::open(&path).map_err(|e| format!("{}: {e}", path.display()));
            // Nobody waits any more when another one was asked for.
            let _ = done.send(read);
            ctx.request_repaint();
        });
        self.reading = Some(reading);
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn received(&mut self) -> Option<Read> {
        let read = match self.reading.as_ref()?.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("this file could not be read".into()),
        };
        self.reading = None;
        Some(read)
    }

    /// Plays on, and returns the moment of the loop that is heard. Without
    /// music or without a speaker there is none.
    pub fn play(&mut self, excerpt: Option<&Excerpt>, length: f32, at: f32) -> Option<f32> {
        let excerpt = excerpt?;
        if matches!(&self.speaker, Some(Ok(s)) if s.is_lost()) {
            self.speaker = None;
        }
        let speaker = self.speaker.get_or_insert_with(Speaker::open).as_mut().ok()?;
        // The ear hears halves where the slider is at three quarters.
        Some(speaker.play(excerpt, length, at, self.volume.powi(2)))
    }

    pub fn rest(&mut self) {
        match &mut self.speaker {
            Some(Ok(speaker)) => speaker.rest(),
            // Tried again the next time.
            _ => self.speaker = None,
        }
    }

    pub fn problem(&self) -> Option<&str> {
        self.speaker.as_ref()?.as_ref().err().map(String::as_str)
    }
}
