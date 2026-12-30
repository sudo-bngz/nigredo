//! The eight knobs of the live view, and what each of them moves.
//!
//! Until it is touched, a knob changes nothing: the drawing is played as it is. What
//! it does then is only for the show, and the drawing stays as it was.

use serde::{Deserialize, Serialize};

use crate::drawing::Drawing;
use crate::effect::Effect;
use crate::listen::Heard;
use crate::live::Pad;
use crate::patch::Curve;
use crate::timeline::{Pose, Target};
use crate::track::Part;

pub const DIALS: usize = 8;
/// How many things one knob can move.
pub const LINKS: usize = 6;

/// Something that a knob moves, and between which positions.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The pad, or `None` for the whole stage, whose opacity is its light.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<Pad>,
    pub what: Target,
    /// Where it is when the knob is all the way down, and all the way up. The first
    /// can be the higher.
    pub from: f32,
    pub to: f32,
}

impl Link {
    /// Over what is of use on stage: half a turn each way, and not two whole ones.
    pub fn new(pad: Option<Pad>, what: Target) -> Self {
        let (from, to) = match what {
            Target::X | Target::Y | Target::Turn => (0.25, 0.75),
            Target::Size => (0.2, 0.8),
            _ => (0.0, 1.0),
        };
        Self { pad, what, from, to }
    }

    /// The position of what it moves, for one of the knob.
    pub fn at(&self, dial: f32) -> f32 {
        self.from + (self.to - self.from) * dial.clamp(0.0, 1.0)
    }

    /// The position of the knob that gives this one.
    pub fn back(&self, position: f32) -> f32 {
        let span = self.to - self.from;
        if span.abs() < 1e-4 { 0.0 } else { ((position - self.from) / span).clamp(0.0, 1.0) }
    }

    /// Whether a knob can move this at all. The inside of a patch is drawn too long
    /// before.
    fn exists(&self) -> bool {
        let known = match (self.pad, self.what) {
            (_, Target::Knob { .. }) => false,
            (None, t) => matches!(t, Target::Opacity | Target::Effect { .. }),
            (Some(_), t) => Target::OWN.contains(&t),
        };
        known && self.what.exists()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dial {
    #[serde(default)]
    pub links: Vec<Link>,
    /// The sound that turns it, on top of the hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<Follow>,
}

/// A part of what is heard turns a knob.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    pub part: Part,
    /// How far the loudest takes it from where the hand has put it, from -1 to 1.
    pub reach: f32,
}

impl Follow {
    /// Goes where there is room from a position. In the middle, as a size or a place
    /// is, less is enough.
    pub fn new(part: Part, from: f32) -> Self {
        let reach = match from {
            f if f > 0.75 => -0.5,
            f if f > 0.25 => 0.25,
            _ => 0.5,
        };
        Self { part, reach }
    }
}

/// Makes what a file says safe.
pub fn repaired(dials: Vec<Dial>) -> [Dial; DIALS] {
    let mut out: [Dial; DIALS] = Default::default();
    for (dial, mut said) in out.iter_mut().zip(dials) {
        said.links.retain(|l| l.exists() && l.from.is_finite() && l.to.is_finite());
        said.links.truncate(LINKS);
        said.follows = said.follows.filter(|f| f.reach.is_finite());
        if let Some(f) = &mut said.follows {
            f.reach = f.reach.clamp(-1.0, 1.0);
        }
        for l in &mut said.links {
            (l.from, l.to) = (l.from.clamp(0.0, 1.0), l.to.clamp(0.0, 1.0));
        }
        *dial = said;
    }
    out
}

/// Where the knobs are, those that were touched.
pub type Turns = [Option<f32>; DIALS];

impl Drawing {
    /// Where the drawing itself has what a link moves. `None` when it is gone.
    pub fn rests(&self, link: &Link) -> Option<f32> {
        match (link.pad, link.what) {
            (None, Target::Opacity) => Some(1.0),
            (None, Target::Effect { id, filter, knob }) => {
                let e = self.effects.iter().find(|e| (e.id, e.filter) == (id, filter))?;
                e.knobs.get(usize::from(knob)).copied()
            }
            (None, _) => None,
            (Some(pad), what) => {
                let first = *self.layers_of(pad).first()?;
                Some(match (what, pad) {
                    (Target::Opacity, Pad::Layer(_)) => self.layers[first].opacity,
                    (Target::Opacity, Pad::Group(id)) => self.group(id)?.opacity,
                    _ => what.knob().position(what.knob().rest),
                })
            }
        }
    }

