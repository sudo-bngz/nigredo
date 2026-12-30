//! Writes down what is played on stage, to make a film of it.
//!
//! All of it is kept in beats. The film is then on its bars, even if the tempo was
//! corrected during the set.

use std::collections::HashMap;

use crate::dial::Turns;
use crate::drawing::Drawing;
use crate::layer::Layer;
use crate::live::{Begun, Pad, Show};
use crate::timeline::{Clip, Lane, Round, Target, Transition};

const BAR: f64 = 4.0;
/// How far a line can be from what the hand did, as a share of the knob.
const CLOSE: f32 = 0.006;
/// Moves that are nearer than this many beats are one.
const OFTEN: f64 = 1.0 / 24.0;
/// A knob that waits longer than this has stopped, and moves at once afterwards.
const STILL: f64 = 0.2;

/// What a knob of the stage moves: something of a pad, or of the whole sheet.
type What = (Option<Pad>, Target);

/// The moves of one of them, in beats and in positions of its own knob.
struct Moves {
    points: Vec<(f64, f32)>,
    /// Where it was when it was last looked at.
    last: (f64, f32),
}

pub struct Recorder {
    /// The beat of the show that is the first of the set, once it has begun.
    origin: Option<f64>,
    /// What has played, by pad and by the beat it began on.
    spans: HashMap<(Pad, u64), Begun>,
    /// The beat on which those that did not wait came, which is after that on which
    /// they would have begun.
    late: HashMap<(Pad, u64), f64>,
    moves: HashMap<What, Moves>,
    /// When others were seen alone: from this beat to that one.
    hidden: Vec<(Pad, f64, f64)>,
    beat: f64,
}

impl Recorder {
    /// Begins on the next bar, or with the first pad when nothing plays yet.
    pub fn new(show: &Show) -> Self {
        let origin = show.first().map(|_| (show.beat() / BAR).ceil() * BAR);
        Self {
            origin,
            spans: HashMap::new(),
            late: HashMap::new(),
            moves: HashMap::new(),
            hidden: Vec::new(),
            beat: show.beat(),
        }
    }

    /// How many beats are in it, or `None` while it waits.
    pub fn beats(&self) -> Option<f64> {
        self.origin.map(|o| self.beat - o).filter(|b| *b >= 0.0)
    }

    /// Looks at what is on stage. `light` is that of the black button.
    pub fn watch(&mut self, show: &Show, d: &Drawing, turns: &Turns, light: f32) {
        let now = show.beat();
        let before = std::mem::replace(&mut self.beat, now);
        let origin = match self.origin {
            Some(origin) => origin,
            None => {
                let Some(first) = show.first() else { return };
                *self.origin.insert((first / BAR).floor() * BAR)
            }
        };
        let begun: Vec<_> = show.begun().collect();
        for ((pad, from), old) in &mut self.spans {
            // One that went without being asked to, because it began again or
            // because its layer is gone.
            let there = begun.iter().any(|(p, b)| p == pad && b.from.to_bits() == *from);
            if !there && old.to.is_none() {
                old.to = Some((now, Transition::default()));
            }
        }
        for (pad, _) in begun.iter().filter(|b| show.hides(b.0)) {
            match self.hidden.iter_mut().find(|h| h.0 == *pad && h.2 == before) {
                Some(h) => h.2 = now,
                None => self.hidden.push((*pad, now, now)),
            }
        }
        for (pad, b) in begun {
            let key = (pad, b.from.to_bits());
            if self.spans.insert(key, b).is_none() && b.from < before - 0.15 {
                self.late.insert(key, now);
            }
        }
        if now < origin {
            return;
        }
        let mut seen: Vec<(What, f32, f32)> = Vec::new();
        for link in d.dials.iter().flat_map(|k| &k.links) {
            let what = (link.pad, link.what);
            let Some(rest) = d.rests(link).filter(|_| seen.iter().all(|s| s.0 != what)) else {
                continue;
            };
            let at = d.turned(turns, link.pad, link.what).unwrap_or(rest);
            seen.push((what, rest, at));
        }
        // The black button takes light away on top of the knobs.
        let stage = (None, Target::Opacity);
        match seen.iter_mut().find(|s| s.0 == stage) {
            Some(s) => s.2 *= light,
            None => seen.push((stage, 1.0, light)),
        }
        for (what, rest, at) in seen {
            match self.moves.get_mut(&what) {
                Some(m) => m.look(now, at),
                None if (at - rest).abs() > 1e-4 => {
                    // Already turned when the set begins, or turned since.
                    let mut points = Vec::new();
                    if before > origin {
                        points.push((before, rest));
                    }
                    points.push((now, at));
                    self.moves.insert(what, Moves { points, last: (now, at) });
                }
                None => {}
            }
        }
    }

