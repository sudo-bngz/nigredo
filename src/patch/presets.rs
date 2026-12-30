//! Patches to start from, by family.
//!
//! Each is written with a few words: `ink` puts a tool or an affect in the chain,
//! `control` adds a source, and `wire` plugs it into a knob. The amount of a cable
//! is a share of the whole turn of the knob. Every tool begins a branch of its own,
//! and an affect only touches the last branch, until `mix` brings them together.

use super::{Group, Id, Input, Kind, Patch};
use crate::track::Part;

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub family: Family,
    pub make: fn() -> Patch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Ink,
    Growth,
    Symmetry,
    Type,
    Noise,
    /// They need the film to run.
    Motion,
    /// They need a track.
    Music,
    /// They need a track too, and a dark paper.
    Rave,
}

impl Family {
    pub const ALL: [Self; 8] = [
        Self::Ink,
        Self::Growth,
        Self::Symmetry,
        Self::Type,
        Self::Noise,
        Self::Motion,
        Self::Music,
        Self::Rave,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ink => "Ink",
            Self::Growth => "Growth",
            Self::Symmetry => "Symmetry",
            Self::Type => "Type",
            Self::Noise => "Noise",
            Self::Motion => "Motion",
            Self::Music => "Music",
            Self::Rave => "Rave",
        }
    }
}

/// The clocks, in the order of their switch.
const STROKE: u8 = 1;
const LENGTH: u8 = 2;
const TOGETHER: u8 = 3;
/// The waves of an LFO.
const SINE: u8 = 0;
const SAW: u8 = 2;
const SQUARE: u8 = 3;
const STEP: u8 = 0;
const GLIDE: u8 = 1;

/// The outputs of the hand.
const WEIGHT: u8 = 1;
const SPEED: u8 = 2;

const KICK: u8 = Part::Kick as u8;
const BASS: u8 = Part::Bass as u8;
const MIDS: u8 = Part::Mids as u8;
const HATS: u8 = Part::Hats as u8;
const HIGHS: u8 = Part::Highs as u8;
const LEVEL: u8 = Part::Level as u8;

/// The two lights of the Rave family.
const VIOLET: f32 = 276.0;
const ACID: f32 = 118.0;

struct Builder {
    patch: Patch,
    hand: Id,
    /// The last module of each branch.
    tips: Vec<Id>,
}

impl Builder {
    fn new() -> Self {
        let mut patch = Patch::default();
        let hand = patch.add(Kind::Hand);
        Self { patch, hand, tips: Vec::new() }
    }

    fn plug(&mut self, from: Id, to: Id, port: usize) {
        let plugged = self.patch.connect((from, 0), (to, Input::Port(port as u8)), 1.0);
        debug_assert!(plugged, "cannot plug {from} into {to}");
    }

    /// Brings the branches together: what follows touches all of them.
    fn mix(&mut self) {
        if self.tips.len() > 1 {
            let mixer = self.patch.add(Kind::Mixer);
            for (i, tip) in std::mem::take(&mut self.tips).into_iter().enumerate() {
                self.plug(tip, mixer, i);
            }
            self.tips.push(mixer);
        }
    }

    fn finish(mut self) -> Patch {
        self.mix();
        let sheet = self.patch.add(Kind::Sheet);
        if let Some(tip) = self.tips.pop() {
            self.plug(tip, sheet, 0);
        }
        self.patch
    }

    fn set(&mut self, id: Id, knobs: &[(&str, f32)]) {
        for (name, value) in knobs {
            self.patch.set(id, name, *value);
        }
    }

    fn ink(&mut self, kind: Kind, knobs: &[(&str, f32)]) -> Id {
        let id = self.patch.add(kind);
        self.set(id, knobs);
        if kind.spec().group == Group::Create {
            self.plug(self.hand, id, 0);
            self.tips.push(id);
        } else if let Some(tip) = self.tips.pop() {
            self.plug(tip, id, 0);
            self.tips.push(id);
        }
        id
    }

    fn control(&mut self, kind: Kind, switches: &[u8], knobs: &[(&str, f32)]) -> Id {
        let id = self.patch.add(kind);
        for (i, option) in switches.iter().enumerate() {
            self.patch.turn(id, i, *option);
        }
        self.set(id, knobs);
        id
    }

    fn turn(&mut self, id: Id, option: u8) {
        self.patch.turn(id, 0, option);
    }

    fn wire(&mut self, from: Id, to: Id, name: &str, amount: f32) {
        self.wire_out((from, 0), to, name, amount);
    }

    fn wire_out(&mut self, from: (Id, u8), to: Id, name: &str, amount: f32) {
        let knob = self
            .patch
            .module(to)
            .and_then(|m| m.kind.spec().knobs.iter().position(|k| k.name == name));
        let plugged =
            knob.is_some_and(|i| self.patch.connect(from, (to, Input::Knob(i as u8)), amount));
        debug_assert!(plugged, "cannot turn {name}");
    }

    fn hand(&self, out: u8) -> (Id, u8) {
        (self.hand, out)
    }

    fn track(&mut self, decay: f32) -> Id {
        self.control(Kind::Track, &[], &[("Decay", decay)])
    }
}

macro_rules! presets {
    ($($family:ident { $($name:literal, $about:literal, |$b:ident| $make:block)+ })+) => {
        /// The patches offered in the rack.
        pub const PRESETS: &[Preset] = &[$($(
            Preset {
                name: $name,
                about: $about,
                family: Family::$family,
                make: || {
                    let mut $b = Builder::new();
                    $make
                    $b.finish()
                },
            },
        )+)+];
    };
}

