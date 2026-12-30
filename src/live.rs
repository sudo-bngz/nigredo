//! Playing a drawing in front of people: what is started and stopped, on the beat.
//!
//! Time is counted in beats, so that everything follows when the tempo changes.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::drawing::Drawing;
use crate::layer::Layer;
use crate::timeline::{Pose, Transition, Way};

/// What one key starts: a layer by itself, or a whole group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pad {
    Layer(u32),
    Group(u32),
}

/// Pads that play together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub pads: Vec<Pad>,
}

impl Drawing {
    /// Gives a number to the layers that have none, or that of another one.
    pub fn number_layers(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let mut next = self.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        for layer in &mut self.layers {
            if layer.id == 0 || !seen.insert(layer.id) {
                layer.id = next;
                seen.insert(next);
                next += 1;
            }
        }
    }

    /// The pads, from the bottom. What is hidden has none.
    pub fn pads(&self) -> Vec<Pad> {
        let mut out = Vec::new();
        for layer in self.layers.iter().filter(|l| self.is_open(l)) {
            let pad = layer.group.map_or(Pad::Layer(layer.id), Pad::Group);
            if out.last() != Some(&pad) {
                out.push(pad);
            }
        }
        out
    }

    /// The places of the layers of a pad, from the bottom.
    pub fn layers_of(&self, pad: Pad) -> Vec<usize> {
        let mine = |l: &Layer| match pad {
            Pad::Layer(id) => l.id == id && l.group.is_none(),
            Pad::Group(id) => l.group == Some(id),
        };
        (0..self.layers.len()).filter(|i| mine(&self.layers[*i])).collect()
    }

    /// How many loops of this many seconds a pad takes before it begins again: more
    /// than one for a video that is longer.
    pub fn times_of(&self, pad: Pad, length: f32) -> u32 {
        /// The longest that is worth being prepared, in seconds.
        const MOST: f32 = 64.0;
        let film = self.layers_of(pad).iter().map(|i| self.layers[*i].film()).fold(0.0, f32::max);
        let most = (MOST / length).floor().max(1.0);
        ((film / length - 0.02).ceil().clamp(1.0, most)) as u32
    }

    /// Nothing but a pad, with all its ink: how it lies on the others is not its
    /// own affair.
    pub fn only(&self, pad: Pad) -> Self {
        let bare = |l: &Layer| Layer {
            clips: None,
            lanes: l.loop_lanes().to_vec(),
            inner: Vec::new(),
            ..l.clone()
        };
        let layers: Vec<Layer> = self
            .layers_of(pad)
            .into_iter()
            .map(|i| match pad {
                Pad::Layer(_) => Layer {
                    visible: true,
                    opacity: 1.0,
                    blend: Default::default(),
                    ..bare(&self.layers[i])
                },
                Pad::Group(_) => bare(&self.layers[i]),
            })
            .collect();
        let mine = self.groups.iter().filter(|g| pad == Pad::Group(g.id));
        let groups = mine.map(|g| crate::layer::Group {
            visible: true,
            opacity: 1.0,
            blend: Default::default(),
            ..g.clone()
        });
        Self {
            groups: groups.collect(),
            layers: if layers.is_empty() { vec![Layer::new("")] } else { layers },
            effects: Vec::new(),
            lanes: Vec::new(),
            scenes: Vec::new(),
            solo: Vec::new(),
            active: 0,
            plays: true,
            ..self.clone()
        }
    }
}

/// What a pad does, as its light shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Off,
    /// It starts on the next beat, bar...
    Waits,
    On,
    /// It stops on the next one.
    Ends,
    Leaves,
}

/// A pad that plays, with its beats. The lengths of its transitions are in beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Begun {
    pub from: f64,
    pub enter: Transition,
    pub to: Option<(f64, Transition)>,
}

#[derive(Clone, Copy, Debug)]
struct Run {
    /// The beat it starts on.
    from: f64,
    /// The clock can be set back a little: what runs goes on.
    runs: bool,
    enter: Transition,
    /// The beat it leaves on, and how.
    to: Option<(f64, Transition)>,
}

/// What is being played. The lengths of its transitions are in beats.
#[derive(Clone, Debug)]
pub struct Show {
    /// Since the beginning.
    beat: f64,
    /// Beats per minute.
    pub tempo: f32,
    /// What starts and stops waits for a multiple of this many beats, or for
    /// nothing with 0.
    pub quantum: f32,
    pub by: Transition,
    runs: HashMap<Pad, Run>,
    /// The only pads that are seen, and whether they were off before.
    solo: Vec<(Pad, bool)>,
    taps: Vec<f64>,
}

