//! MIDI controllers: what their knobs and keys play in the live view. And the clocks of
//! other machines, which come the same way.
//!
//! Which control plays what is kept for the person, not in the drawing: the same
//! controller goes with all of them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiInputConnection};
use nigredo::clock::{Follower, Pulse};
use nigredo::dial::DIALS;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Something on a controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Control {
    /// A knob or a fader.
    Turn { channel: u8, number: u8 },
    /// A key or a pad.
    Key { channel: u8, note: u8 },
    /// The wheel or the faders that go by finer steps.
    Bend { channel: u8 },
}

impl Control {
    pub fn name(self) -> String {
        match self {
            Self::Turn { number, .. } => format!("CC {number}"),
            Self::Key { note, .. } => format!("Note {note}"),
            Self::Bend { channel } => format!("Bend {}", channel + 1),
        }
    }
}

/// What a control can play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Touch {
    Dial(u8),
    /// By their place, as with the keys of the keyboard.
    Pad(u8),
    Scene(u8),
    /// Shows a pad alone.
    Solo(u8),
    Tap,
    Black,
    Loop,
    UndoTurn,
    Record,
}

impl Touch {
    /// What is taught next: often the whole row is.
    fn next(self, pads: usize, scenes: usize) -> Option<Self> {
        let after = |i: u8, count: usize| Some(i + 1).filter(|i| usize::from(*i) < count);
        match self {
            Self::Dial(i) => after(i, DIALS).map(Self::Dial),
            Self::Pad(i) => after(i, pads).map(Self::Pad),
            Self::Scene(i) => after(i, scenes).map(Self::Scene),
            Self::Solo(i) => after(i, pads).map(Self::Solo),
            _ => None,
        }
    }
}

/// Reads a message: which control, and how far it is, from 0 to 1.
fn read(bytes: &[u8]) -> Option<(Control, f32)> {
    let &[status, a, b] = bytes else {
        return None;
    };
    let channel = status & 15;
    let far = f32::from(b.min(127)) / 127.0;
    match status >> 4 {
        8 => Some((Control::Key { channel, note: a }, 0.0)),
        9 => Some((Control::Key { channel, note: a }, far)),
        11 => Some((Control::Turn { channel, number: a }, far)),
        14 => {
            let fine = u16::from(b.min(127)) << 7 | u16::from(a.min(127));
            Some((Control::Bend { channel }, f32::from(fine) / 16383.0))
        }
        _ => None,
    }
}

/// Reads what a clock says.
fn read_clock(bytes: &[u8]) -> Option<Pulse> {
    match *bytes {
        [0xf8] => Some(Pulse::Tick),
        [0xfa] => Some(Pulse::Start),
        [0xfb] => Some(Pulse::Continue),
        [0xfc] => Some(Pulse::Stop),
        // In sixteenths, four to a beat.
        [0xf2, low, high] => {
            let sixteenths = u16::from(high & 127) << 7 | u16::from(low & 127);
            Some(Pulse::Place(f64::from(sixteenths) / 4.0))
        }
        _ => None,
    }
}

/// Something that came in.
enum Heard {
    Control(Control, f32),
    /// From whom, and when.
    Clock(Arc<str>, Pulse, Instant),
}

fn listen(bytes: &[u8], name: &Arc<str>) -> Option<Heard> {
    if let Some(pulse) = read_clock(bytes) {
        return Some(Heard::Clock(name.clone(), pulse, Instant::now()));
    }
    read(bytes).map(|(control, far)| Heard::Control(control, far))
}

/// What the controllers ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    /// A knob is at `now`, and was at `before`.
    Turn {
        dial: usize,
        before: Option<f32>,
        now: f32,
    },
    Press(Touch),
}

/// Which control plays what, and where they all are.
#[derive(Default)]
struct Desk {
    plays: Vec<(Control, Touch)>,
    was: HashMap<Control, f32>,
    /// What waits for a control, while one is taught.
    wanted: Option<Touch>,
    /// The control that was just taught. It may still be moving.
    just: Option<Control>,
}

impl Desk {
    fn play(&mut self, control: Control, now: f32) -> Option<Deed> {
        let before = self.was.insert(control, now);
        let touch = self.plays.iter().find(|(c, _)| *c == control)?.1;
        if let Touch::Dial(i) = touch {
            return Some(Deed::Turn { dial: usize::from(i), before, now });
        }
        let down = match control {
            Control::Key { .. } => now > 0.0,
            // Some pads send this instead of notes.
            _ => now >= 0.5 && before.is_none_or(|b| b < 0.5),
        };
        down.then_some(Deed::Press(touch))
    }

    /// Whether this control has just been given what was wanted.
    fn learn(&mut self, control: Control, now: f32, pads: usize, scenes: usize) -> bool {
        self.was.insert(control, now);
        let Some(touch) = self.wanted else {
            return false;
        };
        // A key has no way to turn a knob.
        let fits = !matches!((touch, control), (Touch::Dial(_), Control::Key { .. }));
        let released = matches!(control, Control::Key { .. }) && now == 0.0;
        if !fits || released || self.just == Some(control) {
            return false;
        }
        self.plays.retain(|(c, t)| *c != control && *t != touch);
        self.plays.push((control, touch));
        self.just = Some(control);
        self.wanted = touch.next(pads, scenes);
        true
    }
}