presets! {
    Ink {
        "Sumi", "a loaded brush, then a dry one", |b| {
            let line = b.ink(Kind::Ink, &[("Width", 34.0), ("Chaos", 0.12)]);
            b.wire_out(b.hand(WEIGHT), line, "Weight", 0.35);
            b.ink(Kind::Bristle, &[("Width", 60.0), ("Chaos", 0.7), ("Weight", 0.5)]);
        }
        "Quill", "thin when fast, thick when slow", |b| {
            let line = b.ink(Kind::Ink, &[("Width", 26.0), ("Chaos", 0.0)]);
            b.wire_out(b.hand(SPEED), line, "Width", -0.4);
            b.ink(Kind::Gradient, &[("Amount", 0.45)]);
        }
        "Two hands", "ink and dust, mirrored", |b| {
            b.ink(Kind::Ink, &[("Width", 30.0), ("Chaos", 0.15)]);
            let dust = b.ink(Kind::Blot, &[("Size", 9.0), ("Chaos", 1.0)]);
            let chance = b.control(Kind::Chance, &[], &[]);
            b.wire(chance, dust, "Size", 0.25);
            b.mix();
            b.ink(Kind::Mirror, &[]);
        }
        "Barbed wire", "a square wave cuts the shards", |b| {
            b.ink(Kind::Shard, &[("Size", 18.0)]);
            let lfo = b.control(Kind::Lfo, &[SQUARE, LENGTH], &[("Rate", 3.0)]);
            let gate = b.ink(Kind::Vca, &[("Level", 0.5)]);
            b.turn(gate, 1);
            b.wire(lfo, gate, "Level", 0.5);
            let line = b.ink(Kind::Ink, &[("Width", 7.0), ("Chaos", 0.1)]);
            b.wire_out(b.hand(WEIGHT), line, "Weight", 0.3);
        }
        "Etching", "fine threads over a fine line", |b| {
            b.ink(Kind::Web, &[("Reach", 34.0), ("Chaos", 0.3), ("Weight", 0.5)]);
            b.ink(Kind::Vca, &[("Level", 0.55)]);
            b.ink(Kind::Ink, &[("Width", 3.0), ("Chaos", 0.05)]);
        }
        "Ribbon", "a flat brush that turns over", |b| {
            let brush = b.ink(Kind::Bristle, &[("Width", 44.0), ("Chaos", 0.12)]);
            let lfo = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 1.3)]);
            b.wire(lfo, brush, "Width", 0.2);
            let hue = b.ink(Kind::Colour, &[("Hue", 350.0), ("Depth", 0.75), ("Light", 0.48)]);
            b.wire(lfo, hue, "Light", 0.12);
        }
        "Smoke", "copies that grow as they fade", |b| {
            b.ink(Kind::Ink, &[("Width", 16.0), ("Chaos", 0.25)]);
            b.ink(Kind::Displace, &[("Amount", 0.55), ("Scale", 0.6), ("Flow", 0.25)]);
            b.ink(Kind::Vca, &[("Level", 0.45)]);
            b.ink(Kind::Echo, &[("Copies", 8.0), ("Shrink", 1.07), ("Fade", 0.78), ("Turn", 2.5)]);
        }
        "Splatter", "thrown, with drops around", |b| {
            b.ink(Kind::Speed, &[("Speed", 30.0), ("Chaos", 0.5)]);
            let drops = b.ink(Kind::Blot, &[("Size", 6.0), ("Chaos", 1.0)]);
            let chance = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 20.0)]);
            b.wire(chance, drops, "Size", 0.3);
        }
    }
    Growth {
        "Breathing roots", "an LFO swells the roots", |b| {
            let roots = b.ink(Kind::Roots, &[("Size", 16.0)]);
            let lfo = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 1.2)]);
            b.wire(lfo, roots, "Size", 0.22);
            let colour = b.ink(Kind::Colour, &[]);
            b.wire(lfo, colour, "Hue", 0.14);
            b.ink(Kind::Kaleidoscope, &[("Folds", 5.0)]);
        }
        "Coral", "colored by where it grows", |b| {
            b.ink(Kind::Roots, &[("Size", 20.0), ("Chaos", 0.6), ("Weight", 1.8)]);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 130.0)]);
            let colour = b.ink(Kind::Colour, &[("Hue", 14.0), ("Depth", 0.85), ("Light", 0.58)]);
            b.wire(terrain, colour, "Light", 0.16);
            let buds = b.ink(Kind::Blot, &[("Size", 4.0), ("Chaos", 0.9)]);
            b.wire(terrain, buds, "Size", 0.2);
            b.ink(Kind::Colour, &[("Hue", 44.0), ("Depth", 0.9), ("Light", 0.6)]);
            b.mix();
            b.ink(Kind::Mirror, &[]);
        }
        "Mycelium", "roots tied by threads", |b| {
            b.ink(Kind::Roots, &[("Size", 9.0), ("Chaos", 0.9), ("Weight", 0.6)]);
            b.ink(Kind::Web, &[("Reach", 60.0), ("Chaos", 0.8), ("Weight", 0.4)]);
            b.mix();
            b.ink(Kind::Displace, &[("Amount", 0.3), ("Scale", 0.5)]);
        }
        "Fern", "leaves that shrink to the tip", |b| {
            let roots = b.ink(Kind::Roots, &[("Size", 5.0), ("Chaos", 0.08)]);
            let shape = b.control(Kind::Envelope, &[], &[("Attack", 0.15), ("Decay", 1.4)]);
            b.wire(shape, roots, "Size", 0.42);
            b.ink(Kind::Colour, &[("Hue", 138.0), ("Depth", 0.6), ("Light", 0.32)]);
        }
        "Thorns", "a stem with regular spikes", |b| {
            let thorns = b.ink(Kind::Shard, &[("Size", 10.0), ("Chaos", 0.35)]);
            let lfo = b.control(Kind::Lfo, &[SAW, LENGTH], &[("Rate", 2.0)]);
            b.wire(lfo, thorns, "Size", 0.3);
            b.ink(Kind::Ink, &[("Width", 6.0), ("Chaos", 0.1)]);
            b.mix();
            b.ink(Kind::Mirror, &[]);
        }
        "Lichen", "stains that settle in patches", |b| {
            let stains = b.ink(Kind::Blot, &[("Size", 9.0), ("Chaos", 1.0)]);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 60.0)]);
            b.wire(terrain, stains, "Size", 0.24);
            b.ink(Kind::Colour, &[("Hue", 72.0), ("Depth", 0.55), ("Light", 0.52)]);
            b.ink(Kind::Switcher, &[("Amount", 0.3)]);
            b.ink(Kind::Echo, &[("Copies", 3.0), ("Shrink", 1.05), ("Fade", 0.8), ("Turn", 17.0)]);
        }
        "Plumage", "hairs fanned from the center", |b| {
            b.ink(Kind::Bristle, &[("Width", 34.0), ("Chaos", 0.5)]);
            let fan = b.ink(Kind::Colour, &[("Hue", 190.0), ("Depth", 0.8), ("Light", 0.4)]);
            let along = b.control(Kind::Envelope, &[], &[("Attack", 0.5), ("Decay", 0.8)]);
            b.wire(along, fan, "Hue", 0.35);
            b.ink(Kind::Echo, &[("Copies", 8.0), ("Shrink", 0.95), ("Fade", 0.95), ("Turn", 11.0)]);
            b.ink(Kind::Mirror, &[]);
        }
    }
    Symmetry {
        "Rosette", "twelve petals, in rings", |b| {
            b.ink(Kind::Ink, &[("Width", 11.0), ("Chaos", 0.1)]);
            b.ink(Kind::Gradient, &[("Amount", 0.8)]);
            b.ink(Kind::Kaleidoscope, &[("Folds", 12.0)]);
            b.ink(Kind::Echo, &[("Copies", 3.0), ("Shrink", 0.68), ("Fade", 0.85), ("Turn", 15.0)]);
        }
        "Vortex", "a stroke turns as it goes", |b| {
            b.ink(Kind::Web, &[("Reach", 30.0)]);
            let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 3.0)]);
            let along = b.control(Kind::Envelope, &[], &[("Attack", 1.5), ("Decay", 2.0)]);
            b.wire(along, folds, "Turn", 0.5);
            b.ink(Kind::Echo, &[("Turn", 12.0)]);
        }
        "Snowflake", "six arms, each a mirror", |b| {
            b.ink(Kind::Shard, &[("Size", 7.0), ("Chaos", 0.3)]);
            b.ink(Kind::Web, &[("Reach", 18.0), ("Chaos", 0.1)]);
            b.mix();
            b.ink(Kind::Colour, &[("Hue", 205.0), ("Depth", 0.7), ("Light", 0.42)]);
            b.ink(Kind::Mirror, &[]);
            b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
        }
        "Spirograph", "a thin line, thirty times", |b| {
            b.ink(Kind::Ink, &[("Width", 1.6), ("Chaos", 0.0)]);
            let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 5.0)]);
            let along = b.control(Kind::Lfo, &[SINE, STROKE], &[("Rate", 0.4)]);
            b.wire(along, folds, "Turn", 0.2);
            b.ink(Kind::Echo, &[("Copies", 5.0), ("Shrink", 0.95), ("Fade", 0.95), ("Turn", 12.0)]);
        }
        "Stained glass", "big colored splinters", |b| {
            b.ink(Kind::Shard, &[("Size", 44.0), ("Chaos", 0.5)]);
            let colour = b.ink(Kind::Colour, &[("Hue", 200.0), ("Depth", 0.85), ("Light", 0.5)]);
            let steps = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 14.0)]);
            b.wire(steps, colour, "Hue", 0.5);
            b.ink(Kind::Vca, &[("Level", 0.62)]);
            b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
        }
        "Cathedral", "arches of thread, four ways", |b| {
            b.ink(Kind::Web, &[("Reach", 85.0), ("Chaos", 0.1), ("Weight", 0.6)]);
            let mirror = b.ink(Kind::Mirror, &[]);
            b.turn(mirror, 2);
            b.ink(Kind::Echo, &[("Copies", 4.0), ("Shrink", 0.78), ("Fade", 0.85)]);
        }
        "Mandala", "roots over a ring of beads", |b| {
            let beads = b.ink(Kind::Blot, &[("Size", 4.0), ("Chaos", 0.15)]);
            let lfo = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 2.0)]);
            b.wire(lfo, beads, "Size", 0.15);
            b.ink(Kind::Colour, &[("Hue", 38.0), ("Depth", 0.85), ("Light", 0.55)]);
            b.ink(Kind::Roots, &[("Size", 9.0), ("Chaos", 0.2), ("Weight", 0.6)]);
            b.ink(Kind::Colour, &[("Hue", 330.0), ("Depth", 0.7), ("Light", 0.35)]);
            b.mix();
            b.ink(Kind::Kaleidoscope, &[("Folds", 8.0)]);
        }
        "Tunnel", "the same shape, all the way in", |b| {
            b.ink(Kind::Shape, &[("Spikes", 10.0), ("Chaos", 0.3)]);
            b.ink(Kind::Vca, &[("Level", 0.5)]);
            b.ink(Kind::Echo, &[("Copies", 8.0), ("Shrink", 0.8), ("Fade", 0.95), ("Turn", 14.0)]);
        }
    }
    Type {
        "Ticker", "a sequencer sets the type", |b| {
            let letters = b.ink(Kind::Type, &[("Chaos", 0.0), ("Size", 22.0)]);
            let steps = b.control(Kind::Sequencer, &[STEP, LENGTH], &[("Rate", 14.0)]);
            b.wire(steps, letters, "Size", 0.2);
            let shift = b.ink(Kind::Move, &[]);
            b.wire(steps, shift, "Y", 0.08);
        }
        "Alphabet storm", "faster means bigger", |b| {
            let letters = b.ink(Kind::Type, &[("Size", 14.0), ("Chaos", 1.0)]);
            b.wire_out(b.hand(SPEED), letters, "Size", 0.22);
            b.ink(Kind::Displace, &[("Amount", 0.12), ("Scale", 0.8)]);
        }
        "Ransom note", "each letter from another page", |b| {
            let letters = b.ink(Kind::Type, &[("Size", 34.0), ("Chaos", 0.25)]);
            let cut = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 9.0)]);
            b.wire(cut, letters, "Size", 0.12);
            let tilt = b.ink(Kind::Move, &[]);
            b.wire(cut, tilt, "Turn", 0.05);
            let colour = b.ink(Kind::Colour, &[("Hue", 180.0), ("Depth", 0.8), ("Light", 0.42)]);
            b.wire(cut, colour, "Hue", 0.5);
        }
        "Typewheel", "words around a hub", |b| {
            b.ink(Kind::Type, &[("Size", 13.0), ("Chaos", 0.1)]);
            b.ink(Kind::Kaleidoscope, &[("Folds", 7.0)]);
            b.ink(Kind::Echo, &[("Copies", 2.0), ("Shrink", 0.62), ("Fade", 0.9), ("Turn", 20.0)]);
        }
        "Bad fax", "a letter that did not get through", |b| {
            b.ink(Kind::Type, &[("Size", 30.0), ("Chaos", 0.2)]);
            let glitch = b.ink(Kind::Glitch, &[("Amount", 0.35)]);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 120.0)]);
            b.wire(terrain, glitch, "Amount", 0.35);
            b.ink(Kind::Gradient, &[("Amount", 0.5)]);
        }
    }
    Noise {
        "Weather", "a terrain decides where it storms", |b| {
            let brush = b.ink(Kind::Bristle, &[("Width", 46.0)]);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 170.0)]);
            b.wire(terrain, brush, "Chaos", 0.6);
            let bend = b.ink(Kind::Displace, &[("Amount", 0.3)]);
            b.wire(terrain, bend, "Amount", 0.5);
        }
        "Broken signal", "it tears, then holds, then tears", |b| {
            b.ink(Kind::Ink, &[("Width", 36.0), ("Chaos", 0.3)]);
            b.ink(Kind::Glitch, &[("Amount", 0.8)]);
            b.ink(Kind::Echo, &[("Copies", 2.0), ("Shrink", 1.03), ("Fade", 0.45)]);
        }
        "Riso", "two inks, badly aligned", |b| {
            b.ink(Kind::Shape, &[("Spikes", 6.0), ("Chaos", 0.35)]);
            b.ink(Kind::Colour, &[("Hue", 350.0), ("Depth", 0.95), ("Light", 0.6)]);
            b.ink(Kind::Vca, &[("Level", 0.8)]);
            b.ink(Kind::Move, &[("X", 9.0), ("Y", -7.0)]);
            b.ink(Kind::Bristle, &[("Width", 46.0), ("Chaos", 0.4), ("Weight", 1.6)]);
            b.ink(Kind::Colour, &[("Hue", 218.0), ("Depth", 0.9), ("Light", 0.4)]);
            b.ink(Kind::Vca, &[("Level", 0.85)]);
        }
        "Static", "splinters scattered by chance", |b| {
            b.ink(Kind::Shard, &[("Size", 5.0), ("Chaos", 1.0)]);
            let shift = b.ink(Kind::Move, &[]);
            let across = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 40.0)]);
            let down = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 33.0)]);
            b.wire(across, shift, "X", 0.13);
            b.wire(down, shift, "Y", 0.13);
            b.ink(Kind::Echo, &[("Copies", 5.0), ("Shrink", 0.93), ("Fade", 0.85), ("Turn", 3.0)]);
        }
        "Erosion", "ink worn away in places", |b| {
            b.ink(Kind::Roots, &[("Size", 16.0), ("Chaos", 0.7), ("Weight", 1.6)]);
            b.ink(Kind::Blot, &[("Size", 12.0), ("Chaos", 0.8)]);
            b.mix();
            let gate = b.ink(Kind::Vca, &[("Level", 0.55)]);
            b.turn(gate, 1);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 45.0)]);
            b.wire(terrain, gate, "Level", 0.5);
            b.ink(Kind::Displace, &[("Amount", 0.35), ("Scale", 0.4)]);
        }
        "Topography", "colors that follow the ground", |b| {
            b.ink(Kind::Bristle, &[("Width", 80.0), ("Chaos", 0.1), ("Weight", 0.7)]);
            b.ink(Kind::Displace, &[("Amount", 0.75), ("Scale", 0.7)]);
            let terrain = b.control(Kind::Terrain, &[], &[("Scale", 220.0)]);
            let colour = b.ink(Kind::Colour, &[("Hue", 165.0), ("Depth", 0.65), ("Light", 0.42)]);
            b.wire(terrain, colour, "Hue", 0.35);
        }
    }
    Motion {
        "Carousel", "it turns for ever", |b| {
            b.ink(Kind::Shard, &[("Size", 26.0)]);
            let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 8.0)]);
            // A saw over the full range of the knob is one turn.
            let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", 0.125)]);
            b.wire(saw, folds, "Turn", -0.5);
            let colour = b.ink(Kind::Colour, &[]);
            let hue = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 0.6), ("Flow", 0.25)]);
            b.wire(hue, colour, "Hue", 0.2);
        }
        "Jellyfish", "it swims", |b| {
            let roots = b.ink(Kind::Roots, &[("Size", 13.0), ("Chaos", 0.15)]);
            let wave = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 0.8), ("Flow", 0.5)]);
            b.wire(wave, roots, "Size", 0.13);
            let colour = b.ink(Kind::Colour, &[("Hue", 265.0)]);
            b.wire(wave, colour, "Hue", 0.12);
            b.ink(Kind::Displace, &[("Amount", 0.35), ("Flow", 0.35)]);
            b.ink(Kind::Kaleidoscope, &[("Folds", 5.0)]);
            let echo = b.ink(Kind::Echo, &[("Copies", 2.0)]);
            b.wire(wave, echo, "Shrink", 0.12);
        }
        "Fuse", "a spark runs along", |b| {
            b.ink(Kind::Ink, &[("Width", 4.0)]);
            let sparks = b.ink(Kind::Blot, &[("Size", 8.0), ("Chaos", 0.8)]);
            let knobs = [("Attack", 0.05), ("Decay", 0.25), ("Flow", 0.5)];
            let pulse = b.control(Kind::Envelope, &[1], &knobs);
            b.wire(pulse, sparks, "Size", 0.28);
        }
        "Snake", "a wave goes down its back", |b| {
            let scales = b.ink(Kind::Blot, &[("Size", 17.0), ("Chaos", 0.1)]);
            let wave = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 1.0), ("Flow", 1.0)]);
            b.wire(wave, scales, "Size", 0.12);
            let shift = b.ink(Kind::Move, &[]);
            let slide = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 0.7), ("Flow", 0.5)]);
            b.wire(slide, shift, "Y", 0.05);
            let colour = b.ink(Kind::Colour, &[("Hue", 120.0), ("Depth", 0.7), ("Light", 0.4)]);
            b.wire(wave, colour, "Hue", 0.12);
        }
        "Fireflies", "lights that come and go", |b| {
            b.ink(Kind::Blot, &[("Size", 8.0), ("Chaos", 0.9)]);
            let lights = b.ink(Kind::Vca, &[("Level", 0.4)]);
            let blink = b.control(Kind::Chance, &[GLIDE, LENGTH], &[("Rate", 12.0), ("Flow", 1.0)]);
            b.wire(blink, lights, "Level", 0.8);
            let shift = b.ink(Kind::Move, &[]);
            let across = b.control(Kind::Chance, &[GLIDE, LENGTH], &[("Rate", 9.0), ("Flow", 0.6)]);
            let down = b.control(Kind::Chance, &[GLIDE, LENGTH], &[("Rate", 11.0), ("Flow", 0.7)]);
            b.wire(across, shift, "X", 0.12);
            b.wire(down, shift, "Y", 0.12);
            b.ink(Kind::Colour, &[("Hue", 45.0), ("Depth", 0.95), ("Light", 0.52)]);
        }
        "Aurora", "curtains of color", |b| {
            b.ink(Kind::Bristle, &[("Width", 80.0), ("Chaos", 0.3), ("Weight", 0.8)]);
            b.ink(Kind::Displace, &[("Amount", 0.8), ("Scale", 0.8), ("Flow", 0.3)]);
            let colour = b.ink(Kind::Colour, &[("Hue", 170.0), ("Depth", 0.8), ("Light", 0.48)]);
            let hue = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 0.5), ("Flow", 0.25)]);
            b.wire(hue, colour, "Hue", 0.22);
            b.ink(Kind::Echo, &[("Copies", 3.0), ("Shrink", 1.06), ("Fade", 0.6)]);
        }
        "Lava lamp", "slow bubbles", |b| {
            let blobs = b.ink(Kind::Blot, &[("Size", 34.0), ("Chaos", 0.5)]);
            let swell = b.control(Kind::Chance, &[GLIDE, LENGTH], &[("Rate", 6.0), ("Flow", 0.5)]);
            b.wire(swell, blobs, "Size", 0.22);
            b.ink(Kind::Displace, &[("Amount", 0.6), ("Scale", 1.6), ("Flow", 0.5)]);
            let colour = b.ink(Kind::Colour, &[("Hue", 16.0), ("Depth", 0.95), ("Light", 0.52)]);
            b.wire(swell, colour, "Hue", 0.07);
            b.ink(Kind::Vca, &[("Level", 0.75)]);
        }
        "Clockwork", "it moves in steps", |b| {
            b.ink(Kind::Shard, &[("Size", 9.0), ("Chaos", 0.2)]);
            b.ink(Kind::Ink, &[("Width", 3.0), ("Chaos", 0.0)]);
            b.mix();
            let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
            let knobs = [
                ("1", -0.875), ("2", -0.625), ("3", -0.375), ("4", -0.125),
                ("5", 0.125), ("6", 0.375), ("7", 0.625), ("8", 0.875), ("Flow", -4.0),
            ];
            let steps = b.control(Kind::Sequencer, &[STEP, TOGETHER], &knobs);
            // A sixth of a turn brings each fold onto the next one.
            b.wire(steps, folds, "Turn", 0.5 / 3.0);
            b.ink(Kind::Echo, &[("Copies", 1.0), ("Shrink", 0.55), ("Fade", 1.0)]);
        }
        "Orbit", "two moons, two speeds", |b| {
            for (size, hue, speed) in [(20.0, 215.0, 0.25), (9.0, 28.0, -0.5)] {
                b.ink(Kind::Blot, &[("Size", size), ("Chaos", 0.35)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.8), ("Light", 0.45)]);
                let turn = b.ink(Kind::Move, &[]);
                b.turn(turn, 1);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", speed)]);
                b.wire(saw, turn, "Turn", -0.5);
            }
        }
        "Tide", "a web that swells and rests", |b| {
            let web = b.ink(Kind::Web, &[("Reach", 45.0), ("Weight", 0.7)]);
            let wave = b.control(Kind::Lfo, &[SINE, LENGTH], &[("Rate", 0.5), ("Flow", 0.25)]);
            b.wire(wave, web, "Reach", 0.2);
            let bend = b.ink(Kind::Displace, &[("Amount", 0.4), ("Flow", 0.4)]);
            b.wire(wave, bend, "Amount", 0.25);
            b.ink(Kind::Colour, &[("Hue", 200.0), ("Depth", 0.8), ("Light", 0.36)]);
            let mirror = b.ink(Kind::Mirror, &[]);
            b.turn(mirror, 1);
        }
    }
    Music {
        "Kick drum", "the whole drawing jumps", |b| {
            b.ink(Kind::Shape, &[("Spikes", 5.0), ("Chaos", 0.3)]);
            let shape = b.ink(Kind::Move, &[]);
            b.turn(shape, 1);
            let track = b.track(0.3);
            b.wire_out((track, KICK), shape, "Scale", 0.09);
            let bend = b.ink(Kind::Displace, &[("Amount", 0.0), ("Scale", 0.6)]);
            b.wire_out((track, KICK), bend, "Amount", 0.5);
        }
        "Four on the floor", "stains for the kick, shards for the hats", |b| {
            let track = b.track(0.25);
            let stains = b.ink(Kind::Blot, &[("Size", 10.0), ("Chaos", 0.5)]);
            b.wire_out((track, KICK), stains, "Size", 0.35);
            b.ink(Kind::Colour, &[("Hue", 356.0), ("Depth", 0.9), ("Light", 0.5)]);
            let shards = b.ink(Kind::Shard, &[("Size", 4.0), ("Chaos", 0.9)]);
            b.wire_out((track, HATS), shards, "Size", 0.32);
        }
        "Subwoofer", "the bass bends the paper", |b| {
            let track = b.track(0.4);
            b.ink(Kind::Bristle, &[("Width", 60.0), ("Chaos", 0.15)]);
            let bend = b.ink(Kind::Displace, &[("Amount", 0.05), ("Scale", 0.5), ("Flow", 0.3)]);
            b.wire_out((track, BASS), bend, "Amount", 0.8);
            let echo = b.ink(Kind::Echo, &[("Copies", 4.0), ("Shrink", 0.92), ("Fade", 0.7)]);
            b.wire_out((track, BASS), echo, "Shrink", 0.14);
        }
        "Dropout", "the kick tears it apart", |b| {
            let track = b.track(0.22);
            b.ink(Kind::Ink, &[("Width", 34.0), ("Chaos", 0.3)]);
            let glitch = b.ink(Kind::Glitch, &[("Amount", 0.0), ("Flow", 8.0)]);
            b.wire_out((track, KICK), glitch, "Amount", 0.95);
            let echo = b.ink(Kind::Echo, &[("Copies", 2.0), ("Shrink", 1.0), ("Fade", 0.5)]);
            b.wire_out((track, KICK), echo, "Shrink", 0.12);
        }
        "Needle", "the track runs along the line", |b| {
            let knobs = [("Decay", 0.3), ("Spread", 1.6)];
            let track = b.control(Kind::Track, &[LENGTH], &knobs);
            let line = b.ink(Kind::Ink, &[("Width", 3.0), ("Chaos", 0.0)]);
            b.wire_out((track, LEVEL), line, "Width", 0.4);
            let dust = b.ink(Kind::Blot, &[("Size", 2.5), ("Chaos", 1.0)]);
            b.wire_out((track, HATS), dust, "Size", 0.3);
        }
        "Equalizer", "bass, mids and highs, each its ink", |b| {
            let track = b.track(0.3);
            for (part, hue, y, size) in
                [(BASS, 350.0, 46.0, 9.0), (MIDS, 44.0, 0.0, 7.0), (HIGHS, 190.0, -46.0, 5.0)]
            {
                let beads = b.ink(Kind::Blot, &[("Size", size), ("Chaos", 0.12)]);
                b.wire_out((track, part), beads, "Size", 0.32);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.85), ("Light", 0.52)]);
                b.ink(Kind::Move, &[("Y", y)]);
            }
        }
        "Dub echoes", "the chords open the echo", |b| {
            let track = b.track(0.5);
            let line = b.ink(Kind::Ink, &[("Width", 9.0), ("Chaos", 0.1)]);
            b.wire_out((track, BASS), line, "Width", 0.18);
            let echo = b.ink(Kind::Echo, &[("Copies", 7.0), ("Shrink", 0.86), ("Fade", 0.76)]);
            b.wire_out((track, MIDS), echo, "Turn", 0.3);
            b.wire_out((track, KICK), echo, "Shrink", 0.1);
        }
        "Vinyl", "it turns, and the kick lifts it", |b| {
            let track = b.track(0.25);
            let line = b.ink(Kind::Ink, &[("Width", 6.0), ("Chaos", 0.05)]);
            b.wire_out((track, KICK), line, "Width", 0.22);
            let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 3.0)]);
            // Thirty-three turns and a third a minute.
            let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", 0.5556)]);
            b.wire(saw, folds, "Turn", -0.5);
            b.ink(Kind::Echo, &[("Copies", 6.0), ("Shrink", 0.87), ("Fade", 0.9), ("Turn", 9.0)]);
        }
        "Club lights", "each part lights its own beams", |b| {
            let track = b.track(0.3);
            for (part, hue, spin) in [(KICK, 330.0, 0.125), (MIDS, 210.0, -0.125), (HATS, 50.0, 0.25)] {
                b.ink(Kind::Speed, &[("Speed", 60.0), ("Chaos", 0.1)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", 0.55)]);
                let light = b.ink(Kind::Vca, &[("Level", 0.05)]);
                b.wire_out((track, part), light, "Level", 0.8);
                let beams = b.ink(Kind::Kaleidoscope, &[("Folds", 5.0)]);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", spin)]);
                b.wire(saw, beams, "Turn", -0.5);
            }
        }
        "Acid", "a web that squelches", |b| {
            let track = b.track(0.3);
            let web = b.ink(Kind::Web, &[("Reach", 18.0), ("Chaos", 0.4)]);
            b.wire_out((track, BASS), web, "Reach", 0.5);
            let colour = b.ink(Kind::Colour, &[("Hue", 75.0), ("Depth", 1.0), ("Light", 0.45)]);
            b.wire_out((track, MIDS), colour, "Hue", 0.4);
            b.ink(Kind::Kaleidoscope, &[("Folds", 4.0)]);
        }
        "Hi-hat dust", "it sparkles between the kicks", |b| {
            let track = b.track(0.18);
            b.ink(Kind::Shard, &[("Size", 6.0), ("Chaos", 1.0)]);
            let shift = b.ink(Kind::Move, &[]);
            let across = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 40.0), ("Flow", 4.0)]);
            let down = b.control(Kind::Chance, &[STEP, LENGTH], &[("Rate", 31.0), ("Flow", 4.0)]);
            b.wire(across, shift, "X", 0.16);
            b.wire(down, shift, "Y", 0.16);
            let light = b.ink(Kind::Vca, &[("Level", 0.08)]);
            b.wire_out((track, HATS), light, "Level", 0.9);
            let line = b.ink(Kind::Ink, &[("Width", 5.0), ("Chaos", 0.1)]);
            b.wire_out((track, KICK), line, "Width", 0.35);
        }
        "Speaking letters", "the type shouts with the track", |b| {
            let knobs = [("Decay", 0.35), ("Spread", 0.6)];
            let track = b.control(Kind::Track, &[LENGTH], &knobs);
            let letters = b.ink(Kind::Type, &[("Size", 12.0), ("Chaos", 0.1)]);
            b.wire_out((track, KICK), letters, "Size", 0.42);
            let glitch = b.ink(Kind::Glitch, &[("Amount", 0.0), ("Flow", 6.0)]);
            b.wire_out((track, MIDS), glitch, "Amount", 0.45);
        }
    }
    Rave {
        "Warp tunnel", "you fall into it, two colors in turn", |b| {
            let track = b.track(0.25);
            for (scale, hue, light) in [(1.39, VIOLET, 0.62), (1.0, ACID, 0.5)] {
                b.ink(Kind::Line, &[("Width", 20.0)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                b.ink(Kind::Kaleidoscope, &[("Folds", 4.0)]);
                b.ink(Kind::Echo, &[("Copies", 6.0), ("Shrink", 0.5184), ("Fade", 0.97), ("Turn", 12.0)]);
                let zoom = b.ink(Kind::Move, &[("Scale", scale)]);
                b.turn(zoom, 1);
                // One round brings each square to the size and the angle of the next.
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", -1.0833)]);
                b.wire(saw, zoom, "Scale", 0.0713);
                b.wire(saw, zoom, "Turn", -12.0 / 720.0);
                let beat = b.ink(Kind::Move, &[]);
                b.turn(beat, 1);
                b.wire_out((track, KICK), beat, "Turn", 0.03);
            }
        }
        "Laser cage", "beams that cross on the kick", |b| {
            let track = b.track(0.22);
            for (hue, light, spin, sign) in [(VIOLET, 0.62, 0.125, 1.0), (ACID, 0.5, -0.125, -1.0)] {
                let beam = b.ink(Kind::Line, &[("Width", 3.0)]);
                b.wire_out((track, KICK), beam, "Width", 0.14);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                b.ink(Kind::Echo, &[("Copies", 5.0), ("Shrink", 0.8), ("Fade", 0.85), ("Turn", 7.0 * sign)]);
                let folds = b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", spin)]);
                b.wire(saw, folds, "Turn", -0.5);
            }
        }
        "Acid prism", "triangles that turn against each other", |b| {
            let track = b.track(0.3);
            for (hue, light, size, sign) in [(VIOLET, 0.6, 1.0, 1.0), (ACID, 0.48, 0.86, -1.0)] {
                let side = b.ink(Kind::Line, &[("Width", 13.0)]);
                b.wire_out((track, KICK), side, "Width", 0.12);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                b.ink(Kind::Kaleidoscope, &[("Folds", 3.0)]);
                let knobs = [("Copies", 7.0), ("Shrink", 0.76), ("Fade", 0.9), ("Turn", 6.0 * sign)];
                let echo = b.ink(Kind::Echo, &knobs);
                b.wire_out((track, MIDS), echo, "Turn", 0.35 * sign);
                let turn = b.ink(Kind::Move, &[("Scale", size)]);
                b.turn(turn, 1);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", 0.125 * sign)]);
                b.wire(saw, turn, "Turn", -0.5);
                b.wire_out((track, KICK), turn, "Scale", 0.05);
            }
        }
        "Oscilloscope", "the track runs along a thin green line", |b| {
            let track = b.control(Kind::Track, &[LENGTH], &[("Decay", 0.2), ("Spread", 0.35)]);
            for (hue, light, turn) in [(VIOLET, 0.6, 90.0), (ACID, 0.5, 0.0)] {
                let line = b.ink(Kind::Ink, &[("Width", 2.5), ("Chaos", 0.0)]);
                b.wire_out((track, KICK), line, "Width", 0.26);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                let whole = b.ink(Kind::Move, &[("Turn", turn)]);
                b.turn(whole, 1);
                let beat = b.track(0.25);
                b.wire_out((beat, KICK), whole, "Scale", 0.04);
                b.ink(Kind::Echo, &[("Copies", 3.0), ("Shrink", 0.9), ("Fade", 0.5), ("Turn", 4.0)]);
            }
        }
        "Hexagon city", "a lattice that breathes with the bass", |b| {
            let track = b.track(0.3);
            for (hue, light, x) in [(VIOLET, 0.55, 0.0), (ACID, 0.5, 60.0)] {
                b.ink(Kind::Ellipse, &[("Sides", 6.0)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                let size = b.ink(Kind::Move, &[("Scale", 0.45), ("X", x)]);
                b.wire_out((track, KICK), size, "Scale", 0.12);
                b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
                b.ink(Kind::Echo, &[("Copies", 4.0), ("Shrink", 0.62), ("Fade", 0.85), ("Turn", 30.0)]);
                let whole = b.ink(Kind::Move, &[]);
                b.turn(whole, 1);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", 0.0625)]);
                b.wire(saw, whole, "Turn", -0.5);
            }
        }
        "Strobe", "bars that jump on every beat", |b| {
            let track = b.track(0.14);
            for (part, hue, light, seed) in [(KICK, ACID, 0.5, 2.1667), (HATS, VIOLET, 0.62, 4.3333)] {
                b.ink(Kind::Rectangle, &[]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                let place = b.ink(Kind::Move, &[]);
                let jump = b.control(Kind::Chance, &[STEP, TOGETHER], &[("Flow", seed)]);
                b.wire(jump, place, "Y", 0.5);
                b.ink(Kind::Mirror, &[]);
                let light = b.ink(Kind::Vca, &[("Level", 0.15)]);
                b.wire_out((track, part), light, "Level", 1.0);
            }
        }
        "Sonar", "rings that leave on the kick", |b| {
            let track = b.track(0.4);
            for (part, hue, light, size) in [(HATS, VIOLET, 0.6, 1.0), (KICK, ACID, 0.48, 0.9)] {
                b.ink(Kind::Line, &[("Width", 10.0)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                b.ink(Kind::Kaleidoscope, &[("Folds", 6.0)]);
                let echo = b.ink(Kind::Echo, &[("Copies", 7.0), ("Shrink", 0.76), ("Fade", 0.88)]);
                b.wire_out((track, part), echo, "Shrink", 0.28);
                let ring = b.ink(Kind::Move, &[("Scale", size)]);
                b.turn(ring, 1);
            }
        }
        "Star gate", "a wheel of triangles that opens and shuts", |b| {
            let track = b.track(0.35);
            for (hue, light, sign) in [(ACID, 0.48, 1.0), (VIOLET, 0.6, -1.0)] {
                b.ink(Kind::Ellipse, &[("Sides", 3.0)]);
                b.ink(Kind::Colour, &[("Hue", hue), ("Depth", 0.95), ("Light", light)]);
                let tooth = b.ink(Kind::Move, &[]);
                b.wire_out((track, KICK), tooth, "Turn", 0.17 * sign);
                b.wire_out((track, BASS), tooth, "Scale", 0.06);
                b.ink(Kind::Kaleidoscope, &[("Folds", 12.0)]);
                let knobs = [("Copies", 6.0), ("Shrink", 0.7), ("Fade", 0.92), ("Turn", 15.0)];
                b.ink(Kind::Echo, &knobs);
                let wheel = b.ink(Kind::Move, &[("Scale", 0.86 + 0.14 * sign)]);
                b.turn(wheel, 1);
                let saw = b.control(Kind::Lfo, &[SAW, TOGETHER], &[("Flow", 0.0625 * sign)]);
                b.wire(saw, wheel, "Turn", -0.5);
            }
        }
    }
}