/// A hand that comes this late, in beats, is still on time.
const LATE: f64 = 0.12;
/// Beyond this many seconds, a tap begins another count.
const PAUSE: f64 = 2.0;

impl Show {
    pub fn new(tempo: f32) -> Self {
        let by = Transition { way: Way::Fade, seconds: 1.0, ..Transition::default() };
        Self {
            beat: 0.0,
            tempo,
            quantum: 4.0,
            by,
            runs: HashMap::new(),
            solo: Vec::new(),
            taps: Vec::new(),
        }
    }

    pub fn beat(&self) -> f64 {
        self.beat
    }

    pub fn advance(&mut self, seconds: f64) {
        self.beat += seconds * f64::from(self.tempo) / 60.0;
        let now = self.beat;
        self.runs.values_mut().for_each(|r| r.runs |= r.from <= now);
        self.runs.retain(|_, r| {
            r.to.is_none_or(|(to, by)| now < to + f64::from(length(&by)) && (r.runs || to > r.from))
        });
    }

    /// Goes to a beat that another clock tells.
    pub fn follow(&mut self, beat: f64, tempo: f32) {
        self.tempo = tempo.clamp(20.0, 400.0);
        self.beat = beat;
        self.advance(0.0);
    }

    /// The beat that what is asked now falls on.
    fn next(&self) -> f64 {
        let q = f64::from(self.quantum);
        if q <= 0.0 {
            return self.beat;
        }
        let last = (self.beat / q).floor() * q;
        if self.beat - last <= LATE { last } else { last + q }
    }

    pub fn light(&self, pad: Pad) -> Light {
        match self.runs.get(&pad) {
            None => Light::Off,
            Some(r) if !r.runs => Light::Waits,
            Some(Run { to: None, .. }) => Light::On,
            Some(Run { to: Some((to, _)), .. }) if self.beat < *to => Light::Ends,
            Some(_) => Light::Leaves,
        }
    }

    /// Whether it plays, or will without another hand on it.
    pub fn is_on(&self, pad: Pad) -> bool {
        matches!(self.light(pad), Light::Waits | Light::On)
    }

    pub fn start(&mut self, pad: Pad) {
        let from = self.next();
        match self.runs.get_mut(&pad) {
            // It had to stop, and goes on after all.
            Some(r) if r.to.is_none_or(|(to, _)| self.beat < to) => r.to = None,
            _ => {
                let run = Run { from, runs: from <= self.beat, enter: self.by, to: None };
                self.runs.insert(pad, run);
            }
        }
    }

    /// Starts without waiting, as if it had on the last beat.
    pub fn start_now(&mut self, pad: Pad) {
        let enter = Transition { way: Way::Cut, ..self.by };
        let from = self.beat.floor();
        self.runs.insert(pad, Run { from, runs: true, enter, to: None });
    }

    pub fn stop(&mut self, pad: Pad) {
        let to = self.next();
        let by = self.by;
        match self.runs.get_mut(&pad) {
            Some(r) if !r.runs => {
                self.runs.remove(&pad);
            }
            Some(r) if r.to.is_none() => r.to = Some((to.max(r.from), by)),
            _ => {}
        }
    }

    /// Starts what is off, and stops what is on.
    pub fn press(&mut self, pad: Pad) {
        if self.is_on(pad) { self.stop(pad) } else { self.start(pad) }
    }

    /// Plays these, and nothing else.
    pub fn play(&mut self, pads: &[Pad]) {
        let others: Vec<Pad> = self.runs.keys().filter(|p| !pads.contains(p)).copied().collect();
        others.into_iter().for_each(|p| self.stop(p));
        for pad in pads {
            if !self.is_on(*pad) {
                self.start(*pad);
            }
        }
    }

    /// Whether these play, and nothing else.
    pub fn plays(&self, pads: &[Pad]) -> bool {
        let on = |p: &&Pad| self.is_on(**p);
        !pads.is_empty()
            && pads.iter().all(|p| self.is_on(*p))
            && self.runs.keys().filter(on).count() == pads.len()
    }

    /// Shows only this pad, at once, or all of them again. With `more`, it joins those
    /// that are seen alone, or leaves them. The others go on in time meanwhile.
    pub fn toggle_solo(&mut self, pad: Pad, more: bool) {
        let was = self.solo.iter().any(|s| s.0 == pad);
        let goes = |p: Pad| if more { p == pad } else { p != pad || was };
        let (gone, stays) = std::mem::take(&mut self.solo).into_iter().partition(|s| goes(s.0));
        self.solo = stays;
        for (p, _) in Vec::<(Pad, bool)>::into_iter(gone).filter(|s| s.1) {
            // It only played for that.
            let cut = Transition { way: Way::Cut, ..self.by };
            if let Some(r) = self.runs.get_mut(&p).filter(|r| r.to.is_none()) {
                r.to = Some((self.beat, cut));
            }
        }
        if !was {
            let off = !matches!(self.light(pad), Light::On | Light::Ends);
            if off {
                self.start_now(pad);
            }
            self.solo.push((pad, off));
        }
    }

