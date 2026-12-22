//! Patches to start from, and the one that the toolbar makes.

use super::{Id, Input, Kind, Patch};
use crate::mark::{Mirror, Settings, Tool};

impl Tool {
    pub fn kind(self) -> Kind {
        match self {
            Self::Shape => Kind::Shape,
            Self::Speed => Kind::Speed,
            Self::Ink => Kind::Ink,
            Self::Blot => Kind::Blot,
            Self::Shard => Kind::Shard,
            Self::Type => Kind::Type,
            Self::Web => Kind::Web,
            Self::Roots => Kind::Roots,
            Self::Bristle => Kind::Bristle,
            Self::Mic => Kind::Mic,
        }
    }
}

impl Patch {
    /// A knob by its name, set to a value. For patches written in the code.
    fn set(&mut self, id: Id, name: &str, value: f32) {
        if let Some(m) = self.module_mut(id) {
            let knobs = m.kind.spec().knobs;
            let i = knobs.iter().position(|k| k.name == name);
            debug_assert!(i.is_some(), "{:?} has no knob {name}", m.kind);
            if let Some(i) = i {
                m.knobs[i] = knobs[i].position(value);
            }
        }
    }

    fn turn(&mut self, id: Id, switch: usize, option: u8) {
        if let Some(m) = self.module_mut(id) {
            m.switches[switch] = option;
        }
    }

    /// Plugs a control into a knob by its name.
    fn wire(&mut self, from: Id, to: Id, name: &str, amount: f32) {
        let knob =
            self.module(to).and_then(|m| m.kind.spec().knobs.iter().position(|k| k.name == name));
        // The hand gives its gesture first, then its weight.
        let out = u8::from(self.module(from).is_some_and(|m| m.kind == Kind::Hand));
        let plugged =
            knob.is_some_and(|i| self.connect((from, out), (to, Input::Knob(i as u8)), amount));
        debug_assert!(plugged, "cannot turn {name}");
    }

    fn ends() -> Self {
        let mut p = Self::default();
        p.add(Kind::Hand);
        p.add(Kind::Sheet);
        p
    }

    /// What the toolbar does, as a patch.
    pub fn from_settings(s: &Settings) -> Self {
        let mut p = Self::ends();
        let tool = p.insert(s.tool.kind());
        p.module_mut(tool).expect("just added").knobs[0] =
            s.tool.kind().spec().knobs[0].position(s.size);
        p.set(tool, "Chaos", s.chaos);
        if !s.curved && matches!(s.tool, Tool::Shape | Tool::Speed | Tool::Mic) {
            p.turn(tool, 0, 1);
        }
        if s.sound > 0.0 {
            // Silence leaves what the sound does not decide, and the loudest
            // passages weigh two and a half times as much as none would.
            let sound = p.add(Kind::Sound);
            p.set(tool, "Weight", 1.0 - s.sound);
            p.wire(sound, tool, "Weight", 2.5 * s.sound / 3.0);
        }
        for (on, kind, amount) in [
            (s.bend > 0.0, Kind::Displace, s.bend),
            (s.glitch > 0.0, Kind::Glitch, s.glitch),
            (s.drift > 0.0, Kind::Switcher, s.drift),
            (s.fade > 0.0, Kind::Gradient, s.fade),
        ] {
            if on {
                let id = p.insert(kind);
                p.set(id, "Amount", amount);
            }
        }
        if s.mirror != Mirror::Off {
            let id = p.insert(Kind::Mirror);
            p.turn(
                id,
                0,
                match s.mirror {
                    Mirror::Off | Mirror::LeftRight => 0,
                    Mirror::TopBottom => 1,
                    Mirror::Both => 2,
                },
            );
        }
        if s.folds > 1 {
            let id = p.insert(Kind::Kaleidoscope);
            p.set(id, "Folds", s.folds as f32);
        }
        if s.echoes > 0 {
            let id = p.insert(Kind::Echo);
            p.set(id, "Copies", s.echoes as f32);
        }
        p
    }
}

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub make: fn() -> Patch,
}

const fn preset(name: &'static str, about: &'static str, make: fn() -> Patch) -> Preset {
    Preset { name, about, make }
}

/// The patches offered in the rack.
pub const PRESETS: [Preset; 9] = [
    preset("Breathing roots", "an LFO swells the roots", breathing),
    preset("Ticker", "a sequencer sets the type", ticker),
    preset("Barbed wire", "a square wave opens a VCA", wire),
    preset("Weather", "a terrain decides where it storms", weather),
    preset("Two hands", "ink and dust, mixed", two_hands),
    preset("Vortex", "a stroke turns as it goes", vortex),
    preset("Carousel", "press play: it turns for ever", carousel),
    preset("Jellyfish", "press play: it swims", jellyfish),
    preset("Fuse", "press play: a spark runs along", fuse),
];

fn breathing() -> Patch {
    let mut p = Patch::ends();
    let roots = p.insert(Kind::Roots);
    p.set(roots, "Size", 16.0);
    let lfo = p.add(Kind::Lfo);
    p.set(lfo, "Rate", 1.2);
    p.turn(lfo, 1, 2);
    p.wire(lfo, roots, "Size", 0.22);
    let colour = p.insert(Kind::Colour);
    p.wire(lfo, colour, "Hue", 0.14);
    let folds = p.insert(Kind::Kaleidoscope);
    p.set(folds, "Folds", 5.0);
    p
}