pub struct Midi {
    input: Option<MidiInput>,
    /// The controllers that it listens to, by number and by name.
    ears: Vec<(String, Arc<str>, MidiInputConnection<()>)>,
    sender: Sender<Heard>,
    heard: Receiver<Heard>,
    looked: Option<Instant>,
    desk: Desk,
    /// The machines that send a clock.
    clocks: Vec<(Arc<str>, Follower)>,
    /// The one that is followed, by its name.
    leader: Option<String>,
    /// All the times are counted from here.
    born: Instant,
    /// Controls are being taught, and play nothing meanwhile.
    pub teaches: bool,
}

/// How often it looks for a controller that was just plugged in.
const LOOK: Duration = Duration::from_secs(2);

/// What plays what.
const CONTROLS: &str = "controls.json";
/// The clock that is followed.
const LEADER: &str = "clock.json";

fn path(name: &str) -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("nigredo").join(name))
}

fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    let said = path(name).and_then(|p| std::fs::read(p).ok());
    said.and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default()
}

fn save(name: &str, what: &impl Serialize) {
    let Some(path) = path(name) else {
        return;
    };
    let _ = path.parent().map(std::fs::create_dir_all);
    if let Ok(text) = serde_json::to_vec(what) {
        // Without it, it is only forgotten at the end.
        let _ = std::fs::write(path, text);
    }
}

impl Midi {
    pub fn new() -> Self {
        let (sender, heard) = channel();
        Self {
            input: MidiInput::new("nigredo").ok(),
            ears: Vec::new(),
            sender,
            heard,
            looked: None,
            desk: Desk { plays: load(CONTROLS), ..Desk::default() },
            clocks: Vec::new(),
            leader: load(LEADER),
            born: Instant::now(),
            teaches: false,
        }
    }

    /// The controllers that are there.
    pub fn names(&self) -> Vec<&str> {
        self.ears.iter().map(|e| &*e.1).collect()
    }

    /// Listens to what was plugged in, and forgets what was unplugged.
    fn look(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let Some(input) = &self.input else {
            return;
        };
        let ports = input.ports();
        self.ears.retain(|(id, ..)| ports.iter().any(|p| p.id() == *id));
        for port in ports {
            let id = port.id();
            let Ok(name) = input.port_name(&port) else {
                continue;
            };
            // Linux has one that only gives back what programs send to it.
            if name.starts_with("Midi Through") || self.ears.iter().any(|e| e.0 == id) {
                continue;
            }
            let Ok(mut ear) = MidiInput::new("nigredo") else {
                continue;
            };
            ear.ignore(Ignore::SysexAndActiveSense);
            let name: Arc<str> = name.into();
            let (sender, from) = (self.sender.clone(), name.clone());
            let hear = move |_: u64, bytes: &[u8], (): &mut ()| {
                if let Some(heard) = listen(bytes, &from) {
                    let _ = sender.send(heard);
                }
            };
            if let Ok(ear) = ear.connect(&port, "nigredo live", hear, ()) {
                self.ears.push((id, name, ear));
            }
        }
    }

    /// What the controllers have asked for since the last time.
    pub fn take(&mut self, pads: usize, scenes: usize) -> Vec<Deed> {
        self.look();
        let mut deeds = Vec::new();
        let mut taught = false;
        while let Ok(heard) = self.heard.try_recv() {
            let (control, now) = match heard {
                Heard::Control(control, now) => (control, now),
                Heard::Clock(name, pulse, at) => {
                    let at = at.duration_since(self.born).as_secs_f64();
                    self.hear_clock(name, pulse, at);
                    continue;
                }
            };
            if self.teaches {
                taught |= self.desk.learn(control, now, pads, scenes);
            } else {
                deeds.extend(self.desk.play(control, now));
            }
        }
        if taught {
            save(CONTROLS, &self.desk.plays);
        }
        deeds
    }

    fn hear_clock(&mut self, name: Arc<str>, pulse: Pulse, at: f64) {
        let i = self.clocks.iter().position(|(n, _)| *n == name).unwrap_or_else(|| {
            self.clocks.push((name, Follower::default()));
            self.clocks.len() - 1
        });
        self.clocks[i].1.hear(pulse, at);
    }

    fn now(&self) -> f64 {
        self.born.elapsed().as_secs_f64()
    }

    /// The machines whose clock is heard now.
    pub fn clocks(&self) -> Vec<&str> {
        let now = self.now();
        self.clocks.iter().filter(|(_, f)| f.is_heard(now)).map(|(n, _)| &**n).collect()
    }

    /// The machine to follow, heard or not.
    pub fn leader(&self) -> Option<&str> {
        self.leader.as_deref()
    }

    pub fn lead(&mut self, name: Option<String>) {
        self.leader = name;
        save(LEADER, &self.leader);
    }