    pub fn is_solo(&self, pad: Pad) -> bool {
        self.solo.iter().any(|s| s.0 == pad)
    }

    /// Whether others are seen alone.
    pub fn hides(&self, pad: Pad) -> bool {
        !self.solo.is_empty() && !self.is_solo(pad)
    }

    /// Forgets the pads that are gone.
    pub fn keep(&mut self, pads: &[Pad]) {
        self.solo.retain(|s| pads.contains(&s.0));
        self.runs.retain(|p, _| pads.contains(p));
    }

    /// The pads that have begun: the beat they began on and how, then the same of
    /// their end if they were asked to leave.
    pub fn begun(&self) -> impl Iterator<Item = (Pad, Begun)> {
        let runs = self.runs.iter().filter(|(_, r)| r.runs);
        runs.map(|(pad, r)| (*pad, Begun { from: r.from, enter: r.enter, to: r.to }))
    }

    /// The beat of the next one to begin, if none has yet.
    pub fn first(&self) -> Option<f64> {
        self.runs.values().map(|r| r.from).min_by(f64::total_cmp)
    }

    /// How a pad is now, and how many beats it has played. `None` when it is off.
    pub fn pose(&self, pad: Pad) -> Option<(Pose, f64)> {
        let run = self.runs.get(&pad).filter(|r| r.runs)?;
        let since = (self.beat - run.from).max(0.0);
        let mut pose = Pose::resting(1.0);
        match run.to.filter(|(to, _)| self.beat >= *to) {
            Some((to, by)) => {
                let share = 1.0 - (self.beat - to) as f32 / length(&by).max(1e-3);
                if share <= 0.0 {
                    return None;
                }
                pose.cross(&by, share, true);
            }
            None => {
                let share = since as f32 / length(&run.enter).max(1e-3);
                if share < 1.0 && run.enter.way != Way::Cut {
                    pose.cross(&run.enter, share, false);
                }
            }
        }
        Some((pose, since))
    }

    /// A hand that beats time, `at` being in seconds. The first beat is the first of
    /// a bar.
    pub fn tap(&mut self, at: f64) {
        if self.taps.last().is_none_or(|last| at - last > PAUSE) {
            self.taps.clear();
        }
        self.taps.push(at);
        let count = self.taps.len();
        if count == 1 {
            self.beat = (self.beat / 4.0).round() * 4.0;
            return;
        }
        let first = count.saturating_sub(9);
        let mean = (at - self.taps[first]) / (count - 1 - first) as f64;
        self.tempo = ((60.0 / mean) as f32).clamp(30.0, 300.0);
        self.beat = self.beat.round();
    }
}

fn length(by: &Transition) -> f32 {
    if by.way == Way::Cut { 0.0 } else { by.seconds }
}