    /// Where a knob that nobody touched points: at what the drawing has.
    pub fn rest_of(&self, dial: usize) -> Option<f32> {
        let links = &self.dials.get(dial)?.links;
        links.iter().find_map(|l| Some(l.back(self.rests(l)?)))
    }

    /// Where the knobs are once the sound has turned those that follow it.
    pub fn followed(&self, turns: &Turns, heard: &Heard) -> Turns {
        std::array::from_fn(|i| {
            let moved = || {
                let f = self.dials[i].follows?;
                let from = turns[i].or(self.rest_of(i))?;
                Some((from + f.reach * heard[f.part as usize]).clamp(0.0, 1.0))
            };
            moved().or(turns[i])
        })
    }

    /// The position that the knobs give to something. The last of them wins.
    pub(crate) fn turned(&self, turns: &Turns, pad: Option<Pad>, what: Target) -> Option<f32> {
        let all = self.dials.iter().zip(turns).rev();
        all.filter_map(|(dial, at)| Some((dial, (*at)?))).find_map(|(dial, at)| {
            let link = dial.links.iter().find(|l| (l.pad, l.what) == (pad, what))?;
            Some(link.at(at))
        })
    }

    /// How the knobs lay a pad on the sheet, on top of its opacity in the drawing.
    pub fn held(&self, turns: &Turns, pad: Pad, opacity: f32) -> Pose {
        let value = |t: Target| self.turned(turns, Some(pad), t).map(|p| t.knob().value(p));
        let share = |t: Target| value(t).unwrap_or(0.0) / 100.0;
        Pose {
            shift: (share(Target::X), share(Target::Y)),
            size: value(Target::Size).unwrap_or(1.0),
            turn: value(Target::Turn).unwrap_or(0.0),
            ..Pose::resting(value(Target::Opacity).map_or(opacity, |v| v / 100.0))
        }
    }

    /// How bright the knobs make the stage.
    pub fn light(&self, turns: &Turns) -> f32 {
        self.turned(turns, None, Target::Opacity).unwrap_or(1.0)
    }