    /// The film of the set: the drawing with its clips and its lines, and its length
    /// in seconds. `round` is the loop of the stage in seconds of a layer and in
    /// beats, `tempo` that of the film. `None` when nothing was played.
    pub fn film(self, d: &Drawing, round: (f32, f64), tempo: f32) -> Option<(Drawing, f32)> {
        let origin = self.origin?;
        let end = ((self.beat - origin - 0.05) / BAR).ceil().max(1.0) * BAR;
        let second = |beats: f64| (beats * 60.0 / f64::from(tempo)) as f32;
        let lasts = |t: Transition| Transition { seconds: second(f64::from(t.seconds)), ..t };
        let mut film = d.clone();
        let mut spans: Vec<(Pad, Begun)> = self.spans.into_iter().map(|(k, b)| (k.0, b)).collect();
        spans.sort_by(|a, b| a.1.from.total_cmp(&b.1.from));
        let mut some = false;
        for pad in d.pads() {
            let times = d.times_of(pad, round.0);
            let mut one = Layer::new("");
            one.clips = Some(Vec::new());
            for (_, b) in spans.iter().filter(|(p, _)| *p == pad) {
                let from = b.from - origin;
                let late = self.late.get(&(pad, b.from.to_bits()));
                let came = late.map_or(from, |l| l - origin);
                let leaves = b.to.map(|(to, by)| {
                    let long = if by.way == Default::default() { 0.0 } else { by.seconds };
                    (to - origin + f64::from(long), by)
                });
                let (to, leave) = leaves.unwrap_or((end, Transition::default()));
                // Over the end of the film, it is cut.
                let leave = if to > end { Transition::default() } else { leave };
                let enter = if from < 0.0 { Transition::default() } else { b.enter };
                let clip = Clip {
                    enter: lasts(enter),
                    leave: lasts(leave),
                    round: Some(Round {
                        zero: second(from),
                        takes: second(round.1 * f64::from(times)),
                        length: round.0 * times as f32,
                        beats: round.1 as f32 * times as f32,
                        times,
                    }),
                    ..Clip::new(second(came.max(0.0)), second(to.min(end)))
                };
                if clip.length() >= crate::timeline::SHORTEST {
                    one.put_clip(clip, second(end));
                    some = true;
                }
            }
            for (_, a, b) in self.hidden.iter().filter(|h| h.0 == pad) {
                one.cut_out(second(a - origin), second(b - origin));
            }
            for i in d.layers_of(pad) {
                let layer = &mut film.layers[i];
                layer.inner = layer.loop_lanes().to_vec();
                layer.lanes.clear();
                layer.clips.clone_from(&one.clips);
            }
        }
        if !some {
            return None;
        }
        film.lanes.clear();
        for ((pad, what), m) in self.moves {
            let points = m.points.iter().map(|(b, v)| (second(b - origin), *v)).collect();
            let mut points = simplify(points, CLOSE);
            if pad.is_some() && what == Target::Y {
                // Up on a line is up on the sheet, which the knobs of the stage count
                // from the top.
                points.iter_mut().for_each(|p| p.1 = 1.0 - p.1);
            }
            let Some(pad) = pad else {
                film.lanes.push(Lane { target: what, points });
                continue;
            };
            // The opacity of a group is on top of those of its layers.
            let whole = match pad {
                Pad::Group(id) => d.group(id).map_or(1.0, |g| g.opacity.max(0.01)),
                Pad::Layer(_) => 1.0,
            };
            for i in d.layers_of(pad) {
                let mut points = points.clone();
                if let (Target::Opacity, Pad::Group(_)) = (what, pad) {
                    let by = d.layers[i].opacity / whole;
                    points.iter_mut().for_each(|p| p.1 = (p.1 * by).min(1.0));
                }
                film.layers[i].lanes.push(Lane { target: what, points });
            }
        }
        Some((film, second(end)))
    }
}

impl Moves {
    fn look(&mut self, now: f64, at: f32) {
        let last = std::mem::replace(&mut self.last, (now, at));
        let Some(&(then, was)) = self.points.last() else { return };
        // The hand that beats time can set the clock back a little.
        if now <= then || (at - was).abs() < 1e-4 {
            return;
        }
        if now - then < OFTEN {
            self.last = last;
            return;
        }
        // It stayed there until now.
        if last.0 - then > STILL {
            self.points.push((last.0, was));
        }
        self.points.push((now, at));
    }
}

