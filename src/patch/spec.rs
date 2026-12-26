//! What each module has on its front panel.

use super::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Gesture,
    Ink,
    Control,
}

/// Where a module stands in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// The two ends of a patch, always there.
    Ends,
    Create,
    Affect,
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// Finer at the low end.
    Square,
    /// Equal turns multiply by the same amount.
    Exponential,
    /// Whole numbers only.
    Whole,
}

#[derive(Debug)]
pub struct Knob {
    pub name: &'static str,
    pub low: f32,
    pub high: f32,
    pub rest: f32,
    pub curve: Curve,
    /// Whether a control can turn it.
    pub jack: bool,
}

impl Knob {
    /// Whether it only matters while the film runs.
    pub fn is_flow(&self) -> bool {
        self.name == FLOW
    }

    /// The value at a position from 0 to 1.
    pub fn value(&self, position: f32) -> f32 {
        let p = position.clamp(0.0, 1.0);
        let range = self.high - self.low;
        match self.curve {
            Curve::Linear => self.low + range * p,
            Curve::Square => self.low + range * p * p,
            Curve::Exponential => self.low * (self.high / self.low).powf(p),
            Curve::Whole => (self.low + range * p).round(),
        }
    }

    pub fn position(&self, value: f32) -> f32 {
        let share = ((value - self.low) / (self.high - self.low)).clamp(0.0, 1.0);
        match self.curve {
            Curve::Linear | Curve::Whole => share,
            Curve::Square => share.sqrt(),
            Curve::Exponential => {
                ((value / self.low).ln() / (self.high / self.low).ln()).clamp(0.0, 1.0)
            }
        }
    }
}

#[derive(Debug)]
pub struct Switch {
    pub options: &'static [&'static str],
    pub rest: u8,
}

#[derive(Debug)]
pub struct Port {
    pub name: &'static str,
    pub signal: Signal,
}

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    /// One line for the menu.
    pub about: &'static str,
    pub group: Group,
    pub knobs: &'static [Knob],
    pub switches: &'static [Switch],
    pub inputs: &'static [Port],
    pub outputs: &'static [Port],
}

const fn knob(name: &'static str, low: f32, high: f32, rest: f32, curve: Curve) -> Knob {
    Knob { name, low, high, rest, curve, jack: true }
}

/// A knob that no control can turn. A rate is one: changing it would move
/// everything that already happened.
const fn fixed(name: &'static str, low: f32, high: f32, rest: f32, curve: Curve) -> Knob {
    Knob { name, low, high, rest, curve, jack: false }
}

const fn port(name: &'static str, signal: Signal) -> Port {
    Port { name, signal }
}

use Curve::{Exponential, Linear, Square, Whole};

const GESTURE_IN: &[Port] = &[port("Hand", Signal::Gesture)];
const INK_IN: &[Port] = &[port("In", Signal::Ink)];
const INK_OUT: &[Port] = &[port("Out", Signal::Ink)];
const CONTROL_OUT: &[Port] = &[port("Out", Signal::Control)];

const LINE_TYPE: &[Switch] = &[Switch { options: &["Curved", "Straight"], rest: 0 }];
/// What a control is measured along.
/// "Together" gives the whole drawing the same value: only the film moves it.
const CLOCK: Switch = Switch { options: &["Time", "Stroke", "Length", "Together"], rest: 0 };

/// How fast a module moves by itself while the film runs. It is the name that
/// tells such knobs from the others.
pub const FLOW: &str = "Flow";

/// The knobs that all tools share, with their own name for the first.
macro_rules! tool_knobs {
    ($size:literal) => {
        &[
            knob($size, 1.0, 200.0, 24.0, Square),
            knob("Chaos", 0.0, 1.0, 0.3, Linear),
            knob("Weight", 0.0, 3.0, 1.0, Linear),
        ]
    };
}

macro_rules! tool {
    ($name:literal, $about:literal, $size:literal, $switches:expr) => {
        const {
            &Spec {
                name: $name,
                about: $about,
                group: Group::Create,
                knobs: tool_knobs!($size),
                switches: $switches,
                inputs: GESTURE_IN,
                outputs: INK_OUT,
            }
        }
    };
}