/// How many beats a loop of this length takes: always a whole number, for it to
/// stay with the music.
pub fn beats(seconds: f32, tempo: f32) -> f64 {
    f64::from((seconds * tempo / 60.0).round().max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Pad = Pad::Layer(1);
    const B: Pad = Pad::Group(1);

    /// At 60, a second is a beat.
    fn show() -> Show {
        let mut s = Show::new(60.0);
        s.advance(0.5);
        s
    }

    #[test]
    fn a_pad_waits_for_the_bar_and_leaves_on_one() {
        let mut s = show();
        s.press(A);
        assert_eq!((s.light(A), s.pose(A)), (Light::Waits, None));
        s.advance(3.5);
        assert_eq!(s.light(A), Light::On);
        s.advance(0.5);
        let (pose, since) = s.pose(A).unwrap();
        assert!((pose.opacity - 0.5).abs() < 1e-3 && (since - 0.5).abs() < 1e-6);
        s.advance(1.0);
        assert_eq!(s.pose(A).unwrap().0, Pose::resting(1.0));
        s.press(A);
        assert_eq!(s.light(A), Light::Ends);
        s.advance(2.75);
        assert_eq!(s.light(A), Light::Leaves);
        assert!((s.pose(A).unwrap().0.opacity - 0.75).abs() < 1e-3);
        s.advance(0.75);
        assert_eq!((s.light(A), s.pose(A)), (Light::Off, None));
    }

    #[test]
    fn a_second_thought_changes_nothing() {
        let mut s = show();
        s.press(A);
        s.press(A);
        assert_eq!(s.light(A), Light::Off);
        s.press(A);
        s.advance(4.0);
        s.press(A);
        s.press(A);
        s.advance(8.0);
        assert_eq!(s.light(A), Light::On);
        assert!((s.pose(A).unwrap().1 - 8.5).abs() < 1e-6, "it never stopped");
    }

    #[test]
    fn a_late_hand_is_on_time() {
        let mut s = show();
        s.advance(3.6);
        s.press(A);
        assert_eq!(s.light(A), Light::On);
        assert!((s.pose(A).unwrap().1 - 0.1).abs() < 1e-6);
        s.quantum = 0.0;
        s.advance(1.3);
        s.press(B);
        assert_eq!(s.pose(B).unwrap().1, 0.0);
    }

    #[test]
    fn a_pad_is_seen_alone_and_the_others_go_on() {
        let mut s = show();
        s.press(A);
        s.advance(8.0);
        let since = s.pose(A).unwrap().1;
        // It was off: it plays for the time of the solo.
        s.toggle_solo(B, false);
        assert!(s.hides(A) && !s.hides(B) && s.light(B) == Light::On);
        s.advance(2.0);
        s.toggle_solo(B, false);
        s.advance(0.1);
        assert!(!s.hides(A) && s.light(B) == Light::Off);
        assert!((s.pose(A).unwrap().1 - since - 2.1).abs() < 1e-6, "it never stopped");
        s.toggle_solo(A, false);
        s.toggle_solo(B, true);
        assert!(!s.hides(A) && !s.hides(B));
        s.toggle_solo(A, false);
        s.advance(0.1);
        assert_eq!((s.light(A), s.light(B)), (Light::On, Light::Off));
        assert!(!s.hides(B), "nothing is seen alone any more");
    }

    #[test]
    fn a_pad_can_start_at_once_and_be_in_time() {
        let mut s = show();
        s.advance(2.2);
        s.start_now(A);
        let (pose, since) = s.pose(A).unwrap();
        assert_eq!((s.light(A), pose), (Light::On, Pose::resting(1.0)));
        assert!((since - 0.7).abs() < 1e-6);
    }

    #[test]
    fn a_scene_plays_alone() {
        let mut s = show();
        s.quantum = 0.0;
        s.by.way = Way::Cut;
        s.press(A);
        s.play(&[B]);
        assert!(s.plays(&[B]) && !s.plays(&[A, B]));
        s.advance(0.1);
        assert_eq!((s.light(A), s.light(B)), (Light::Off, Light::On));
        s.play(&[A, B]);
        assert!(s.plays(&[A, B]));
        s.keep(&[A]);
        assert!(s.plays(&[A]));
    }

    #[test]
    fn the_hand_gives_the_tempo() {
        let mut s = show();
        s.press(A);
        s.advance(4.7);
        for i in 0..5 {
            s.tap(10.0 + f64::from(i) * 0.5);
            assert_eq!(s.beat(), s.beat().round());
        }
        assert!((s.tempo - 120.0).abs() < 0.01);
        assert_eq!(s.light(A), Light::On, "the clock went back, and it plays on");
        s.tap(100.0);
        assert!((s.tempo - 120.0).abs() < 0.01, "one tap is no tempo");
        assert_eq!(s.beat() % 4.0, 0.0);
    }

    #[test]
    fn layers_have_numbers_and_groups_one_pad() {
        let mut d = Drawing::with_seed(1);
        d.layers = (0..4).map(|_| Layer::new("Layer")).collect();
        d.gather(&[1, 2]);
        d.number_layers();
        let ids: Vec<u32> = d.layers.iter().map(|l| l.id).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        // A copy has the number of the other until then.
        d.layers.insert(1, d.layers[0].clone());
        d.number_layers();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), [1, 5, 2, 3, 4]);
        assert_eq!(d.pads(), [Pad::Layer(1), Pad::Layer(5), Pad::Group(1), Pad::Layer(4)]);
        d.groups[0].opacity = 0.3;
        let only = d.only(Pad::Group(1));
        assert_eq!((only.layers.len(), only.groups[0].opacity), (2, 1.0));
        d.layers[0].visible = false;
        assert_eq!(d.pads().len(), 3);
    }

    #[test]
    fn a_loop_takes_whole_beats() {
        assert_eq!(beats(8.0, 120.0), 16.0);
        assert_eq!(beats(7.9, 120.0), 16.0);
        assert_eq!(beats(0.1, 120.0), 1.0);
    }
}