    fn led(&mut self) -> Option<&mut Follower> {
        let leader = self.leader.as_deref()?;
        self.clocks.iter_mut().find(|(n, _)| **n == *leader).map(|(_, f)| f)
    }

    /// The beat and the tempo of the machine that is followed, while it is heard.
    pub fn beat(&mut self, beat: f64) -> Option<(f64, f32)> {
        let now = self.now();
        self.led()?.read(now, beat)
    }

    /// The hand has beaten time: it is this beat.
    pub fn align(&mut self, beat: f64) {
        let now = self.now();
        if let Some(clock) = self.led() {
            clock.align(now, beat);
        }
    }

    pub fn toggle_teaching(&mut self) {
        self.teaches = !self.teaches;
        (self.desk.wanted, self.desk.just) = (None, None);
    }

    /// Waits for a control for this. Asked twice, it forgets the one it had.
    pub fn want(&mut self, touch: Touch) {
        self.desk.just = None;
        if self.desk.wanted == Some(touch) {
            self.desk.wanted = None;
            self.desk.plays.retain(|(_, t)| *t != touch);
            save(CONTROLS, &self.desk.plays);
        } else {
            self.desk.wanted = Some(touch);
        }
    }

    pub fn wanted(&self) -> Option<Touch> {
        self.desk.wanted
    }

    pub fn control(&self, touch: Touch) -> Option<Control> {
        self.desk.plays.iter().find(|(_, t)| *t == touch).map(|(c, _)| *c)
    }

    /// Where the control of a knob is, if it has moved.
    pub fn place(&self, dial: usize) -> Option<f32> {
        self.desk.was.get(&self.control(Touch::Dial(dial as u8))?).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOB: Control = Control::Turn { channel: 0, number: 21 };
    const KEY: Control = Control::Key { channel: 9, note: 36 };

    #[test]
    fn messages_are_read() {
        assert_eq!(read(&[0xb0, 21, 127]), Some((KNOB, 1.0)));
        assert_eq!(read(&[0x99, 36, 0]), Some((KEY, 0.0)));
        assert_eq!(read(&[0x89, 36, 64]), Some((KEY, 0.0)));
        assert_eq!(read(&[0xe2, 127, 127]), Some((Control::Bend { channel: 2 }, 1.0)));
        assert_eq!(read(&[0xf8]), None);
        assert_eq!(read(&[]), None);
    }

    #[test]
    fn a_clock_is_not_a_control() {
        assert_eq!(read_clock(&[0xf8]), Some(Pulse::Tick));
        assert_eq!(read_clock(&[0xfa]), Some(Pulse::Start));
        assert_eq!(read_clock(&[0xf2, 2, 1]), Some(Pulse::Place(32.5)));
        assert_eq!(read_clock(&[0xb0, 21, 127]), None);
        assert_eq!(read(&[0xf2, 2, 1]), None);
    }

    #[test]
    fn a_row_of_knobs_is_taught_in_one_go() {
        let mut desk = Desk { wanted: Some(Touch::Dial(6)), ..Desk::default() };
        // A key cannot turn a knob, and a knob sends many messages on its way.
        assert!(!desk.learn(KEY, 1.0, 0, 0));
        assert!(desk.learn(KNOB, 0.1, 0, 0));
        assert!(!desk.learn(KNOB, 0.2, 0, 0));
        assert_eq!(desk.wanted, Some(Touch::Dial(7)));
        let other = Control::Turn { channel: 0, number: 22 };
        assert!(desk.learn(other, 0.5, 0, 0));
        assert_eq!(desk.wanted, None);
        assert_eq!(desk.plays, vec![(KNOB, Touch::Dial(6)), (other, Touch::Dial(7))]);
        assert_eq!(desk.play(KNOB, 0.3), Some(Deed::Turn { dial: 6, before: Some(0.2), now: 0.3 }));
    }

    #[test]
    fn a_control_plays_one_thing_and_a_key_plays_when_it_goes_down() {
        let mut desk = Desk { wanted: Some(Touch::Pad(0)), ..Desk::default() };
        assert!(desk.learn(KEY, 1.0, 1, 0) && !desk.learn(KEY, 0.0, 1, 0));
        desk.wanted = Some(Touch::Black);
        desk.just = None;
        assert!(desk.learn(KEY, 1.0, 1, 0));
        assert_eq!(desk.plays, vec![(KEY, Touch::Black)]);
        assert_eq!(desk.play(KEY, 0.8), Some(Deed::Press(Touch::Black)));
        assert_eq!(desk.play(KEY, 0.0), None);
        // A pad that sends the messages of a knob.
        desk.plays = vec![(KNOB, Touch::Tap)];
        assert_eq!(desk.play(KNOB, 1.0), Some(Deed::Press(Touch::Tap)));
        assert_eq!(desk.play(KNOB, 0.9), None);
        assert_eq!(desk.play(KNOB, 0.0), None);
        assert_eq!(desk.play(KNOB, 1.0), Some(Deed::Press(Touch::Tap)));
    }
}