    /// The effects of the whole sheet, as the knobs turn them.
    pub fn played(&self, turns: &Turns) -> Vec<Effect> {
        let mut effects = self.effects.clone();
        for e in &mut effects {
            for (i, old) in e.knobs.iter_mut().enumerate() {
                let what = Target::Effect { id: e.id, filter: e.filter, knob: i as u8 };
                if let Some(position) = self.turned(turns, None, what) {
                    let knob = what.knob();
                    let whole = matches!(knob.curve, Curve::Whole);
                    *old = if whole { knob.position(knob.value(position)) } else { position };
                }
            }
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{Filter, number};

    const NONE: Turns = [None; DIALS];

    fn drawing() -> (Drawing, Pad) {
        let mut d = Drawing::with_seed(1);
        d.number_layers();
        d.layers[0].opacity = 0.5;
        d.effects.push(number(&[], Effect::new(Filter::Blur)));
        let pad = d.pads()[0];
        (d, pad)
    }

    #[test]
    fn a_knob_that_nobody_touched_changes_nothing() {
        let (mut d, pad) = drawing();
        d.dials[0].links.push(Link::new(Some(pad), Target::Size));
        d.dials[1].links.push(Link::new(Some(pad), Target::Opacity));
        assert_eq!(d.held(&NONE, pad, 0.5), Pose::resting(0.5));
        assert_eq!(d.played(&NONE), d.effects);
        // It points at what is there: a size of 1 is in the middle of its way.
        assert!((d.rest_of(0).unwrap() - 0.5).abs() < 1e-3);
        assert!((d.rest_of(1).unwrap() - 0.5).abs() < 1e-3);
        assert_eq!(d.rest_of(2), None);
    }

    #[test]
    fn one_knob_moves_several_things_each_in_its_range() {
        let (mut d, pad) = drawing();
        let e = d.effects[0].clone();
        let blur = Target::Effect { id: e.id, filter: e.filter, knob: 0 };
        d.dials[3].links = vec![
            Link { from: 1.0, to: 0.0, ..Link::new(Some(pad), Target::Opacity) },
            Link { from: 0.5, ..Link::new(Some(pad), Target::X) },
            Link { from: 0.2, to: 0.4, ..Link::new(None, blur) },
        ];
        let mut turns = NONE;
        turns[3] = Some(1.0);
        let pose = d.held(&turns, pad, 0.5);
        // Three quarters of the way from one side to the other is half a sheet.
        assert_eq!((pose.opacity, pose.shift), (0.0, (0.5, 0.0)));
        assert!((d.played(&turns)[0].knobs[0] - 0.4).abs() < 1e-6);
        assert!((d.effects[0].knobs[0] - e.knobs[0]).abs() < 1e-6);
        turns[3] = Some(0.0);
        assert_eq!(d.held(&turns, pad, 0.5).opacity, 1.0);
    }

    #[test]
    fn the_sound_turns_a_knob_from_where_the_hand_left_it() {
        let (mut d, pad) = drawing();
        d.dials[1].links.push(Link::new(Some(pad), Target::Opacity));
        d.dials[1].follows = Some(Follow { part: Part::Kick, reach: 0.4 });
        let heard = |kick: f32| {
            let mut heard = Heard::default();
            heard[Part::Kick as usize] = kick;
            heard
        };
        let mut turns = NONE;
        // The drawing has it at a half.
        let at = |turns: &Turns, kick| d.followed(turns, &heard(kick))[1].unwrap();
        assert!((at(&turns, 0.0) - 0.5).abs() < 1e-3);
        assert!((at(&turns, 1.0) - 0.9).abs() < 1e-3);
        turns[1] = Some(0.8);
        assert_eq!(at(&turns, 1.0), 1.0);
        // The others are left where they are, and so is one that moves nothing.
        turns[0] = Some(0.3);
        assert_eq!(d.followed(&turns, &heard(1.0))[0], Some(0.3));
        d.dials[1].links.clear();
        turns[1] = None;
        assert_eq!(d.followed(&turns, &heard(1.0))[1], None);
    }

    #[test]
    fn what_is_gone_is_left_alone() {
        let (mut d, pad) = drawing();
        d.dials[0].links.push(Link::new(Some(Pad::Layer(99)), Target::X));
        assert_eq!(d.rest_of(0), None);
        d.dials[0].links.push(Link::new(Some(pad), Target::Turn));
        assert!(d.rest_of(0).is_some());
    }

    #[test]
    fn a_file_cannot_ask_for_what_no_knob_moves() {
        let (_, pad) = drawing();
        let wild = Follow { part: Part::Bass, reach: 40.0 };
        let bad = [
            Link::new(None, Target::X),
            Link { from: f32::NAN, ..Link::new(Some(pad), Target::X) },
            Link { to: 9.0, ..Link::new(Some(pad), Target::Opacity) },
        ];
        let dials = repaired(vec![Dial { links: bad.to_vec(), follows: Some(wild) }; 12]);
        assert_eq!(dials.len(), DIALS);
        assert_eq!(dials[0].follows, Some(Follow { reach: 1.0, ..wild }));
        assert_eq!(dials[0].links, vec![Link::new(Some(pad), Target::Opacity)]);
    }
}