/// A tool that is only as strange as it is asked to be.
macro_rules! plain {
    ($name:literal, $about:literal, $knobs:expr, $switches:expr) => {
        const {
            &Spec {
                name: $name,
                about: $about,
                group: Group::Create,
                knobs: $knobs,
                switches: $switches,
                inputs: GESTURE_IN,
                outputs: INK_OUT,
            }
        }
    };
}

/// The knobs of a tool that has a width.
const WIDE: &[Knob] = &[
    knob("Width", 1.0, 200.0, 12.0, Square),
    knob("Chaos", 0.0, 1.0, 0.0, Linear),
    knob("Weight", 0.0, 3.0, 1.0, Linear),
];

macro_rules! affect {
    ($name:literal, $about:literal, $knobs:expr, $switches:expr) => {
        const {
            &Spec {
                name: $name,
                about: $about,
                group: Group::Affect,
                knobs: $knobs,
                switches: $switches,
                inputs: INK_IN,
                outputs: INK_OUT,
            }
        }
    };
}

macro_rules! control {
    ($name:literal, $about:literal, $knobs:expr, $switches:expr) => {
        const {
            &Spec {
                name: $name,
                about: $about,
                group: Group::Control,
                knobs: $knobs,
                switches: $switches,
                inputs: &[],
                outputs: CONTROL_OUT,
            }
        }
    };
}

impl Kind {
    pub const ALL: [Self; 36] = [
        Self::Hand,
        Self::Shape,
        Self::Speed,
        Self::Ink,
        Self::Blot,
        Self::Shard,
        Self::Type,
        Self::Web,
        Self::Roots,
        Self::Bristle,
        Self::Mic,
        Self::Brush,
        Self::Line,
        Self::Rectangle,
        Self::Ellipse,
        Self::Fill,
        Self::Mirror,
        Self::Kaleidoscope,
        Self::Echo,
        Self::Displace,
        Self::Glitch,
        Self::Gradient,
        Self::Switcher,
        Self::Colour,
        Self::Move,
        Self::Vca,
        Self::Mixer,
        Self::Lfo,
        Self::Sequencer,
        Self::Chance,
        Self::Terrain,
        Self::Envelope,
        Self::Sound,
        Self::Track,
        Self::Combine,
        Self::Sheet,
    ];

