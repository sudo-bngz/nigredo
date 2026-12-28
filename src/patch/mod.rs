//! A modular system for ink.
//!
//! Three signals run through the cables. A *gesture* is the trail of the hand.
//! *Ink* is a list of shapes. A *control* is a number that can be asked for at
//! any moment of the gesture, and turns knobs, as a control voltage would.
//!
//! A patch computes nothing by itself: [`play`] runs a gesture through it.

mod play;
mod presets;
mod spec;
mod toolbar;

use serde::{Deserialize, Serialize};

pub use play::{Env, play, read_control};
pub use presets::{Family, PRESETS, Preset};
pub use spec::{Curve, Group, Knob, Port, Signal, Spec, Switch};

/// Every module there is. The names are those of the files, so they stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Hand,
    Shape,
    Speed,
    Ink,
    Blot,
    Shard,
    Type,
    Web,
    Roots,
    Bristle,
    Mic,
    Brush,
    Line,
    Rectangle,
    Ellipse,
    Fill,
    Mirror,
    Kaleidoscope,
    Echo,
    Displace,
    Glitch,
    Gradient,
    Switcher,
    Colour,
    Move,
    Vca,
    Mixer,
    Lfo,
    Sequencer,
    Chance,
    Terrain,
    Envelope,
    Sound,
    Track,
    Combine,
    Sheet,
}

/// Names a module for as long as it is in the patch.
pub type Id = u32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Module {
    pub id: Id,
    pub kind: Kind,
    /// Positions from 0 to 1, in the order of [`Spec::knobs`].
    pub knobs: Vec<f32>,
    /// In the order of [`Spec::switches`].
    pub switches: Vec<u8>,
    /// Lets ink through untouched, and gives neither ink nor control.
    #[serde(default)]
    pub off: bool,
}

impl Module {
    pub fn new(id: Id, kind: Kind) -> Self {
        let spec = kind.spec();
        Self {
            id,
            kind,
            knobs: spec.knobs.iter().map(|k| k.position(k.rest)).collect(),
            switches: spec.switches.iter().map(|s| s.rest).collect(),
            off: false,
        }
    }
}