fn ticker() -> Patch {
    let mut p = Patch::ends();
    let letters = p.insert(Kind::Type);
    p.set(letters, "Chaos", 0.0);
    p.set(letters, "Size", 22.0);
    let steps = p.add(Kind::Sequencer);
    p.turn(steps, 1, 2);
    p.set(steps, "Rate", 14.0);
    p.wire(steps, letters, "Size", 0.2);
    let shift = p.insert(Kind::Move);
    p.wire(steps, shift, "Y", 0.08);
    p
}

fn wire() -> Patch {
    let mut p = Patch::ends();
    let shards = p.insert(Kind::Shard);
    p.set(shards, "Size", 18.0);
    let lfo = p.add(Kind::Lfo);
    p.turn(lfo, 0, 3);
    p.turn(lfo, 1, 2);
    p.set(lfo, "Rate", 3.0);
    let gate = p.insert(Kind::Vca);
    p.set(gate, "Level", 0.5);
    p.turn(gate, 0, 1);
    p.wire(lfo, gate, "Level", 0.5);
    let hand = p.find(Kind::Hand).expect("an end");
    let line = p.insert(Kind::Ink);
    p.set(line, "Width", 7.0);
    p.set(line, "Chaos", 0.1);
    p.wire(hand, line, "Weight", 0.3);
    p
}

fn weather() -> Patch {
    let mut p = Patch::ends();
    let brush = p.insert(Kind::Bristle);
    p.set(brush, "Width", 46.0);
    let terrain = p.add(Kind::Terrain);
    p.set(terrain, "Scale", 170.0);
    p.wire(terrain, brush, "Chaos", 0.6);
    let bend = p.insert(Kind::Displace);
    p.set(bend, "Amount", 0.3);
    p.wire(terrain, bend, "Amount", 0.5);
    p
}

fn two_hands() -> Patch {
    let mut p = Patch::ends();
    let line = p.insert(Kind::Ink);
    p.set(line, "Width", 30.0);
    p.set(line, "Chaos", 0.15);
    let dust = p.insert(Kind::Blot);
    p.set(dust, "Size", 9.0);
    p.set(dust, "Chaos", 1.0);
    let chance = p.add(Kind::Chance);
    p.wire(chance, dust, "Size", 0.25);
    let mirror = p.insert(Kind::Mirror);
    p.turn(mirror, 0, 0);
    p
}

fn vortex() -> Patch {
    let mut p = Patch::ends();
    let web = p.insert(Kind::Web);
    p.set(web, "Reach", 30.0);
    let folds = p.insert(Kind::Kaleidoscope);
    p.set(folds, "Folds", 3.0);
    let envelope = p.add(Kind::Envelope);
    p.set(envelope, "Attack", 1.5);
    p.set(envelope, "Decay", 2.0);
    p.wire(envelope, folds, "Turn", 0.5);
    let echo = p.insert(Kind::Echo);
    p.set(echo, "Turn", 12.0);
    p
}

fn carousel() -> Patch {
    let mut p = Patch::ends();
    let shards = p.insert(Kind::Shard);
    p.set(shards, "Size", 26.0);
    let folds = p.insert(Kind::Kaleidoscope);
    p.set(folds, "Folds", 8.0);
    // A saw over the full range of the knob is one turn.
    let saw = p.add(Kind::Lfo);
    p.turn(saw, 0, 2);
    p.turn(saw, 1, 3);
    p.set(saw, "Flow", 0.125);
    p.wire(saw, folds, "Turn", -0.5);
    let colour = p.insert(Kind::Colour);
    let hue = p.add(Kind::Lfo);
    p.turn(hue, 1, 2);
    p.set(hue, "Rate", 0.6);
    p.set(hue, "Flow", 0.25);
    p.wire(hue, colour, "Hue", 0.2);
    p
}

fn jellyfish() -> Patch {
    let mut p = Patch::ends();
    let roots = p.insert(Kind::Roots);
    p.set(roots, "Size", 13.0);
    p.set(roots, "Chaos", 0.15);
    let wave = p.add(Kind::Lfo);
    p.turn(wave, 1, 2);
    p.set(wave, "Rate", 0.8);
    p.set(wave, "Flow", 0.5);
    p.wire(wave, roots, "Size", 0.13);
    let colour = p.insert(Kind::Colour);
    p.set(colour, "Hue", 265.0);
    p.wire(wave, colour, "Hue", 0.12);
    let bend = p.insert(Kind::Displace);
    p.set(bend, "Amount", 0.35);
    p.set(bend, "Flow", 0.35);
    let folds = p.insert(Kind::Kaleidoscope);
    p.set(folds, "Folds", 5.0);
    let echo = p.insert(Kind::Echo);
    p.set(echo, "Copies", 2.0);
    p.wire(wave, echo, "Shrink", 0.12);
    p
}

fn fuse() -> Patch {
    let mut p = Patch::ends();
    let line = p.insert(Kind::Ink);
    p.set(line, "Width", 4.0);
    let sparks = p.insert(Kind::Blot);
    p.set(sparks, "Size", 8.0);
    p.set(sparks, "Chaos", 0.8);
    let pulse = p.add(Kind::Envelope);
    p.turn(pulse, 0, 1);
    p.set(pulse, "Attack", 0.05);
    p.set(pulse, "Decay", 0.25);
    p.set(pulse, "Flow", 0.5);
    p.wire(pulse, sparks, "Size", 0.28);
    p
}
