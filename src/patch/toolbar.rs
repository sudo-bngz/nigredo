//! The patch that the toolbar makes.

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
            Self::Brush => Kind::Brush,
            Self::Line => Kind::Line,
            Self::Rectangle => Kind::Rectangle,
            Self::Ellipse => Kind::Ellipse,
            Self::Fill => Kind::Fill,
        }
    }
}

impl Patch {
    /// A knob by its name, set to a value. For patches written in the code.
    pub(super) fn set(&mut self, id: Id, name: &str, value: f32) {
        if let Some(m) = self.module_mut(id) {
            let knobs = m.kind.spec().knobs;
            let i = knobs.iter().position(|k| k.name == name);
            debug_assert!(i.is_some(), "{:?} has no knob {name}", m.kind);
            if let Some(i) = i {
                m.knobs[i] = knobs[i].position(value);
            }
        }
    }

    pub(super) fn turn(&mut self, id: Id, switch: usize, option: u8) {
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
        let first = match s.tool {
            Tool::Rectangle => s.round,
            Tool::Ellipse => s.sides as f32,
            _ => s.size,
        };
        let knobs = s.tool.kind().spec().knobs;
        if let Some(knob) = knobs.first() {
            p.module_mut(tool).expect("just added").knobs[0] = knob.position(first);
        }
        if !s.tool.is_plain() {
            p.set(tool, "Chaos", s.chaos);
        }
        if s.tool == Tool::Brush && s.pressed {
            p.turn(tool, 0, 1);
        }
        if !s.curved && matches!(s.tool, Tool::Shape | Tool::Speed | Tool::Mic) {
            p.turn(tool, 0, 1);
        }
        if s.sound > 0.0 && knobs.iter().any(|k| k.name == "Weight") {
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