    pub fn spec(self) -> &'static Spec {
        match self {
            Self::Hand => {
                const {
                    &Spec {
                        name: "Hand",
                        about: "your gesture",
                        group: Group::Ends,
                        knobs: &[],
                        switches: &[],
                        inputs: &[],
                        outputs: &[
                            port("Gesture", Signal::Gesture),
                            port("Weight", Signal::Control),
                            port("Speed", Signal::Control),
                        ],
                    }
                }
            }
            Self::Sheet => {
                const {
                    &Spec {
                        name: "Sheet",
                        about: "what you see",
                        group: Group::Ends,
                        knobs: &[],
                        switches: &[],
                        inputs: INK_IN,
                        outputs: &[],
                    }
                }
            }
            Self::Shape => tool!("Shapes", "a freehand shape or line", "Spikes", LINE_TYPE),
            Self::Speed => tool!("Speed Shapes", "thrown ahead of the hand", "Speed", LINE_TYPE),
            Self::Ink => tool!("Ink", "follows the weight of the hand", "Width", &[]),
            Self::Blot => tool!("Blots", "soft stains", "Size", &[]),
            Self::Shard => tool!("Shards", "angular splinters", "Size", &[]),
            Self::Type => tool!("Type Shapes", "scattered letters", "Size", &[]),
            Self::Web => tool!("Web", "threads between near points", "Reach", &[]),
            Self::Roots => tool!("Roots", "branches that grow", "Size", &[]),
            Self::Bristle => tool!("Dry Brush", "hairs that run out of ink", "Width", &[]),
            Self::Mic => tool!("Mic Shapes", "a line shaken by sound", "Height", LINE_TYPE),
            Self::Brush => plain!(
                "Brush",
                "round and plain",
                WIDE,
                &[Switch { options: &["Even", "Pressed"], rest: 0 }]
            ),
            Self::Line => plain!("Line", "straight, from end to end", WIDE, &[]),
            Self::Rectangle => plain!(
                "Rectangle",
                "from corner to corner",
                &[knob("Round", 0.0, 1.0, 0.0, Linear), knob("Chaos", 0.0, 1.0, 0.0, Linear)],
                &[]
            ),
            Self::Ellipse => plain!(
                "Ellipse",
                "round, or 3 to 12 sides",
                &[knob("Sides", 3.0, 13.0, 13.0, Whole), knob("Chaos", 0.0, 1.0, 0.0, Linear)],
                &[]
            ),
            Self::Fill => plain!("Fill", "what the hand goes round", &[], &[]),
            Self::Mirror => affect!(
                "Mirror",
                "left and right, top and bottom",
                &[],
                &[Switch { options: &["X", "Y", "XY"], rest: 0 }]
            ),
            Self::Kaleidoscope => affect!(
                "Kaleidoscope",
                "turns around the center",
                &[knob("Folds", 1.0, 16.0, 6.0, Whole), knob("Turn", -180.0, 180.0, 0.0, Linear)],
                &[]
            ),
            Self::Echo => affect!(
                "Echo",
                "copies receding to the center",
                &[
                    knob("Copies", 0.0, 8.0, 4.0, Whole),
                    knob("Shrink", 0.5, 1.2, 0.86, Linear),
                    knob("Fade", 0.2, 1.0, 0.72, Linear),
                    knob("Turn", -45.0, 45.0, 0.0, Linear),
                ],
                &[]
            ),
            Self::Displace => affect!(
                "Displace",
                "bent by a slow field",
                &[
                    knob("Amount", 0.0, 1.0, 0.4, Linear),
                    fixed("Scale", 0.2, 5.0, 1.0, Exponential),
                    fixed(FLOW, 0.0, 2.0, 0.2, Square)
                ],
                &[]
            ),
            Self::Glitch => affect!(
                "Glitch",
                "slices out of place",
                &[knob("Amount", 0.0, 1.0, 0.4, Linear), fixed(FLOW, 0.0, 12.0, 3.0, Square)],
                &[]
            ),
            Self::Gradient => affect!(
                "Gradient",
                "ink that runs out",
                &[knob("Amount", 0.0, 1.0, 1.0, Linear), knob("Angle", 0.0, 360.0, 90.0, Linear)],
                &[Switch { options: &["Chance", "Angle"], rest: 0 }]
            ),
            Self::Switcher => affect!(
                "Color Switcher",
                "each shape wanders",
                &[knob("Amount", 0.0, 1.0, 0.4, Linear)],
                &[]
            ),
            Self::Colour => affect!(
                "Color",
                "a color to turn",
                &[
                    knob("Hue", 0.0, 360.0, 210.0, Linear),
                    knob("Depth", 0.0, 1.0, 0.7, Linear),
                    knob("Light", 0.0, 1.0, 0.5, Linear),
                ],
                &[]
            ),
            Self::Move => affect!(
                "Move",
                "shift, scale and turn",
                &[
                    knob("X", -300.0, 300.0, 0.0, Linear),
                    knob("Y", -300.0, 300.0, 0.0, Linear),
                    knob("Scale", 0.1, 10.0, 1.0, Exponential),
                    knob("Turn", -180.0, 180.0, 0.0, Linear),
                ],
                &[Switch { options: &["Itself", "Center"], rest: 0 }]
            ),
            Self::Vca => affect!(
                "VCA",
                "how much gets through",
                &[knob("Level", 0.0, 1.0, 1.0, Linear)],
                &[Switch { options: &["Fade", "Cut"], rest: 0 }]
            ),
            Self::Mixer => {
                const {
                    &Spec {
                        name: "Mixer",
                        about: "four inks into one",
                        group: Group::Affect,
                        knobs: &[
                            knob("1", 0.0, 1.0, 1.0, Linear),
                            knob("2", 0.0, 1.0, 1.0, Linear),
                            knob("3", 0.0, 1.0, 1.0, Linear),
                            knob("4", 0.0, 1.0, 1.0, Linear),
                        ],
                        switches: &[],
                        inputs: &[
                            port("1", Signal::Ink),
                            port("2", Signal::Ink),
                            port("3", Signal::Ink),
                            port("4", Signal::Ink),
                        ],
                        outputs: INK_OUT,
                    }
                }
            }
            Self::Lfo => control!(
                "LFO",
                "a slow wave",
                &[
                    fixed("Rate", 0.1, 20.0, 1.5, Exponential),
                    knob("Phase", 0.0, 1.0, 0.0, Linear),
                    fixed(FLOW, -4.0, 4.0, 0.5, Linear)
                ],
                &[Switch { options: &["Sine", "Tri", "Saw", "Square"], rest: 0 }, CLOCK]
            ),
            Self::Sequencer => control!(
                "Sequencer",
                "eight steps in a loop",
                &[
                    fixed("1", -1.0, 1.0, -1.0, Linear),
                    fixed("2", -1.0, 1.0, 0.2, Linear),
                    fixed("3", -1.0, 1.0, -0.4, Linear),
                    fixed("4", -1.0, 1.0, 1.0, Linear),
                    fixed("5", -1.0, 1.0, -0.8, Linear),
                    fixed("6", -1.0, 1.0, 0.5, Linear),
                    fixed("7", -1.0, 1.0, 0.0, Linear),
                    fixed("8", -1.0, 1.0, 0.8, Linear),
                    fixed("Rate", 0.5, 40.0, 8.0, Exponential),
                    fixed("Steps", 1.0, 8.0, 8.0, Whole),
                    fixed(FLOW, -16.0, 16.0, 4.0, Linear),
                ],
                &[Switch { options: &["Step", "Glide"], rest: 0 }, CLOCK]
            ),
            Self::Chance => control!(
                "Chance",
                "sample and hold, with a seed",
                &[fixed("Rate", 0.5, 40.0, 6.0, Exponential), fixed(FLOW, 0.0, 16.0, 2.0, Square)],
                &[Switch { options: &["Step", "Glide"], rest: 0 }, CLOCK]
            ),
            Self::Terrain => control!(
                "Terrain",
                "depends on where, not when",
                &[
                    fixed("Scale", 10.0, 800.0, 150.0, Exponential),
                    fixed(FLOW, 0.0, 4.0, 0.5, Square)
                ],
                &[]
            ),
            Self::Envelope => control!(
                "Envelope",
                "rises and falls with each stroke",
                &[
                    fixed("Attack", 0.01, 5.0, 0.2, Exponential),
                    fixed("Decay", 0.05, 10.0, 1.0, Exponential),
                    fixed(FLOW, 0.0, 4.0, 0.5, Square),
                ],
                // A pulse leaves the start of the stroke and runs along it.
                &[Switch { options: &["Stroke", "Pulse"], rest: 0 }]
            ),
            Self::Sound => control!("Sound", "how loud the input is", &[], &[]),
            Self::Track => {
                const {
                    &Spec {
                        name: "Track",
                        about: "the music, part by part",
                        group: Group::Control,
                        knobs: &[
                            fixed("Decay", 0.03, 2.0, 0.35, Exponential),
                            fixed("Spread", 0.05, 20.0, 1.0, Exponential),
                        ],
                        switches: &[Switch { options: &["Together", "Stroke", "Length"], rest: 0 }],
                        inputs: &[],
                        outputs: &[
                            port("Level", Signal::Control),
                            port("Kick", Signal::Control),
                            port("Bass", Signal::Control),
                            port("Mids", Signal::Control),
                            port("Hats", Signal::Control),
                            port("Highs", Signal::Control),
                        ],
                    }
                }
            }
            Self::Combine => {
                const {
                    &Spec {
                        name: "Combine",
                        about: "two controls into one",
                        group: Group::Control,
                        knobs: &[],
                        switches: &[Switch { options: &["Add", "Times", "Max", "Min"], rest: 0 }],
                        inputs: &[port("A", Signal::Control), port("B", Signal::Control)],
                        outputs: CONTROL_OUT,
                    }
                }
            }
        }
    }
}
