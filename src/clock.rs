//! Follows the clock of another machine: a drum machine, a mixer, a sequencer.
//!
//! It sends 24 ticks in each beat, and says when a song starts. The ticks come a little
//! early or late, so none of them is believed alone.

use std::collections::VecDeque;

/// What a clock says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pulse {
    Tick,
    /// The next tick is the first of the song.
    Start,
    /// The song goes on from where it was.
    Continue,
    Stop,
    /// The song has been moved to this beat.
    Place(f64),
}

const TICKS: f64 = 24.0;
/// Two beats of them tell the tempo well enough.
const MANY: usize = 48;
/// This many are needed before anything is told.
const FEW: usize = 5;
/// After this many seconds without a tick, the clock is gone. It is one tick of 5
/// beats a minute.
const GONE: f64 = 0.5;
/// A tick that is this far from where it was expected, in ticks, means that the
/// tempo has jumped.
const JUMP: f64 = 0.75;
/// A song starts on a multiple of this many beats, which is the longest wait of a pad.
const PHRASE: f64 = 16.0;

#[derive(Clone, Debug, Default)]
pub struct Follower {
    /// When the last ticks came, in seconds.
    times: VecDeque<f64>,
    /// The beat of the song that the last tick was.
    place: f64,
    /// The beat that the next tick is, after a start.
    next: Option<f64>,
    /// Where the song was moved to or stopped.
    held: f64,
    /// What to add to a beat of the song to have one of the show.
    offset: Option<f64>,
    /// The song has just started: its bars are those of the show.
    starts: bool,
    /// The beat that was told last. It never goes back by itself.
    told: Option<f64>,
}

impl Follower {
    pub fn hear(&mut self, pulse: Pulse, at: f64) {
        match pulse {
            Pulse::Tick => self.tick(at),
            Pulse::Start => self.next = Some(0.0),
            Pulse::Continue => self.next = Some(self.held),
            Pulse::Stop => self.held = self.place + 1.0 / TICKS,
            Pulse::Place(beat) => self.held = beat,
        }
    }

    fn tick(&mut self, at: f64) {
        if self.times.back().is_some_and(|last| at - last > GONE) {
            // It has come back: it goes on from where the show is.
            self.times.clear();
            (self.offset, self.told) = (None, None);
        }
        if let Some((last, long)) = self.line() {
            let off = (at - last) / long - 1.0;
            if off.abs() > JUMP {
                // What it was before says nothing of what it is now.
                let old = self.times.len().saturating_sub(1);
                self.times.drain(..old);
            }
        }
        self.times.push_back(at);
        if self.times.len() > MANY {
            self.times.pop_front();
        }
        match self.next.take() {
            Some(place) => (self.place, self.starts) = (place, true),
            None => self.place += 1.0 / TICKS,
        }
    }

    /// The line that goes best through the ticks: when the last one was due, and how
    /// long one takes.
    fn line(&self) -> Option<(f64, f64)> {
        let count = self.times.len();
        if count < FEW {
            return None;
        }
        // From the first, or the numbers would be too big to be told apart.
        let first = self.times[0];
        let (middle, mut sum, mut both, mut wide) = ((count - 1) as f64 / 2.0, 0.0, 0.0, 0.0);
        for (i, t) in self.times.iter().enumerate() {
            let x = i as f64 - middle;
            sum += t - first;
            both += x * (t - first);
            wide += x * x;
        }
        let long = (both / wide).max(1e-3);
        Some((first + sum / count as f64 + middle * long, long))
    }

    /// Whether ticks still come.
    pub fn is_heard(&self, now: f64) -> bool {
        self.times.back().is_some_and(|last| now - last < GONE)
    }

    /// The beat of the show at this moment, which was at `beat` until now, and the
    /// tempo. `None` when there is no clock to follow.
    pub fn read(&mut self, now: f64, beat: f64) -> Option<(f64, f32)> {
        if !self.is_heard(now) {
            return None;
        }
        let (last, long) = self.line()?;
        // Late ticks do not hold it back, but it does not run away without them.
        let ahead = ((now - last) / long).clamp(-2.0, 6.0) / TICKS;
        let song = self.place + ahead;
        if self.starts {
            let phrase = ((beat - song) / PHRASE).ceil() * PHRASE;
            (self.offset, self.starts, self.told) = (Some(phrase), false, None);
        }
        let offset = *self.offset.get_or_insert(beat - song);
        let beat = (song + offset).max(self.told.unwrap_or(f64::MIN));
        self.told = Some(beat);
        Some((beat, (60.0 / (long * TICKS)) as f32))
    }