/// Where a cable can go in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Input {
    /// One of [`Spec::inputs`].
    Port(u8),
    /// The control jack of a knob.
    Knob(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cable {
    pub from: (Id, u8),
    pub to: (Id, Input),
    /// How much a control turns its knob, from -1 to 1 for the full range.
    pub amount: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    /// In the order they stand in the rack.
    pub modules: Vec<Module>,
    pub cables: Vec<Cable>,
}

impl Patch {
    pub fn module(&self, id: Id) -> Option<&Module> {
        self.modules.iter().find(|m| m.id == id)
    }

    pub fn module_mut(&mut self, id: Id) -> Option<&mut Module> {
        self.modules.iter_mut().find(|m| m.id == id)
    }

    /// Whether a module of this kind is in the rack and switched on.
    pub fn uses(&self, kind: Kind) -> bool {
        self.modules.iter().any(|m| m.kind == kind && !m.off)
    }

    /// Whether anything in it changes as the film runs.
    pub fn moves(&self) -> bool {
        self.modules.iter().any(|m| {
            let knobs = m.kind.spec().knobs.iter().zip(&m.knobs);
            let flows = knobs.filter(|(k, _)| k.is_flow()).any(|(k, p)| k.value(*p).abs() >= 0.005);
            let waits = m.kind == Kind::Envelope && m.switches.first() == Some(&0);
            // Music always moves.
            let flows = flows || m.kind == Kind::Track;
            flows && !waits && !m.off && self.cables.iter().any(|c| c.from.0 == m.id)
        })
    }

    pub fn find(&self, kind: Kind) -> Option<Id> {
        self.modules.iter().find(|m| m.kind == kind).map(|m| m.id)
    }

    pub fn cable_to(&self, to: (Id, Input)) -> Option<&Cable> {
        self.cables.iter().find(|c| c.to == to)
    }

    /// What comes out of this jack, or `None` if there is no such jack.
    pub fn signal_from(&self, (id, out): (Id, u8)) -> Option<Signal> {
        Some(self.module(id)?.kind.spec().outputs.get(usize::from(out))?.signal)
    }

    /// What this jack takes, or `None` if there is no such jack.
    pub fn signal_to(&self, (id, input): (Id, Input)) -> Option<Signal> {
        let spec = self.module(id)?.kind.spec();
        match input {
            Input::Port(i) => Some(spec.inputs.get(usize::from(i))?.signal),
            Input::Knob(i) => {
                spec.knobs.get(usize::from(i)).filter(|k| k.jack).map(|_| Signal::Control)
            }
        }
    }

    /// Whether `id` gets anything from `source`, directly or not.
    fn depends_on(&self, id: Id, source: Id) -> bool {
        // Patches have no loops, so this ends.
        id == source
            || self
                .cables
                .iter()
                .filter(|c| c.to.0 == id)
                .any(|c| self.depends_on(c.from.0, source))
    }

    /// Whether a cable may be plugged: the same signal at both ends, no loop.
    pub fn accepts(&self, from: (Id, u8), to: (Id, Input)) -> bool {
        self.signal_from(from).is_some()
            && self.signal_from(from) == self.signal_to(to)
            && !self.depends_on(from.0, to.0)
    }

    /// Plugs a cable, in place of the one that was in the input.
    pub fn connect(&mut self, from: (Id, u8), to: (Id, Input), amount: f32) -> bool {
        if !self.accepts(from, to) {
            return false;
        }
        self.unplug(to);
        self.cables.push(Cable { from, to, amount });
        true
    }

    pub fn unplug(&mut self, to: (Id, Input)) -> Option<Cable> {
        let at = self.cables.iter().position(|c| c.to == to)?;
        Some(self.cables.remove(at))
    }

    /// Adds a module without any cable, before the sheet.
    pub fn add(&mut self, kind: Kind) -> Id {
        let id = self.modules.iter().map(|m| m.id).max().map_or(0, |id| id + 1);
        let end = self.modules.iter().position(|m| m.kind == Kind::Sheet);
        self.modules.insert(end.unwrap_or(self.modules.len()), Module::new(id, kind));
        id
    }

    /// Adds a module and plugs it where it most likely belongs.
    pub fn insert(&mut self, kind: Kind) -> Id {
        let id = self.add(kind);
        let spec = kind.spec();
        let takes = |signal| spec.inputs.first().is_some_and(|p| p.signal == signal);
        let gives_ink = spec.outputs.first().is_some_and(|p| p.signal == Signal::Ink);
        let Some(sheet) = self.find(Kind::Sheet) else {
            return id;
        };
        let last = (sheet, Input::Port(0));
        if takes(Signal::Gesture) {
            if let Some(hand) = self.find(Kind::Hand) {
                self.connect((hand, 0), (id, Input::Port(0)), 1.0);
            }
            // Into the sheet if it is free, or beside the others in a mixer.
            if self.cable_to(last).is_none() {
                self.connect((id, 0), last, 1.0);
            } else if let Some(free) = self.free_channel() {
                self.connect((id, 0), free, 1.0);
            } else {
                let mixer = self.add(Kind::Mixer);
                // Mixed where the first tool comes out, before the affects.
                let first = self.modules.iter().find(|m| {
                    m.id != id
                        && m.kind.spec().group == Group::Create
                        && self.cables.iter().any(|c| c.from.0 == m.id)
                });
                let first = first.map(|m| m.id);
                let split = self.cables.iter().find(|c| Some(c.from.0) == first).copied();
                if let Some(split) = split {
                    self.connect(split.from, (mixer, Input::Port(0)), 1.0);
                    self.connect((mixer, 0), split.to, 1.0);
                }
                self.connect((id, 0), (mixer, Input::Port(1)), 1.0);
                if let Some(first) = first {
                    self.stand_after(id, first);
                }
                self.stand_after(mixer, id);
            }
        } else if takes(Signal::Ink) && gives_ink {
            // At the end of the chain, just before the sheet.
            if let Some(cable) = self.unplug(last) {
                self.connect(cable.from, (id, Input::Port(0)), 1.0);
            }
            self.connect((id, 0), last, 1.0);
        }
        id
    }

    fn free_channel(&self) -> Option<(Id, Input)> {
        let mixer = self.find(Kind::Mixer)?;
        (0..Kind::Mixer.spec().inputs.len() as u8)
            .map(|i| (mixer, Input::Port(i)))
            .find(|&to| self.cable_to(to).is_none())
    }

    fn stand_after(&mut self, id: Id, other: Id) {
        let Some(from) = self.modules.iter().position(|m| m.id == id) else {
            return;
        };
        let module = self.modules.remove(from);
        let at = self.modules.iter().position(|m| m.id == other).map_or(from, |i| i + 1);
        self.modules.insert(at, module);
    }

    /// Takes a module out. Ink that went through it goes on without it.
    pub fn remove(&mut self, id: Id) {
        let through = self.cable_to((id, Input::Port(0))).copied();
        let after: Vec<Cable> = self.cables.iter().filter(|c| c.from == (id, 0)).copied().collect();
        self.cables.retain(|c| c.from.0 != id && c.to.0 != id);
        self.modules.retain(|m| m.id != id);
        if let Some(through) = through {
            for cable in after {
                self.connect(through.from, cable.to, cable.amount);
            }
        }
    }

    /// The same patch without the modules of this kind.
    pub fn without(&self, kind: Kind) -> Self {
        let mut patch = self.clone();
        patch.modules.iter_mut().filter(|m| m.kind == kind).for_each(|m| m.off = true);
        patch
    }

    /// Makes a patch from a file safe to play: whatever does not fit is left
    /// out, and what is missing takes its usual value.
    pub fn repaired(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.modules.retain(|m| seen.insert(m.id));
        for m in &mut self.modules {
            let usual = Module::new(m.id, m.kind);
            let good = |v: &f32| v.is_finite();
            m.knobs = (0..usual.knobs.len())
                .map(|i| m.knobs.get(i).copied().filter(good).unwrap_or(usual.knobs[i]))
                .map(|v| v.clamp(0.0, 1.0))
                .collect();
            let spec = m.kind.spec();
            m.switches = (0..usual.switches.len())
                .map(|i| {
                    let kept = m.switches.get(i).copied();
                    kept.filter(|&v| usize::from(v) < spec.switches[i].options.len())
                        .unwrap_or(usual.switches[i])
                })
                .collect();
        }
        for kind in [Kind::Hand, Kind::Sheet] {
            if self.find(kind).is_none() {
                self.add(kind);
            }
        }
        for cable in std::mem::take(&mut self.cables) {
            let amount = if cable.amount.is_finite() { cable.amount.clamp(-1.0, 1.0) } else { 0.0 };
            self.connect(cable.from, cable.to, amount);
        }
        self
    }

    pub fn to_file(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_file(text: &str) -> Result<Self, String> {
        serde_json::from_str::<Self>(text).map(Self::repaired).map_err(|e| e.to_string())
    }
}