/// Leaves out the points that are on the way between two others, or nearly.
fn simplify(points: Vec<(f32, f32)>, close: f32) -> Vec<(f32, f32)> {
    let mut keeps = vec![false; points.len()];
    let mut todo = vec![(0, points.len().saturating_sub(1))];
    while let Some((a, b)) = todo.pop() {
        let (Some(from), Some(to)) = (points.get(a), points.get(b)) else {
            continue;
        };
        (keeps[a], keeps[b]) = (true, true);
        let away = |p: &(f32, f32)| {
            let share = (p.0 - from.0) / (to.0 - from.0).max(1e-6);
            (p.1 - from.1 - (to.1 - from.1) * share).abs()
        };
        let between = (a + 1..b).map(|i| (i, away(&points[i])));
        let far = between.max_by(|x, y| x.1.total_cmp(&y.1)).filter(|f| f.1 > close);
        if let Some((i, _)) = far {
            todo.extend([(a, i), (i, b)]);
        }
    }
    points.into_iter().zip(keeps).filter_map(|(p, k)| k.then_some(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dial::{DIALS, Link};
    use crate::timeline::Way;

    const NONE: Turns = [None; DIALS];

    struct Desk {
        d: Drawing,
        show: Show,
        rec: Option<Recorder>,
        turns: Turns,
        light: f32,
    }

    impl Desk {
        /// At 60, a second is a beat.
        fn new() -> Self {
            let mut d = Drawing::with_seed(1);
            d.layers = vec![Layer::new("A"), Layer::new("B")];
            d.number_layers();
            let mut show = Show::new(60.0);
            show.advance(1.3);
            Self { d, show, rec: None, turns: NONE, light: 1.0 }
        }

        fn pad(&self, i: u32) -> Pad {
            Pad::Layer(i)
        }

        fn wait(&mut self, beats: f64) {
            for _ in 0..(beats * 50.0).round() as usize {
                self.show.advance(0.02);
                if let Some(rec) = &mut self.rec {
                    rec.watch(&self.show, &self.d, &self.turns, self.light);
                }
            }
        }

        fn film(&mut self) -> Option<(Drawing, f32)> {
            // Two seconds for a beat in the film.
            self.rec.take().unwrap().film(&self.d, (8.0, 16.0), 30.0)
        }
    }

    #[test]
    fn a_set_begins_with_its_first_pad_and_ends_on_a_bar() {
        let mut k = Desk::new();
        k.rec = Some(Recorder::new(&k.show));
        k.wait(6.0);
        assert_eq!(k.rec.as_ref().unwrap().beats(), None, "nothing plays yet");
        k.show.press(k.pad(1));
        k.wait(5.0);
        k.show.press(k.pad(2));
        k.wait(6.0);
        k.show.press(k.pad(1));
        k.wait(5.0);
        // From 8 on: A from 0 to 12, then its fade of one beat, B from 8 on.
        let (film, length) = k.film().unwrap();
        assert_eq!(length, 32.0);
        let a = &film.layers[0].clips.as_ref().unwrap()[..];
        let b = &film.layers[1].clips.as_ref().unwrap()[..];
        assert_eq!((a.len(), a[0].from, a[0].to), (1, 0.0, 26.0));
        assert_eq!((a[0].enter.way, a[0].leave.way), (Way::Fade, Way::Fade));
        assert!((a[0].leave.seconds - 2.0).abs() < 1e-4);
        assert_eq!((b.len(), b[0].from, b[0].to), (1, 16.0, 32.0));
        assert_eq!(
            b[0].round,
            Some(Round { zero: 16.0, takes: 32.0, length: 8.0, beats: 16.0, times: 1 })
        );
        assert_eq!(film.round(), a[0].round);
    }

    #[test]
    fn the_film_is_what_was_on_stage() {
        let mut k = Desk::new();
        k.d.dials[0].links.push(Link::new(Some(k.pad(1)), Target::Size));
        k.d.dials[0].links.push(Link::new(Some(k.pad(1)), Target::Opacity));
        k.show.press(k.pad(1));
        k.wait(5.0);
        // It plays already: the set begins on the next bar, at 8.
        k.rec = Some(Recorder::new(&k.show));
        let (mut poses, mut n) = (Vec::new(), 0.0_f32);
        k.wait(2.0);
        while k.show.beat() < 23.9 {
            n += 1.0;
            k.turns[0] = Some(0.5 + 0.4 * (n * 0.05).sin());
            if n == 90.0 {
                k.show.press(k.pad(1));
            }
            k.wait(0.06);
            let held = k.d.held(&k.turns, k.pad(1), 1.0);
            let seen = k.show.pose(k.pad(1)).map(|(p, since)| {
                (p.opacity * held.opacity, held.size, (since / 16.0).fract() as f32)
            });
            poses.push((k.show.beat() - 8.0, seen));
        }
        let (film, length) = k.film().unwrap();
        assert_eq!(length, 32.0);
        let layer = &film.layers[0];
        assert!(layer.lanes.iter().all(|l| l.points.len() < 90), "only what counts is kept");
        for (beat, seen) in poses.into_iter().filter(|p| p.0 > 0.3) {
            let now = beat as f32 * 2.0;
            let pose = layer.pose(now);
            let Some((opacity, size, share)) = seen else {
                assert!(pose.is_none_or(|p| p.opacity < 0.05), "at {beat}");
                continue;
            };
            let pose = pose.unwrap();
            assert!((pose.opacity - opacity).abs() < 0.04, "{} {opacity} at {beat}", pose.opacity);
            assert!((pose.size / size - 1.0).abs() < 0.08, "{} {size} at {beat}", pose.size);
            let film = crate::Clock { now, length };
            assert!((layer.clock(film).share() - share).abs() < 1e-3);
        }
    }

    #[test]
    fn black_and_a_former_arrangement() {
        let mut k = Desk::new();
        k.d.layers[1].clips = Some(vec![Clip::new(0.0, 1.0)]);
        k.show.quantum = 0.0;
        k.rec = Some(Recorder::new(&k.show));
        k.show.press(k.pad(1));
        k.wait(1.0);
        k.light = 0.0;
        k.wait(1.0);
        k.light = 1.0;
        k.wait(0.5);
        let (film, _) = k.film().unwrap();
        // It began at 1.3: the bar before it is the first.
        assert!((film.layers[0].clips.as_ref().unwrap()[0].from - 2.6).abs() < 1e-3);
        assert_eq!(film.layers[1].clips, Some(Vec::new()), "what was not played is not there");
        let light = |beat: f32| film.light_at(beat * 2.0);
        assert_eq!((light(2.0), light(2.8), light(3.7)), (1.0, 0.0, 1.0));
        assert!(film.is_timed());
    }

    #[test]
    fn lines_inside_a_loop_stay_in_it() {
        let mut k = Desk::new();
        let lane = |target, a, b| Lane { target, points: vec![(0.0, a), (8.0, b)] };
        k.d.layers[0].lanes = vec![lane(Target::Size, 0.2, 0.8), lane(Target::Opacity, 0.0, 1.0)];
        let loops = k.d.only(k.pad(1));
        k.rec = Some(Recorder::new(&k.show));
        k.show.by.way = Way::Cut;
        k.show.press(k.pad(1));
        k.wait(24.0);
        let (film, _) = k.film().unwrap();
        let layer = &film.layers[0];
        // A second of the loop takes four in the film, and the round 32.
        for (now, own) in [(4.0, 1.0), (12.0, 3.0), (36.0, 1.0)] {
            let stage = loops.layers[0].pose(own).unwrap();
            assert!((layer.inner_pose(now).unwrap().size - stage.size).abs() < 1e-3);
            assert!((layer.pose(now).unwrap().opacity - stage.opacity).abs() < 1e-3);
            assert_eq!(layer.pose(now).unwrap().size, 1.0);
        }
        assert!(film.only(k.pad(1)).is_same(&loops), "it can be played again as it was");
    }

    #[test]
    fn what_a_solo_hides_is_cut_out() {
        let mut k = Desk::new();
        k.rec = Some(Recorder::new(&k.show));
        k.show.press(k.pad(1));
        k.wait(6.7);
        k.show.toggle_solo(k.pad(2), false);
        k.wait(2.0);
        k.show.toggle_solo(k.pad(2), false);
        k.wait(3.0);
        let (film, _) = k.film().unwrap();
        let times = |i: usize| -> Vec<(f32, f32)> {
            let clips = film.layers[i].clips.iter().flatten();
            clips.map(|c| (c.from, c.to)).collect()
        };
        let near = |a: &[(f32, f32)], b: &[(f32, f32)]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1)
        };
        // At 60, from beat 4 on, and two seconds for a beat.
        assert!(near(&times(0), &[(0.0, 8.0), (12.0, 24.0)]), "{:?}", times(0));
        assert!(near(&times(1), &[(8.0, 12.0)]) && times(1)[0].0 > 7.9, "{:?}", times(1));
        let clips = film.layers[0].clips.as_ref().unwrap();
        assert_eq!(clips[0].round, clips[1].round, "it goes on in time");
    }

    #[test]
    fn nothing_played_is_no_film() {
        let mut k = Desk::new();
        k.rec = Some(Recorder::new(&k.show));
        k.wait(9.0);
        assert!(k.film().is_none());
    }
}