    /// The hand says which beat it is now: some clocks never do.
    pub fn align(&mut self, now: f64, beat: f64) {
        let Some((last, long)) = self.line().filter(|_| self.is_heard(now)) else {
            return;
        };
        let song = self.place + (now - last) / long / TICKS;
        (self.offset, self.starts, self.told) = (Some(beat - song), false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ticks from a moment on, each up to two milliseconds late.
    fn ticks(f: &mut Follower, from: f64, tempo: f64, count: usize) -> f64 {
        let long = 60.0 / tempo / TICKS;
        for i in 0..count {
            let late = [0.0, 1.3, 0.4, 2.0, 0.9, 1.7][i % 6] / 1000.0;
            f.hear(Pulse::Tick, from + i as f64 * long + late);
        }
        from + count as f64 * long
    }

    #[test]
    fn it_finds_the_tempo_and_goes_on_from_where_the_show_is() {
        let mut f = Follower::default();
        assert_eq!(f.read(0.0, 3.0), None);
        let now = ticks(&mut f, 10.0, 124.0, 60);
        let (beat, tempo) = f.read(now, 7.3).unwrap();
        assert!((beat - 7.3).abs() < 1e-9 && (tempo - 124.0).abs() < 0.3, "{beat} {tempo}");
        // Half a beat later.
        let later = ticks(&mut f, now, 124.0, 12);
        assert!((f.read(later, 0.0).unwrap().0 - 7.8).abs() < 0.01);
    }

    #[test]
    fn a_start_is_the_first_beat_of_a_phrase() {
        let mut f = Follower::default();
        let now = ticks(&mut f, 0.0, 120.0, 48);
        f.read(now, 5.4);
        f.hear(Pulse::Start, now);
        // The first tick of the song is now, and the second beat is half a second on.
        let later = ticks(&mut f, now, 120.0, 24);
        assert!((f.read(later, 6.4).unwrap().0 - 17.0).abs() < 0.02);
    }

    #[test]
    fn a_song_that_goes_on_keeps_its_bars() {
        let mut f = Follower::default();
        let now = ticks(&mut f, 0.0, 120.0, 48);
        f.hear(Pulse::Place(6.0), now);
        f.hear(Pulse::Continue, now);
        let later = ticks(&mut f, now, 120.0, 1);
        let beat = f.read(later, 21.0).unwrap().0;
        assert!((beat.rem_euclid(16.0) - 6.0).abs() < 0.1 && beat >= 21.0, "{beat}");
    }

    #[test]
    fn it_never_goes_back_and_leaves_when_the_ticks_do() {
        let mut f = Follower::default();
        let mut now = 0.0;
        let mut last = 0.0;
        for tempo in [120.0, 126.0, 90.0, 174.0, 60.0] {
            for _ in 0..40 {
                now = ticks(&mut f, now, tempo, 5);
                if let Some((beat, _)) = f.read(now, last) {
                    assert!(beat >= last);
                    last = beat;
                }
            }
            let (_, told) = f.read(now, last).unwrap();
            assert!((f64::from(told) / tempo - 1.0).abs() < 0.01, "{told} {tempo}");
        }
        assert_eq!(f.read(now + 1.0, last), None);
        // When it comes back, nothing jumps.
        let now = ticks(&mut f, now + 5.0, 60.0, 12);
        assert!((f.read(now, last + 9.0).unwrap().0 - last - 9.0).abs() < 1e-9);
    }

    #[test]
    fn the_hand_can_say_where_the_beat_is() {
        let mut f = Follower::default();
        let now = ticks(&mut f, 0.0, 100.0, 48);
        f.read(now, 2.6);
        f.align(now, 4.0);
        assert!((f.read(now, 0.0).unwrap().0 - 4.0).abs() < 1e-9);
        f.align(now, 0.0);
        assert!(f.read(now, 9.0).unwrap().0.abs() < 1e-9);
    }
}
