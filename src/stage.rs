//! Live: each layer or group is a pad that starts and stops on the beat, in front of
//! people, on a second window.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use eframe::egui::{
    Align, Align2, Color32, Context, CursorIcon, Event, FontId, Id, Key, Layout, Modifiers, Order,
    PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, Response, RichText, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, UiBuilder,
    ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2,
};
use nigredo::dial::{DIALS, Dial, Follow, LINKS, Link, Turns};
use nigredo::effect::Lens;
use nigredo::geometry::{Bounds, Point, pt};
use nigredo::live::{Light, Pad, Scene, Show, beats};
use nigredo::render::View;
use nigredo::set::Recorder;
use nigredo::timeline::{Target, Way};
use nigredo::track::Part;
use nigredo::{Again, Clock, Drawing, Mark, Placed};

use crate::app::App;
use crate::effects::{Subject, push, said};
use crate::gpu::{self, Gpu, Ink, Plate};
use crate::icons;
use crate::layers::{Named, name_field};
use crate::loops::{Baker, Sketcher, Take, Unpacker};
use crate::midi::{Deed, Midi, Touch};
use crate::rack::{arc, needle, turn};
use crate::theme::{PRESSED, skin};
use crate::toolbar::{item, label, menu_frame, slider};

/// A pad, with the loop that it plays.
struct Reel {
    take: Arc<Take>,
    /// What it will be once enough of it is drawn.
    next: Option<Arc<Take>>,
    /// What it was before, to go back to it at once. The first one stays.
    past: Vec<Arc<Take>>,
    /// The one whose frame the graphics card has.
    held: Option<Arc<Take>>,
    /// The last frame asked for, and the one that the graphics card has.
    asked: Option<(usize, usize)>,
    /// A frame is being unpacked.
    waits: bool,
    small: Option<(TextureHandle, usize, usize)>,
}

/// How many former loops a pad keeps.
const PAST: usize = 5;
/// From this part of its frames on, a loop takes the place of another on stage.
const FLUID: f32 = 0.5;

impl Reel {
    fn new(take: Arc<Take>) -> Self {
        let (next, held, asked, small) = (None, None, None, None);
        Self { take, next, past: Vec::new(), held, asked, waits: false, small }
    }

    /// Plays another loop, and keeps the one that it played.
    fn turn_to(&mut self, take: Arc<Take>) {
        let old = std::mem::replace(&mut self.take, take);
        if old.share() >= FLUID {
            self.past.push(old);
            if self.past.len() > PAST {
                self.past.remove(1);
            }
        }
    }

    /// Finds the loop that is the nearest to what the pad is now, and says what has
    /// to be drawn. Marks that come after the others are sketched meanwhile.
    fn follow(&mut self, only: Drawing, view: View, size: [u32; 2]) {
        let fits = |t: &Take| t.view == view && t.drawing.clock == only.clock;
        let is = |t: &Take| fits(t) && t.drawing.is_same(&only);
        let leads = |t: &Take| fits(t) && only.follows(&t.drawing);
        if is(self.latest()) {
            return;
        }
        if is(&self.take) {
            self.next = None;
            return;
        }
        if let Some(k) = self.past.iter().position(|t| is(t)) {
            let old = self.past.remove(k);
            self.next = None;
            self.turn_to(old);
            return;
        }
        // While the hand goes on, what is being drawn is drawn to its end: it would
        // never be there otherwise.
        if !self.next.as_ref().is_some_and(|t| leads(t)) {
            if !leads(&self.take) {
                let count = |t: &Take| t.drawing.placed().count();
                let known = self.past.iter().enumerate().filter(|(_, t)| leads(t));
                if let Some(k) = known.max_by_key(|(_, t)| count(t)).map(|(k, _)| k) {
                    let old = self.past.remove(k);
                    self.turn_to(old);
                }
            }
            self.next = Some(Take::new(only, view, size));
        }
    }
    fn latest(&self) -> &Arc<Take> {
        self.next.as_ref().unwrap_or(&self.take)
    }
}

/// Which frame of which loop this is. A loop is known by its address.
fn mark_of(take: &Arc<Take>, i: usize) -> (usize, usize) {
    (Arc::as_ptr(take) as usize, i)
}

/// The window that people see.
struct Output {
    full: bool,
    /// The display it was sent to.
    display: Option<usize>,
}

pub struct Live {
    pub show: Show,
    reels: HashMap<Pad, Reel>,
    baker: Baker,
    unpacker: Unpacker<(Pad, usize)>,
    sketcher: Sketcher<Pad>,
    /// The pads that have a sketch on the card, and those that wait for one.
    sketched: HashSet<Pad>,
    sketching: HashSet<Pad>,
    looper: Looper,
    /// Writes the set down.
    pub recorder: Option<Recorder>,
    /// Where the hand has put the knobs, and where they are on their way there.
    asked: Turns,
    turns: Turns,
    /// Where they are once the sound has turned them.
    played: Turns,
    /// Listens to the room.
    pub hears: bool,
    /// The knob whose menu is open, and whose knobs it shows.
    picking: Option<(usize, Option<Source>)>,
    midi: Midi,
    output: Option<Output>,
    black: bool,
    /// How bright it is, on the way to black or back.
    light: f32,
    /// Coarser, for a slower machine.
    draft: bool,
    last: Instant,
    /// What people see, and what the one who plays sees.
    seen: Option<(TextureId, TextureId)>,
    /// Frames in a second, over the last ones.
    pace: f32,
    height: f32,
    /// What the keys of the pads say on this keyboard.
    caps: HashMap<Key, Key>,
    pub problem: Option<String>,
}

const HEIGHT: f32 = 318.0;
const HEAD: f32 = 36.0;
const SCENES: f32 = 36.0;
/// How wide the looper is, beside the scenes.
const LOOPER: f32 = 468.0;
/// How wide the knobs are, beside the pads, and each of them.
const KNOBS: f32 = 328.0;
const KNOB: (f32, f32) = (78.0, 88.0);

/// The keys of the pads by their place, as they are on an American keyboard.
const KEYS: [Key; 19] = [
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::T,
    Key::Y,
    Key::U,
    Key::I,
    Key::O,
    Key::P,
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::G,
    Key::H,
    Key::J,
    Key::K,
    Key::L,
];
const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

/// What a French keyboard has at the places of these keys, before one is pressed.
fn caps() -> HashMap<Key, Key> {
    let speaks = ["LC_ALL", "LANG"].iter().find_map(|v| std::env::var(v).ok());
    if speaks.is_some_and(|l| l.starts_with("fr_FR")) {
        [(Key::Q, Key::A), (Key::W, Key::Z), (Key::A, Key::Q)].into()
    } else {
        HashMap::new()
    }
}

impl Live {
    pub fn new(tempo: f32) -> Self {
        Self {
            show: Show::new(tempo),
            reels: HashMap::new(),
            baker: Baker::new(),
            unpacker: Unpacker::new(),
            sketcher: Sketcher::new(),
            sketched: HashSet::new(),
            sketching: HashSet::new(),
            looper: Looper { on: false, every: None, fades: Some(4.0), pass: None },
            recorder: None,
            asked: [None; DIALS],
            turns: [None; DIALS],
            played: [None; DIALS],
            hears: false,
            picking: None,
            midi: Midi::new(),
            output: None,
            black: false,
            light: 1.0,
            draft: false,
            last: Instant::now(),
            seen: None,
            pace: 60.0,
            height: HEIGHT,
            caps: caps(),
            problem: None,
        }
    }

    pub fn area(&self, table: Rect) -> Rect {
        let height = self.height.min(table.height() - 120.0);
        table.with_min_y(table.bottom() - height)
    }

    /// The size of the picture: as large as a projector shows, in the shape of the
    /// sheet.
    fn size(&self, place: Bounds) -> [u32; 2] {
        let (w, h) = (place.x1 - place.x0, place.y1 - place.y0);
        let [long, short] = if self.draft { [1280.0, 720.0] } else { [1920.0, 1080.0] };
        let by = f32::min(long / w.max(h), short / w.min(h));
        [w, h].map(|v| ((v * by).round() as u32).max(16))
    }

    /// Finds what has changed in the drawing, and has its loops made again.
    fn follow(&mut self, d: &Drawing, length: f32, view: View, size: [u32; 2]) {
        let pads = d.pads();
        self.show.keep(&pads);
        self.reels.retain(|p, _| pads.contains(p));
        for pad in pads {
            let mut only = d.only(pad);
            only.clock = Clock { now: 0.0, length: length * d.times_of(pad, length) as f32 };
            match self.reels.get_mut(&pad) {
                Some(reel) if reel.take.size == size => reel.follow(only, view, size),
                _ => {
                    self.reels.insert(pad, Reel::new(Take::new(only, view, size)));
                }
            }
        }
        for (pad, reel) in &mut self.reels {
            let on = self.show.light(*pad) != Light::Off;
            // On stage, the old loop stays until the new one is as fluid, or nearly.
            if !on {
                reel.held = None;
            }
            // One that is off is soon there: its marks are sketched until then.
            let ready = |t: &Arc<Take>| t.share() >= if on { FLUID } else { 0.01 };
            if let Some(next) = reel.next.take_if(|t| ready(t)) {
                reel.turn_to(next);
            }
            for take in reel.next.iter().chain([&reel.take]) {
                take.on.store(on, Ordering::Relaxed);
            }
        }
        // The new one of two comes first: the other plays with what it has.
        let mut wanted: Vec<Arc<Take>> = Vec::new();
        for pad in d.pads() {
            wanted.extend(self.reels.get(&pad).map(|r| r.latest().clone()));
        }
        self.baker.want(wanted);
    }

    /// The marks that the loop of a pad does not have yet, if that is all that has
    /// changed.
    fn fresh(&self, d: &Drawing, pad: Pad, wet: Option<&Mark>) -> Option<Drawing> {
        let reel = self.reels.get(&pad)?;
        let take = reel.held.as_ref().unwrap_or(&reel.take);
        let mut only = d.only(pad);
        only.clock = take.drawing.clock;
        // Marks that went are still in it, for a moment.
        let more = only.follows(&take.drawing);
        for (layer, old) in only.layers.iter_mut().zip(&take.drawing.layers) {
            if more {
                layer.marks.drain(..old.marks.len());
            } else {
                layer.marks.clear();
            }
        }
        if let Some(wet) = wet.filter(|w| !w.samples.is_empty()) {
            let mine = d.layers_of(pad).iter().position(|i| *i == d.active)?;
            // Under the hand it is whole: it loops once it is let go.
            let mark = Arc::new(Mark { again: None, place: None, twin: None, ..wet.clone() });
            only.layers.get_mut(mine)?.marks.push(Placed { id: d.next_id(), maker: None, mark });
        }
        only.layers.iter().any(|l| !l.marks.is_empty()).then_some(only)
    }

    /// The hand beats time. While another clock is followed, it only says which beat it
    /// is.
    fn tap(&mut self, at: f64) {
        self.show.tap(at);
        self.midi.align(self.show.beat());
    }

    /// Brings the knobs nearer to where they are asked to be: a controller goes by
    /// steps, which must not be seen.
    fn glide(&mut self, d: &Drawing, seconds: f64) {
        let share = 1.0 - (-seconds / 0.04).exp() as f32;
        for (i, (now, asked)) in self.turns.iter_mut().zip(self.asked).enumerate() {
            let rest = d.rest_of(i);
            let goal = asked.or(rest).filter(|_| rest.is_some());
            let Some((goal, from)) = goal.zip(now.or(rest)) else {
                *now = None;
                continue;
            };
            let next = from + (goal - from) * share;
            let there = (goal - next).abs() < 5e-4;
            *now = if there { asked } else { Some(next) };
        }
    }

    /// A control of a controller has moved. It takes the knob when it meets it: the
    /// picture never jumps.
    fn turn(&mut self, d: &Drawing, i: usize, before: Option<f32>, now: f32) {
        let Some(at) = self.asked[i].or(d.rest_of(i)) else {
            return;
        };
        if meets(at, before, now) {
            self.asked[i] = Some(now);
        }
    }

    /// Has all the loops made again.
    pub fn forget_loops(&mut self) {
        self.reels.clear();
    }

    /// How many beats a pad has played, or would have if it had begun with the clock.
    fn since(&self, pad: Pad) -> f64 {
        self.show.pose(pad).map_or(self.show.beat(), |(_, since)| since)
    }
}

/// How near a control has to be to a knob to take it.
const NEAR: f32 = 0.04;

/// Whether a control that goes from here to there meets a knob on its way.
fn meets(knob: f32, before: Option<f32>, now: f32) -> bool {
    let near = |v: f32| (v - knob).abs() < NEAR;
    near(now) || before.is_some_and(|v| near(v) || (v - knob) * (now - knob) <= 0.0)
}

/// Where the knobs of a menu are.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Pad(Pad),
    /// An effect of the whole sheet, by its number.
    Effect(u32),
}

/// The point of a pad that is seen at this one, while knobs move the pad: the ink
/// comes under the hand. What the sound does is left out: a line would shake with it.
pub fn beneath(app: &App, p: Point) -> Point {
    let Some(live) = &app.live else {
        return p;
    };
    let b = app.place();
    let size = (b.x1 - b.x0, b.y1 - b.y0);
    let middle = pt((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    let pose = app.drawing.held(&live.turns, under_hand(&app.drawing), 1.0);
    pose.placement(middle, size).map_or(p, |placement| placement.undo(p))
}

/// What makes the gestures of the hand come back.
struct Looper {
    on: bool,
    /// After how many beats, or `None` for the whole loop.
    every: Option<u32>,
    /// How many beats they take to fade, or `None` to stay until they begin again.
    fades: Option<f32>,
    /// The turn of the last gesture: its pad, which one, and its number.
    pass: Option<(Pad, i64, u32)>,
}

/// The pad that the hand draws on.
pub fn under_hand(d: &Drawing) -> Pad {
    let layer = &d.layers[d.active];
    layer.group.map_or(Pad::Layer(layer.id), Pad::Group)
}

/// How the mark that the hand begins now comes back, if it does.
pub fn again(app: &mut App) -> Option<Again> {
    let (length, round) = app.stage_loop();
    let d = &app.drawing;
    let live = app.live.as_mut().filter(|l| l.looper.on)?;
    let pad = under_hand(d);
    let round = round * f64::from(d.times_of(pad, length));
    if live.show.light(pad) == Light::Off {
        // With nothing else on it, there is no reason to wait.
        let marks = d.layers_of(pad).into_iter().flat_map(|i| &d.layers[i].marks);
        if marks.into_iter().all(|p| p.mark.again.is_some()) {
            live.show.start_now(pad);
        }
    }
    let since = live.since(pad);
    let every = live.looper.every.map_or(round, f64::from).min(round);
    let times = (round / every).round().max(1.0);
    let turn = (since / round * times).floor() as i64;
    let pass = match live.looper.pass {
        Some((p, t, n)) if (p, t) == (pad, turn) => n,
        _ => last_pass(d).map_or(1, |n| n + 1),
    };
    live.looper.pass = Some((pad, turn, pass));
    Some(Again {
        at: (since / round).fract() as f32,
        pace: (f64::from(live.show.tempo) / 60.0 / round) as f32,
        times: times as u32,
        fades: live.looper.fades.map(|f| f / round as f32),
        pass,
    })
}

/// What to say when only the one who plays sees what the hand draws.
pub fn unseen(app: &App) -> Option<String> {
    let live = app.live.as_ref()?;
    let pad = under_hand(&app.drawing);
    let subject = match pad {
        Pad::Layer(_) => Subject::Layer,
        Pad::Group(id) => Subject::Group(id),
    };
    let name = subject.name(&app.drawing);
    (live.show.light(pad) == Light::Off)
        .then(|| format!("{name} is off: people will see this when you start it."))
}

/// The number of the last turn on the layer that the hand draws on.
fn last_pass(d: &Drawing) -> Option<u32> {
    d.layers[d.active].marks.iter().filter_map(|p| p.mark.again.map(|a| a.pass)).max()
}

impl App {
    pub fn toggle_live(&mut self) {
        let records = self.live.as_ref().is_some_and(|l| l.recorder.is_some());
        if records {
            self.toggle_recording();
        }
        if self.live.take().is_some() {
            self.surface = None;
            return;
        }
        if self.wet.is_some() {
            return;
        }
        self.settle();
        if self.rack_open {
            self.toggle_rack();
        }
        self.arrange.open = false;
        self.stop_film();
        self.note.clear();
        self.live = Some(Live::new(self.music.tempo));
        self.surface = None;
    }

    /// Computes what is on stage at this moment.
    pub fn perform(&mut self, ui: &Ui, frame: &mut eframe::Frame) {
        self.hear_controllers(ui.input(|i| i.time));
        let Some(mut live) = self.live.take() else {
            return;
        };
        if let Err(problem) = self.play_on(ui.ctx(), &mut live, frame) {
            live.problem = Some(problem);
        }
        self.live = Some(live);
        ui.ctx().request_repaint();
    }

    /// Does what the controllers ask for.
    fn hear_controllers(&mut self, time: f64) {
        let d = &self.drawing;
        let Some(live) = &mut self.live else {
            return;
        };
        let pads: Vec<Pad> = d.pads().into_iter().rev().collect();
        for deed in live.midi.take(pads.len(), d.scenes.len()) {
            let Some(live) = &mut self.live else {
                return;
            };
            match deed {
                Deed::Turn { dial, before, now } => live.turn(&self.drawing, dial, before, now),
                Deed::Press(Touch::Pad(i)) => {
                    if let Some(pad) = pads.get(usize::from(i)) {
                        live.show.press(*pad);
                    }
                }
                Deed::Press(Touch::Scene(i)) => {
                    if let Some(scene) = self.drawing.scenes.get(usize::from(i)) {
                        live.show.play(&present(&self.drawing, scene));
                    }
                }
                Deed::Press(Touch::Solo(i)) => {
                    if let Some(pad) = pads.get(usize::from(i)) {
                        live.show.toggle_solo(*pad, false);
                    }
                }
                Deed::Press(Touch::Tap) => live.tap(time),
                Deed::Press(Touch::Black) => live.black = !live.black,
                Deed::Press(Touch::Loop) => live.looper.on = !live.looper.on,
                Deed::Press(Touch::UndoTurn) => self.drop_loops(false),
                Deed::Press(Touch::Record) => self.toggle_recording(),
                Deed::Press(Touch::Dial(_)) => {}
            }
        }
    }

    fn play_on(
        &mut self,
        ctx: &Context,
        live: &mut Live,
        frame: &mut eframe::Frame,
    ) -> Result<(), String> {
        let place = self.place();
        let (length, round) = self.stage_loop();
        if self.gpu.is_none() {
            let gl = frame.gl().ok_or("The live view needs OpenGL.")?.clone();
            self.gpu = Some(Gpu::new(&gl, |t| frame.register_native_glow_texture(t))?);
        }
        let Some(gpu) = &mut self.gpu else {
            return Ok(());
        };
        let d = &self.drawing;
        let seconds = live.last.elapsed().as_secs_f64();
        live.last = Instant::now();
        // The program may have been asleep.
        match live.midi.beat(live.show.beat()) {
            Some((beat, tempo)) => live.show.follow(beat, tempo),
            None => live.show.advance(seconds.min(1.0)),
        }
        live.pace += (1.0 / seconds.max(1e-3) as f32 - live.pace) * 0.05;
        let (goal, step) = (f32::from(!live.black), seconds as f32 / 0.12);
        live.light += (goal - live.light).clamp(-step, step);
        live.glide(d, seconds);
        live.played = match &self.ear {
            Some(Ok(ear)) if live.hears => d.followed(&live.turns, &ear.parts()),
            _ => live.turns,
        };

        let size = live.size(place);
        let scale = size[0] as f32 / (place.x1 - place.x0);
        let view = View { origin: pt(place.x0, place.y0), scale, paper: None };
        if gpu.resize(size) {
            live.reels.values_mut().for_each(|r| (r.asked, r.waits) = (None, false));
        }
        live.follow(d, length, view, size);

        for ready in live.unpacker.done.try_iter() {
            let (pad, of) = ready.key;
            if let Some(reel) = live.reels.get_mut(&pad) {
                reel.waits = false;
                // One of a loop that was dropped meanwhile would jump back.
                if of == Arc::as_ptr(&reel.take) as usize {
                    gpu.take(Ink::Loop(pad), ready.area, &ready.pixels)?;
                    reel.held = Some(reel.take.clone());
                }
            }
        }
        // What is longer than the loop takes several of them.
        let rounds = |pad: Pad| round * f64::from(d.times_of(pad, length));
        // What is asked for now is shown at the next frame.
        let ahead = seconds.min(0.1) * f64::from(live.show.tempo) / 60.0;
        for (pad, reel) in &mut live.reels {
            let light = live.show.light(*pad);
            if light == Light::Off || reel.waits {
                continue;
            }
            let since = live.show.pose(*pad).map_or(0.0, |(_, since)| since + ahead);
            let Some(i) = reel.take.at(since / rounds(*pad)) else {
                continue;
            };
            let mark = mark_of(&reel.take, i);
            if reel.asked != Some(mark) {
                (reel.asked, reel.waits) = (Some(mark), true);
                live.unpacker.ask((*pad, mark.0), &reel.take, i);
            }
        }

        // What the hand makes comes at once, before it is in the loop.
        let mine = under_hand(d);
        for ready in live.sketcher.done.try_iter() {
            live.sketching.remove(&ready.key);
            gpu.take(Ink::Sketch(ready.key), ready.area, &ready.pixels)?;
            live.sketched.insert(ready.key);
        }
        for pad in d.pads() {
            let wet = self.wet.as_ref().filter(|_| pad == mine && !self.blind);
            // The others are seen once they are in their loops.
            let shows = pad == mine || live.show.light(pad) != Light::Off;
            let Some(only) = live.fresh(d, pad, wet).filter(|_| shows) else {
                live.sketched.remove(&pad);
                continue;
            };
            if live.sketching.insert(pad) {
                let length = length * d.times_of(pad, length) as f32;
                let now = (live.since(pad) / rounds(pad)).fract() as f32 * length;
                let clock = Clock { now, length };
                live.sketcher.ask(pad, Arc::new(only), view, size, clock);
            }
        }

        let mut plates = Vec::new();
        for pad in d.pads() {
            let Some((mut pose, _)) = live.show.pose(pad).filter(|_| !live.show.hides(pad)) else {
                continue;
            };
            let (opacity, blend) = match pad {
                Pad::Layer(_) => {
                    let layer = &d.layers[d.layers_of(pad)[0]];
                    // A line that moves it is in the loop already.
                    let lined = layer.lane(Target::Opacity).is_some();
                    (if lined { 1.0 } else { layer.opacity }, layer.blend)
                }
                Pad::Group(id) => {
                    d.group(id).map_or((1.0, Default::default()), |g| (g.opacity, g.blend))
                }
            };
            let held = d.held(&live.played, pad, opacity);
            pose.opacity *= held.opacity;
            pose.shift.0 += held.shift.0;
            pose.shift.1 += held.shift.1;
            pose.size *= held.size;
            pose.turn += held.turn;
            if gpu.has(Ink::Loop(pad)) {
                plates.push(Plate { ink: Ink::Loop(pad), pose, blend });
            }
            let ink = Ink::Sketch(pad);
            if live.sketched.contains(&pad) && gpu.has(ink) {
                plates.push(Plate { ink, pose, blend });
            }
        }
        let ghost = Some(mine).filter(|p| {
            live.sketched.contains(p) && gpu.has(Ink::Sketch(*p)) && live.show.pose(*p).is_none()
        });
        gpu.keep(|ink| match ink {
            Ink::Loop(pad) => live.show.light(*pad) != Light::Off,
            Ink::Sketch(pad) => live.sketched.contains(pad),
        });
        // An effect that lives goes round with the loop, from the first beat.
        let now = (live.show.beat() / round).fract() as f32 * length;
        let lens = Lens {
            scale,
            origin: view.origin,
            paper: d.paper,
            whole: true,
            seed: d.seed,
            clock: Clock { now, length },
        };
        if let Some(recorder) = &mut live.recorder {
            recorder.watch(&live.show, d, &live.played, live.light);
        }
        let light = live.light * d.light(&live.played);
        let effects = d.played(&live.played);
        live.seen = Some(gpu.show(d.paper, &plates, ghost, &effects, &lens, light)?);
        // A pad that is off has nothing on the card: it is unpacked again next time.
        for (pad, reel) in &mut live.reels {
            if live.show.light(*pad) == Light::Off && !reel.waits {
                reel.asked = None;
            }
            // The small pictures go round all the time.
            let since = live.show.pose(*pad).map_or(live.show.beat(), |(_, since)| since);
            let share = (since / rounds(*pad)).fract();
            let i = reel.take.at(share).map(|i| i / 4 * 4);
            let found = i.and_then(|i| Some((i, reel.take.get(i)?.thumb.clone()?)));
            if let Some((i, image)) = found {
                let mark = mark_of(&reel.take, i);
                match &mut reel.small {
                    Some((_, a, b)) if (*a, *b) == mark => {}
                    Some((t, a, b)) => {
                        t.set(image, TextureOptions::LINEAR);
                        (*a, *b) = mark;
                    }
                    None => {
                        let t = ctx.load_texture("pad", image, TextureOptions::LINEAR);
                        reel.small = Some((t, mark.0, mark.1));
                    }
                }
            }
        }
        Ok(())
    }

    /// What the one who plays sees, in place of the drawing.
    pub fn show_live(&self, ui: &Ui, sheet: Rect) {
        let [r, g, b] = self.drawing.paper;
        ui.painter().rect_filled(sheet, 0.0, Color32::from_rgb(r, g, b));
        if let Some((_, seen)) = self.live.as_ref().and_then(|l| l.seen) {
            ui.painter().image(seen, sheet, WHOLE, Color32::WHITE);
        }
    }

    /// The window for the people, on another display if there is one.
    pub fn show_output(&mut self, ctx: &Context) {
        let place = self.place();
        let Some(live) = &mut self.live else {
            return;
        };
        let Some(output) = &live.output else {
            return;
        };
        let mut look = ViewportBuilder::default()
            .with_title("nigredo live")
            .with_inner_size([960.0, 540.0])
            .with_fullscreen(output.full);
        if let Some(i) = output.display {
            look = look.with_monitor(i);
        }
        let (seen, full) = (live.seen, output.full);
        let [w, h] = live.size(place).map(|v| v as f32);
        let asked = ctx.show_viewport_immediate(ViewportId::from_hash_of("live"), look, |ui, _| {
            let all = ui.max_rect();
            ui.painter().rect_filled(all, 0.0, Color32::BLACK);
            if let Some((seen, _)) = seen {
                let sheet = crate::sheet::fit(vec2(w, h), all);
                ui.painter().image(seen, sheet, WHOLE, Color32::WHITE);
            }
            if full {
                ui.ctx().set_cursor_icon(CursorIcon::None);
            }
            let hit = ui.interact(all, Id::unique("output"), Sense::click());
            let leaves = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            let turn = hit.double_clicked() || (full && leaves);
            let closes = ui.input(|i| i.viewport().close_requested());
            let events = ui.input(|i| i.events.clone());
            (turn, closes, events)
        });
        let (turn, closes, events) = asked;
        if closes {
            live.output = None;
        } else if turn && let Some(output) = &mut live.output {
            output.full = !output.full;
            output.display = None;
            let id = ViewportId::from_hash_of("live");
            ctx.send_viewport_cmd_to(id, ViewportCommand::Fullscreen(output.full));
        }
        // The keys work from there too.
        for event in &events {
            self.live_key(event, ctx.input(|i| i.time));
        }
    }

    /// How long the loops of the stage are, in seconds of a layer and in beats. A set
    /// that was written down keeps those that it was played with.
    pub fn stage_loop(&self) -> (f32, f64) {
        match self.drawing.round() {
            Some(r) => (r.length, f64::from(r.beats)),
            None => (self.length, beats(self.length, self.music.tempo)),
        }
    }

    /// Begins to write down what is played, or makes the arrangement of it.
    fn toggle_recording(&mut self) {
        let round = self.stage_loop();
        let Some(live) = &mut self.live else {
            return;
        };
        let Some(recorder) = live.recorder.take() else {
            live.recorder = Some(Recorder::new(&live.show));
            self.note.clear();
            return;
        };
        // Without music, the film takes the tempo of the set.
        let own = self.drawing.excerpt.is_none();
        let tempo = if own { live.show.tempo } else { self.music.tempo };
        let Some((film, length)) = recorder.film(&self.drawing, round, tempo) else {
            self.note = "Nothing was played: the arrangement is as it was.".into();
            return;
        };
        self.remember_on(icons::live, "Record a set", "");
        self.settle();
        self.drawing = film;
        self.music.tempo = tempo;
        self.set_end(length);
        self.arrange.fit = true;
        self.redraw_layers();
        let bars = (length / self.music.bar()).round();
        let plural = if bars > 1.0 { "s" } else { "" };
        self.note = format!(
            "Your set is in the arrangement: {bars:.0} bar{plural}. Undo brings back the former one."
        );
    }

    /// Removes the last turn of the looper on this layer, or all of them.
    fn drop_loops(&mut self, all: bool) {
        if self.wet.is_some() {
            return;
        }
        let Some(last) = last_pass(&self.drawing) else {
            self.note = "Nothing loops on this layer.".into();
            return;
        };
        self.remember(icons::back, if all { "Clear the loops" } else { "Undo a turn" });
        self.settle();
        let layer = &mut self.drawing.layers[self.drawing.active];
        layer.marks.retain(|p| p.mark.again.is_none_or(|a| !all && a.pass != last));
        if let Some(live) = &mut self.live {
            live.looper.pass = None;
        }
        self.changed();
    }

    /// Whether this was a key of the live view.
    fn live_key(&mut self, event: &Event, time: f64) -> bool {
        let Some(live) = &mut self.live else {
            return false;
        };
        let Event::Key { key, physical_key, pressed: true, repeat, modifiers } = event else {
            return false;
        };
        let place = physical_key.unwrap_or(*key);
        if modifiers.alt && !modifiers.command && !modifiers.ctrl {
            let pads = self.drawing.pads();
            let i = KEYS.iter().position(|k| *k == place);
            let pad = i.and_then(|i| pads.iter().rev().nth(i));
            if let Some(pad) = pad.filter(|_| !repeat) {
                live.show.toggle_solo(*pad, modifiers.shift);
            }
            return i.is_some();
        }
        if !modifiers.is_none() {
            return false;
        }
        if let Some(i) = KEYS.iter().position(|k| *k == place) {
            live.caps.insert(place, *key);
            let pads = self.drawing.pads();
            if let Some(pad) = pads.iter().rev().nth(i).filter(|_| !repeat) {
                live.show.press(*pad);
            }
        } else if let Some(i) = DIGITS.iter().position(|k| *k == place) {
            if let Some(scene) = self.drawing.scenes.get(i).filter(|_| !repeat) {
                live.show.play(&present(&self.drawing, scene));
            }
        } else if place == Key::Space && !repeat {
            live.tap(time);
        } else if place == Key::B && !repeat {
            live.black = !live.black;
        } else if place == Key::N && !repeat {
            live.looper.on = !live.looper.on;
        } else if place == Key::C && !repeat {
            self.toggle_recording();
        } else if place == Key::Backspace && !repeat {
            self.drop_loops(false);
        } else if place == Key::Escape && live.midi.teaches {
            live.midi.toggle_teaching();
        } else {
            let mine = [Key::Space, Key::B, Key::N, Key::C, Key::Backspace, Key::Enter];
            return mine.contains(&place);
        }
        true
    }
}

const WHOLE: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(1.0, 1.0) };

/// The pads of a scene that are still there.
fn present(d: &Drawing, scene: &Scene) -> Vec<Pad> {
    let all = d.pads();
    scene.pads.iter().filter(|p| all.contains(p)).copied().collect()
}

/// The keys that belong to the live view while it is seen.
pub fn keys(app: &mut App, ui: &Ui) {
    let time = ui.input(|i| i.time);
    let events = ui.input(|i| i.events.clone());
    let left: Vec<Event> = events.into_iter().filter(|e| !app.live_key(e, time)).collect();
    ui.input_mut(|i| i.events = left);
}

enum Wish {
    Press(Pad),
    Alone(Pad),
    /// Shows it alone, or with those that are already.
    Solo(Pad, bool),
    /// Draws on it from now on.
    Choose(Pad),
    Play(usize),
    Keep,
    /// Gives a scene the pads that play now.
    Renew(usize),
    Rename(usize),
    Remove(usize),
    DropTurn,
    DropAll,
    Record,
    /// Gives a knob what it moves. The flag says that a slider is on its way.
    Dial(usize, Dial, bool),
    /// Waits for a control of a controller for this.
    Teach(Touch),
    Close,
}

pub fn show(app: &mut App, ui: &mut Ui, table: Rect) {
    let Some(mut live) = app.live.take() else {
        return;
    };
    let mut wish = None;
    let area = live.area(table);
    ui.painter().rect_filled(area, 0.0, skin().table);
    ui.interact(area, Id::unique("live ground"), Sense::click_and_drag());
    let edge = Rect::from_x_y_ranges(area.x_range(), area.top() - 3.0..=area.top() + 4.0);
    let edge = ui.interact(edge, Id::unique("live edge"), Sense::drag());
    if edge.hovered() || edge.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    live.height = (live.height - edge.drag_delta().y).clamp(170.0, 2000.0);

    let row = Layout::left_to_right(Align::Center);
    let child = |r: Rect, id: &str| {
        UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 0.0))).layout(row).id_salt(id)
    };
    let (head, rest) = area.split_top_bottom_at_y(area.top() + HEAD);
    ui.painter().rect_filled(head, 0.0, skin().head);
    let mut head = ui.new_child(child(head, "live head"));
    head.spacing_mut().item_spacing.x = 8.0;
    show_head(app, &mut head, &mut live, &mut wish);
    let (scenes, pads) = rest.split_top_bottom_at_y(rest.top() + SCENES);
    let (scenes, looper) = scenes.split_left_right_at_x(scenes.right() - LOOPER);
    let mut looper = ui.new_child(child(looper, "looper"));
    show_looper(app, &mut looper, &mut live, &mut wish);
    let mut scenes = ui.new_child(child(scenes, "live scenes"));
    // There may be more than there is room for.
    ScrollArea::horizontal().auto_shrink(false).id_salt("scenes").show(&mut scenes, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            show_scenes(app, ui, &live, &mut wish);
        });
    });
    let (pads, dials) = pads.split_left_right_at_x(pads.right() - KNOBS);
    let mut dials = ui.new_child(UiBuilder::new().max_rect(dials));
    ScrollArea::vertical().auto_shrink(false).id_salt("dials").show(&mut dials, |ui| {
        show_dials(&app.drawing, ui, &mut live, &mut wish);
    });
    if live.midi.teaches {
        show_lesson(ui, &live, area);
    }
    let mut pads = ui.new_child(UiBuilder::new().max_rect(pads.shrink2(vec2(12.0, 0.0))));
    ScrollArea::vertical().auto_shrink(false).id_salt("pads").show(&mut pads, |ui| {
        show_pads(app, ui, &live, &mut wish);
    });
    app.live = Some(live);
    if let Some(wish) = wish {
        grant(app, wish);
    }
}

fn show_head(app: &App, ui: &mut Ui, live: &mut Live, wish: &mut Option<Wish>) {
    let show = &mut live.show;
    // The beats of the bar.
    let (r, _) = ui.allocate_exact_size(vec2(66.0, 20.0), Sense::hover());
    let beat = show.beat().rem_euclid(4.0);
    for i in 0..4 {
        let c = pos2(r.left() + 9.0 + i as f32 * 16.0, r.center().y);
        let since = (beat - f64::from(i)) as f32;
        let on = (0.0..1.0).contains(&since);
        let radius = if on { 6.5 - since * 2.0 } else { 4.5 };
        let ink = match (on, i) {
            (true, _) => skin().gold,
            (_, 0) => skin().dim,
            _ => skin().rail,
        };
        ui.painter().circle_filled(c, radius, ink);
    }
    let led = show_clocks(ui, &mut live.midi);
    if !led {
        let mut tempo = show.tempo;
        slider(ui, 90.0, &mut tempo, 60.0..=180.0).on_hover_text("Tempo. The loops follow it.");
        if tempo != show.tempo && (tempo - show.tempo.clamp(60.0, 180.0)).abs() > 1e-3 {
            show.tempo = tempo.round();
        }
    }
    label(ui, &format!("{:.1}", show.tempo));
    let tap = push(ui, "Tap").on_hover_text(
        "Beat time with it, or with the space bar. The first tap is the first beat of a bar.",
    );
    // When the button goes down, not when it comes back.
    let down = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
    teach(ui, &live.midi, Touch::Tap, tap.rect, wish);
    if tap.contains_pointer() && down && !live.midi.teaches {
        show.tap(ui.input(|i| i.time));
        live.midi.align(show.beat());
    }

    ui.add_space(10.0);
    label(ui, "Start on");
    for (name, beats) in [("Now", 0.0), ("Beat", 1.0), ("Bar", 4.0), ("4 bars", 16.0)] {
        if choice(ui, name, show.quantum == beats).clicked() {
            show.quantum = beats;
        }
    }

    ui.add_space(10.0);
    let by = &mut show.by;
    let text = format!("{} \u{23f7}", by.way.name());
    let menu = push(ui, &text).on_hover_text("How pads come and go");
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // The hand can only draw again what is not drawn beforehand.
        for way in Way::ALL.into_iter().filter(|w| *w != Way::Draw) {
            if item(ui, icons::merge, way.name(), way.about(), Some(way == by.way)).clicked() {
                by.way = way;
            }
        }
    });
    if by.way.has_side() && push(ui, by.side.arrow()).on_hover_text("Where to").clicked() {
        by.side = by.side.next();
    }
    if by.way != Way::Cut {
        for (name, beats) in [("\u{bd}", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0), ("8", 8.0)] {
            let hint = "How long it takes, in beats";
            if choice(ui, name, by.seconds == beats).on_hover_text(hint).clicked() {
                by.seconds = beats;
            }
        }
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let (r, hit) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
        let ink = if hit.hovered() { skin().lit } else { skin().words };
        icons::clear(ui.painter(), r.shrink(4.0), ink);
        if hit.on_hover_text("Close the live view").clicked() {
            *wish = Some(Wish::Close);
        }
        let output = push(ui, if live.output.is_some() { "Output is open" } else { "Output" });
        let output = output.on_hover_text("The window for the people");
        Popup::menu(&output)
            .frame(menu_frame())
            .close_behavior(PopupCloseBehavior::CloseOnClick)
            .show(|ui| show_menu(ui, live));
        let black = choice(ui, "Black", live.black).on_hover_text("Nothing on stage (B)");
        if black.clicked() {
            live.black = !live.black;
        }
        teach(ui, &live.midi, Touch::Black, black.rect, wish);
        show_recording(ui, live, wish);
        let names = live.midi.names().join(", ");
        let hint = if names.is_empty() {
            "No MIDI controller is plugged in.".to_owned()
        } else {
            format!("Choose what your controller plays: {names}")
        };
        if choice(ui, "MIDI", live.midi.teaches).on_hover_text(hint).clicked() {
            live.midi.toggle_teaching();
        }
        show_listening(app, ui, live);
        let left_out: Vec<&str> = app
            .drawing
            .effects
            .iter()
            .filter(|e| !e.off && !gpu::knows(e.filter))
            .map(|e| e.filter.spec().name)
            .collect();
        let (text, hint) = if let Some(problem) = &live.problem {
            ("Not working".to_owned(), problem.clone())
        } else if !left_out.is_empty() {
            let hint = format!(
                "On the whole sheet, {} cannot be done live yet. On a layer or a group, it can.",
                left_out.join(", ")
            );
            (format!("Without {}", left_out[0]), hint)
        } else {
            let hint = "Frames in a second. If it is low, choose the coarser picture in Output.";
            (format!("{:.0} fps", live.pace), hint.to_owned())
        };
        let ink = if text.ends_with("fps") { skin().dim } else { skin().alert };
        ui.label(RichText::new(text).size(11.0).color(ink)).on_hover_text(hint);
    });
}

/// The button that writes the set down, with how long it is already.
fn show_recording(ui: &mut Ui, live: &Live, wish: &mut Option<Wish>) {
    let on = live.recorder.is_some();
    let text = match live.recorder.as_ref().map(Recorder::beats) {
        None => "Record".to_owned(),
        Some(None) => "Waits".to_owned(),
        Some(Some(beats)) => format!("Bar {}", (beats / 4.0).floor() + 1.0),
    };
    let words = ui.painter().layout_no_wrap(text, FontId::proportional(11.5), skin().text);
    // It keeps its width while it counts.
    let size = vec2((words.size().x + 27.0).max(66.0), 20.0);
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    let fill = match (on, hit.hovered()) {
        (true, _) => PRESSED,
        (_, true) => skin().lifted,
        _ => skin().key,
    };
    ui.painter().rect_filled(r, 3.0, fill);
    let c = pos2(r.left() + 11.0, r.center().y);
    let waits = live.recorder.as_ref().is_some_and(|k| k.beats().is_none());
    if on && !(waits && live.show.beat().fract() >= 0.5) {
        ui.painter().circle_filled(c, 4.5, skin().alert);
    } else {
        ui.painter().circle_stroke(c, 4.0, Stroke::new(1.5, skin().alert));
    }
    let ink = if on { Color32::WHITE } else { skin().text };
    let at = pos2(r.left() + 20.0, r.center().y - words.size().y / 2.0);
    ui.painter().galley_with_override_text_color(at, words, ink);
    let hint = if on {
        "Stops, and makes the arrangement of what you played (C)"
    } else {
        "Writes down what you play: pads, scenes, knobs and black become the arrangement (C)"
    };
    if hit.on_hover_text(hint).clicked() && !live.midi.teaches {
        *wish = Some(Wish::Record);
    }
    teach(ui, &live.midi, Touch::Record, r, wish);
}

/// Listens or not, and shows each part of what is heard.
fn show_listening(app: &App, ui: &mut Ui, live: &mut Live) {
    let deaf = matches!(app.ear, Some(Err(_)));
    if live.hears {
        let parts = match &app.ear {
            Some(Ok(ear)) => ear.parts(),
            _ => Default::default(),
        };
        let (r, hit) = ui.allocate_exact_size(vec2(35.0, 20.0), Sense::hover());
        for (i, v) in parts.into_iter().enumerate() {
            let left = r.left() + 2.0 + i as f32 * 5.5;
            let bar = Rect::from_min_max(pos2(left, r.top() + 3.0), pos2(left + 3.5, r.bottom()));
            ui.painter().rect_filled(bar, 1.0, skin().groove);
            let full = bar.with_min_y(bar.bottom() - bar.height() * v);
            ui.painter().rect_filled(full, 1.0, skin().gold);
        }
        let names: Vec<&str> = Part::ALL.iter().map(|p| p.name()).collect();
        hit.on_hover_text(names.join(", "));
    }
    let text = if live.hears && deaf { "No sound" } else { "Listen" };
    let hint = "The sound of the room turns the knobs that follow it. The strip under the \
                toolbar chooses the input.";
    if choice(ui, text, live.hears).on_hover_text(hint).clicked() {
        live.hears = !live.hears;
    }
}

fn show_menu(ui: &mut Ui, live: &mut Live) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let on = |d| live.output.as_ref().map(|o| o.full && o.display == d);
    let window = live.output.as_ref().is_some_and(|o| !o.full);
    let hint = "double click: full screen";
    let mut wanted = None;
    if item(ui, icons::sheet, "In a window", hint, Some(window)).clicked() {
        wanted = Some(Output { full: false, display: None });
    }
    // Asked for one that is not there, the system leaves the window where it is.
    for i in 0..3 {
        let name = format!("Full screen on display {}", i + 1);
        if item(ui, icons::format, &name, "", Some(on(Some(i)) == Some(true))).clicked() {
            wanted = Some(Output { full: true, display: Some(i) });
        }
    }
    if live.output.is_some() && item(ui, icons::clear, "Close the window", "", None).clicked() {
        live.output = None;
    }
    if let Some(output) = wanted {
        // It comes again where it is wanted.
        live.output = Some(output);
    }
    for (name, hint, draft) in
        [("Fine picture", "1080 lines", false), ("Coarser picture", "720 lines, lighter", true)]
    {
        if item(ui, icons::eye, name, hint, Some(live.draft == draft)).clicked() {
            live.draft = draft;
        }
    }
}

/// Chooses the machine that gives the tempo, if there is one. Says whether it does now.
fn show_clocks(ui: &mut Ui, midi: &mut Midi) -> bool {
    let leader = midi.leader().map(str::to_owned);
    let heard: Vec<String> = midi.clocks().into_iter().map(str::to_owned).collect();
    if leader.is_none() && heard.is_empty() {
        return false;
    }
    let led = leader.as_ref().is_some_and(|l| heard.contains(l));
    let (text, hint) = match &leader {
        Some(name) if led => ("Clock \u{23f7}", format!("The tempo is that of {name}.")),
        Some(name) => {
            ("No clock \u{23f7}", format!("{name} is silent. The tempo goes on by itself."))
        }
        None => ("Clock \u{23f7}", "Another machine sends its tempo.".to_owned()),
    };
    let menu = push(ui, text).on_hover_text(hint);
    let mut chosen = None;
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if item(ui, icons::hand, "My own tempo", "", Some(leader.is_none())).clicked() {
            chosen = Some(None);
        }
        let gone = leader.iter().filter(|l| !heard.contains(l));
        for name in heard.iter().chain(gone) {
            let hint = if heard.contains(name) { "sends its clock" } else { "silent" };
            let on = Some(leader.as_ref() == Some(name));
            if item(ui, icons::note, name, hint, on).clicked() {
                chosen = Some(Some(name.clone()));
            }
        }
    });
    if let Some(chosen) = chosen {
        midi.lead(chosen);
    }
    led
}

fn show_looper(app: &App, ui: &mut Ui, live: &mut Live, wish: &mut Option<Wish>) {
    let looper = &mut live.looper;
    ui.spacing_mut().item_spacing.x = 7.0;
    let font = FontId::proportional(12.5);
    let words = ui.painter().layout_no_wrap("Loop my hand".into(), font, skin().text);
    let size = vec2(words.size().x + 31.0, 25.0);
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    let fill = if looper.on {
        PRESSED
    } else if hit.hovered() {
        skin().lifted
    } else {
        skin().plate
    };
    ui.painter().rect_filled(r, 4.0, fill);
    let c = pos2(r.left() + 13.0, r.center().y);
    if looper.on {
        ui.painter().circle_filled(c, 5.0, skin().alert);
    } else {
        ui.painter().circle_stroke(c, 4.5, Stroke::new(1.5, skin().dim));
    }
    let ink = if looper.on { Color32::WHITE } else { skin().text };
    let at = pos2(r.left() + 24.0, r.center().y - words.size().y / 2.0);
    ui.painter().galley_with_override_text_color(at, words, ink);
    let hint = "What you draw comes back in time, again and again (N)";
    if hit.on_hover_text(hint).clicked() {
        looper.on = !looper.on;
    }
    teach(ui, &live.midi, Touch::Loop, r, wish);

    let round = app.stage_loop().1 as u32;
    let long = |n: u32| match n {
        1 => "1 beat".to_owned(),
        2 | 3 => format!("{n} beats"),
        4 => "1 bar".to_owned(),
        n if n.is_multiple_of(4) => format!("{} bars", n / 4),
        n => format!("{n} beats"),
    };
    let now = looper.every.filter(|e| round.is_multiple_of(*e) && *e < round);
    let text = format!("Every {} \u{23f7}", long(now.unwrap_or(round)));
    let menu = push(ui, &text).on_hover_text("How long before a gesture comes back");
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let short = [1, 2, 4, 8, 16, 32].into_iter();
        for n in short.filter(|n| *n < round && round.is_multiple_of(*n)) {
            if item(ui, icons::steps, &long(n), "", Some(now == Some(n))).clicked() {
                looper.every = Some(n);
            }
        }
        let hint = "the length of the film";
        if item(ui, icons::steps, &long(round), hint, Some(now.is_none())).clicked() {
            looper.every = None;
        }
    });

    let named = |f: Option<f32>| match f {
        None => "Stays".to_owned(),
        Some(0.5) => "Fades in \u{bd} beat".to_owned(),
        Some(1.0) => "Fades in 1 beat".to_owned(),
        Some(f) => format!("Fades in {f:.0} beats"),
    };
    let text = format!("{} \u{23f7}", named(looper.fades));
    let menu = push(ui, &text).on_hover_text("What becomes of a gesture once it is drawn");
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for fades in [None, Some(0.5), Some(1.0), Some(2.0), Some(4.0), Some(8.0)] {
            let hint = if fades.is_none() { "until it begins again" } else { "" };
            let on = Some(looper.fades == fades);
            if item(ui, icons::eye, &named(fades), hint, on).clicked() {
                looper.fades = fades;
            }
        }
    });
    if last_pass(&app.drawing).is_some() {
        let hint = "Takes away what you drew in the last turn (Backspace)";
        let undo = push(ui, "Undo turn").on_hover_text(hint);
        if undo.clicked() {
            *wish = Some(Wish::DropTurn);
        }
        teach(ui, &live.midi, Touch::UndoTurn, undo.rect, wish);
        let hint = "Takes away all that loops on this layer";
        if push(ui, "Clear").on_hover_text(hint).clicked() {
            *wish = Some(Wish::DropAll);
        }
    }
}

/// One of a few exclusive words.
fn choice(ui: &mut Ui, text: &str, on: bool) -> Response {
    let font = FontId::proportional(11.5);
    let words = ui.painter().layout_no_wrap(text.into(), font, skin().text);
    let size = vec2((words.size().x + 12.0).max(22.0), 20.0);
    ui.spacing_mut().item_spacing.x = 3.0;
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    let (fill, ink) = match (on, hit.hovered()) {
        (true, _) => (PRESSED, Color32::WHITE),
        (_, true) => (skin().lifted, skin().text),
        _ => (skin().key, skin().text),
    };
    ui.painter().rect_filled(r, 3.0, fill);
    ui.painter().galley_with_override_text_color(r.center() - words.size() / 2.0, words, ink);
    hit
}

fn show_scenes(app: &mut App, ui: &mut Ui, live: &Live, wish: &mut Option<Wish>) {
    label(ui, "Scenes");
    ui.add_space(4.0);
    for (i, scene) in app.drawing.scenes.clone().into_iter().enumerate() {
        let font = FontId::proportional(12.5);
        let words = ui.painter().layout_no_wrap(scene.name.clone(), font, skin().text);
        let size = vec2((words.size().x + 40.0).clamp(74.0, 190.0), 25.0);
        let (r, hit) = ui.allocate_exact_size(size, Sense::click());
        let on = live.show.plays(&present(&app.drawing, &scene));
        let fill = match (on, hit.hovered()) {
            (true, _) => PRESSED,
            (_, true) => skin().lifted,
            _ => skin().plate,
        };
        ui.painter().rect_filled(r, 4.0, fill);
        let ink = if on { Color32::WHITE } else { skin().text };
        let field = r.with_min_x(r.left() + 25.0).shrink2(vec2(4.0, 3.0));
        if i < DIGITS.len() {
            cap(ui, pos2(r.left() + 13.0, r.center().y), &(i + 1).to_string());
        }
        if !name_field(app, ui, Named::Scene(i), false, field) {
            let p = ui.painter().with_clip_rect(r);
            let at = pos2(r.left() + 29.0, r.center().y - words.size().y / 2.0);
            p.galley_with_override_text_color(at, words, ink);
            // On the button going down: a menu is what the other one is for.
            let down = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
            if hit.contains_pointer() && down && !live.midi.teaches {
                *wish = Some(Wish::Play(i));
            }
            teach(ui, &live.midi, Touch::Scene(i as u8), r, wish);
        }
        Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if item(ui, icons::rename, "Rename", "", None).clicked() {
                *wish = Some(Wish::Rename(i));
            }
            if item(ui, icons::live, "Give it the pads that play now", "", None).clicked() {
                *wish = Some(Wish::Renew(i));
            }
            if item(ui, icons::bin, "Remove", "", None).clicked() {
                *wish = Some(Wish::Remove(i));
            }
        });
    }
    let keep = push(ui, "+ Keep as a scene");
    if keep.on_hover_text("One key for all the pads that play now").clicked() {
        *wish = Some(Wish::Keep);
    }
}

/// The key of a pad or of a scene.
fn cap(ui: &Ui, c: Pos2, text: &str) {
    let r = Rect::from_center_size(c, vec2(17.0, 17.0));
    ui.painter().rect_filled(r, 3.0, Color32::from_black_alpha(150));
    ui.painter().text(c, Align2::CENTER_CENTER, text, FontId::proportional(11.5), Color32::WHITE);
}

fn show_pads(app: &App, ui: &mut Ui, live: &Live, wish: &mut Option<Wish>) {
    let d = &app.drawing;
    let pads: Vec<Pad> = d.pads().into_iter().rev().collect();
    let gap = 10.0;
    let room = ui.available_size();
    // As large as they can be in two rows, within reason.
    let shape = crate::sheet::size(app.place());
    let by = (shape.x / shape.y).clamp(0.8, 1.9);
    let sized = |rows: usize| {
        let high = ((room.y - 8.0) / rows as f32 - gap).min(210.0);
        // All of them are seen, if there is room.
        let across = pads.len().div_ceil(rows).max(1) as f32;
        let wide = ((high - 22.0) * by).min((room.x + gap) / across - gap - 1.0);
        let wide = wide.clamp(120.0, 300.0);
        (wide, (wide / by + 22.0).max(84.0))
    };
    let (wide, high) =
        (1..=3).map(sized).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((120.0, 84.0));
    let line = ((room.x + gap) / (wide + gap)).floor().max(1.0) as usize;
    let beat = live.show.beat();
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    if pads.is_empty() {
        ui.label(RichText::new("Each visible layer or group is a pad.").color(skin().dim));
    }
    // For the light around the first ones.
    ui.add_space(4.0);
    for (k, some) in pads.chunks(line).enumerate() {
        ui.horizontal(|ui| {
            for (j, pad) in some.iter().enumerate() {
                let (r, hit) = ui.allocate_exact_size(vec2(wide, high), Sense::click());
                let i = k * line + j;
                let light = live.show.light(*pad);
                let screen = r.with_max_y(r.bottom() - 22.0);
                let [red, green, blue] = d.paper;
                ui.painter().rect_filled(r, 5.0, skin().plate);
                ui.painter().rect_filled(screen, 5.0, Color32::from_rgb(red, green, blue));
                let reel = live.reels.get(pad);
                if let Some((texture, _, _)) = reel.and_then(|r| r.small.as_ref()) {
                    let small = crate::sheet::fit(shape, screen);
                    let seen = light != Light::Off && !live.show.hides(*pad);
                    let dim = if seen { 255 } else { 150 };
                    let shade = Color32::from_white_alpha(dim);
                    ui.painter().image(texture.id(), small, WHOLE, shade);
                }
                let name = name_of(d, *pad);
                let mine = d.layers_of(*pad).contains(&d.active);
                let foot = r.with_min_y(screen.bottom());
                let p = ui.painter().with_clip_rect(foot.shrink2(vec2(6.0, 0.0)));
                let at = pos2(foot.left() + if mine { 22.0 } else { 8.0 }, foot.center().y);
                p.text(at, Align2::LEFT_CENTER, name, FontId::proportional(12.0), skin().text);
                if mine {
                    // The hand draws on this one.
                    let c = pos2(foot.left() + 13.0, foot.center().y);
                    let r = Rect::from_center_size(c, vec2(13.0, 13.0));
                    icons::rename(ui.painter(), r, skin().text);
                }

                let blinks = beat.fract() < 0.5;
                let line = match light {
                    Light::Off => Stroke::new(1.0, skin().edge),
                    Light::On => Stroke::new(3.0, skin().gold),
                    Light::Waits | Light::Ends if blinks => Stroke::new(3.0, skin().gold),
                    _ => Stroke::new(2.0, skin().dim),
                };
                ui.painter().rect_stroke(r, 5.0, line, StrokeKind::Outside);
                if let Some(key) = KEYS.get(i) {
                    let key = live.caps.get(key).unwrap_or(key);
                    cap(ui, r.min + vec2(14.0, 14.0), key.symbol_or_name());
                }
                if let Some((_, since)) = live.show.pose(*pad) {
                    let (length, round) = app.stage_loop();
                    let round = round * f64::from(d.times_of(*pad, length));
                    let share = (since / round).fract() as f32;
                    let y = screen.bottom() - 1.5;
                    let x = screen.left()..=screen.left() + screen.width() * share;
                    ui.painter().hline(x, y, Stroke::new(3.0, skin().gold));
                }
                let made = reel.map_or(1.0, |r| r.latest().share());
                if made < 1.0 {
                    ring(ui, pos2(foot.right() - 12.0, foot.center().y), made);
                }

                // On the way down: on stage, every moment counts.
                let down = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
                let shift = ui.input(|i| i.modifiers.shift);
                let free =
                    ui.ctx().layer_id_at(r.center()).is_none_or(|l| l.order != Order::Foreground);
                let corner = pos2(r.right() - 14.0, r.top() + 14.0);
                let id = Id::unique("pad solo").with(i);
                let on = live.show.is_solo(*pad);
                if let Some(more) = crate::layers::solo(ui, corner, id, on, true) {
                    *wish = Some(Wish::Solo(*pad, more));
                }
                let mark = Rect::from_center_size(corner, vec2(20.0, 20.0));
                let apart = ui.input(|i| i.pointer.latest_pos().is_some_and(|p| mark.contains(p)));
                if hit.contains_pointer() && !apart && down && free && !live.midi.teaches {
                    *wish = Some(if shift { Wish::Choose(*pad) } else { Wish::Press(*pad) });
                }
                Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if item(ui, icons::live, "Play only this one", "", None).clicked() {
                        *wish = Some(Wish::Alone(*pad));
                    }
                    if item(ui, icons::rename, "Draw on it", "shift click", None).clicked() {
                        *wish = Some(Wish::Choose(*pad));
                    }
                });
                if made < 1.0 {
                    let text = format!(
                        "{:.0} % of its loop is drawn. It can play already, less fluid.",
                        made * 100.0
                    );
                    hit.on_hover_text(text);
                }
                teach(ui, &live.midi, Touch::Pad(i as u8), r, wish);
                teach(ui, &live.midi, Touch::Solo(i as u8), mark, wish);
            }
        });
    }
}

fn name_of(d: &Drawing, pad: Pad) -> String {
    match pad {
        Pad::Layer(_) => {
            d.layers_of(pad).first().map(|i| d.layers[*i].name.clone()).unwrap_or_default()
        }
        Pad::Group(id) => Subject::Group(id).name(d),
    }
}

/// While controls are taught: what plays this one, and a click that asks for another.
fn teach(ui: &mut Ui, midi: &Midi, touch: Touch, r: Rect, wish: &mut Option<Wish>) {
    if !midi.teaches {
        return;
    }
    let hit = ui.interact(r, Id::unique("teach").with(format!("{touch:?}")), Sense::click());
    let waits = midi.wanted() == Some(touch);
    let line = match (waits, hit.hovered()) {
        (true, _) => Stroke::new(2.5, skin().gold),
        (_, true) => Stroke::new(1.5, skin().gold),
        _ => Stroke::new(1.0, skin().gold.gamma_multiply(0.5)),
    };
    ui.painter().rect_stroke(r, 4.0, line, StrokeKind::Inside);
    if let Some(control) = midi.control(touch) {
        let font = FontId::proportional(10.0);
        let words = ui.painter().layout_no_wrap(control.name(), font, Color32::WHITE);
        let at = Align2::RIGHT_TOP.anchor_size(r.right_top() + vec2(-1.0, 1.0), words.size());
        ui.painter().rect_filled(at.expand2(vec2(3.0, 0.0)), 3.0, Color32::from_black_alpha(200));
        ui.painter().galley(at.min, words, Color32::WHITE);
    }
    if hit.clicked() {
        *wish = Some(Wish::Teach(touch));
    }
}

/// Says what to do while controls are taught, over the foot of the picture.
fn show_lesson(ui: &Ui, live: &Live, area: Rect) {
    let first = match live.midi.wanted() {
        _ if live.midi.names().is_empty() => {
            "No MIDI controller is here yet. Plug it in: it is found by itself.".to_owned()
        }
        None => "Click a knob, a pad, a scene or a button, then move what will play it.".to_owned(),
        Some(Touch::Dial(i)) => format!("Knob {}: turn a knob or a fader.", i + 1),
        Some(Touch::Pad(i)) => format!("Pad {}: press a key or a pad.", i + 1),
        Some(Touch::Solo(i)) => format!("Solo of pad {}: press a key or a pad.", i + 1),
        Some(Touch::Scene(i)) => format!("Scene {}: press a key or a pad.", i + 1),
        Some(_) => "Press a key or a pad.".to_owned(),
    };
    let second = if live.midi.wanted().is_some() {
        "Click it again to forget its control. Esc when you are done."
    } else {
        "Esc when you are done."
    };
    let text = format!("{first}  {second}");
    let p = ui.painter();
    let words = p.layout_no_wrap(text, FontId::proportional(12.5), Color32::WHITE);
    let c = pos2(area.center().x, area.top() - 24.0);
    let r = Align2::CENTER_CENTER.anchor_size(c, words.size());
    p.rect_filled(r.expand2(vec2(12.0, 7.0)), 5.0, Color32::from_black_alpha(215));
    p.galley(r.min, words, Color32::WHITE);
}

/// What a link moves, and whose it is.
fn names(d: &Drawing, link: &Link) -> (String, String) {
    let whose = match (link.pad, link.what) {
        (Some(pad), _) => name_of(d, pad),
        (_, Target::Effect { filter, .. }) => filter.spec().name.to_owned(),
        _ => "Whole stage".to_owned(),
    };
    let what = if (link.pad, link.what) == (None, Target::Opacity) {
        "Light"
    } else {
        link.what.knob().name
    };
    if d.rests(link).is_some() { (what.into(), whose) } else { (what.into(), "Gone".into()) }
}

/// The eight knobs, in two rows.
fn show_dials(d: &Drawing, ui: &mut Ui, live: &mut Live, wish: &mut Option<Wish>) {
    ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
    ui.add_space(4.0);
    let high = ((ui.available_height() - 8.0) / 2.0).clamp(KNOB.1, 112.0);
    for row in 0..2 {
        ui.horizontal(|ui| {
            for i in row * 4..row * 4 + 4 {
                let (r, _) = ui.allocate_exact_size(vec2(KNOB.0, high), Sense::hover());
                show_dial(d, ui, live, i, r, wish);
            }
        });
    }
}

fn show_dial(
    d: &Drawing,
    ui: &mut Ui,
    live: &mut Live,
    i: usize,
    cell: Rect,
    wish: &mut Option<Wish>,
) {
    let dial = &d.dials[i];
    let top = cell.center().y - KNOB.1 / 2.0;
    let c = pos2(cell.center().x, top + 27.0);
    let place = Rect::from_center_size(c, vec2(52.0, 52.0));
    let hit = ui.interact(place, Id::unique("dial").with(i), Sense::click_and_drag());
    let rest = d.rest_of(i);
    let p = ui.painter();
    let number = (i + 1).to_string();
    let corner = pos2(cell.left() + 6.0, top + 8.0);
    p.text(corner, Align2::LEFT_CENTER, number, FontId::proportional(10.5), skin().faint);
    let face = if hit.hovered() || hit.dragged() { skin().lifted } else { skin().plate };
    let small = FontId::proportional(11.0);
    let name = |y: f32, text: &str, ink: Color32| {
        let words = p.layout_no_wrap(text.into(), small.clone(), ink);
        let wide = words.size().x.min(cell.width() - 6.0);
        let at = pos2(cell.center().x - wide / 2.0, top + y - words.size().y / 2.0);
        let room = Rect::from_min_size(at, vec2(wide, words.size().y));
        p.with_clip_rect(room.intersect(p.clip_rect())).galley(at, words, ink);
    };
    if let Some(rest) = rest {
        let touched = live.asked[i].is_some();
        let now = live.turns[i].or(live.asked[i]).unwrap_or(rest);
        arc(p, c, 21.0, 0.0, 1.0, Stroke::new(3.0, skin().rail));
        let ink = if touched { skin().gold } else { skin().dim };
        arc(p, c, 21.0, rest.min(now), rest.max(now), Stroke::new(3.0, ink));
        p.circle_filled(c + needle(now) * 21.0, 3.0, ink);
        p.circle(c, 15.5, face, Stroke::new(1.0, skin().edge));
        let mark = [c + needle(now) * 6.0, c + needle(now) * 14.0];
        p.line_segment(mark, Stroke::new(2.5, skin().text));
        // How far the sound takes it, and where it is now.
        if let Some(f) = dial.follows {
            let to = (now + f.reach).clamp(0.0, 1.0);
            let ink = if live.hears { skin().gold } else { skin().faint };
            arc(p, c, 26.0, now.min(to), now.max(to), Stroke::new(1.5, ink));
            if let Some(at) = live.played[i].filter(|_| live.hears) {
                p.circle_filled(c + needle(at) * 26.0, 3.0, skin().gold);
            }
        }
        // Where the control is, when it has not met the knob yet.
        let goal = live.asked[i].unwrap_or(rest);
        if let Some(away) = live.midi.place(i).filter(|v| (v - goal).abs() >= NEAR) {
            p.circle_stroke(c + needle(away) * 21.0, 3.5, Stroke::new(1.5, skin().alert));
        }
        let first = dial.links.iter().find(|l| d.rests(l).is_some());
        if let Some(link) = first {
            let (what, whose) = names(d, link);
            let what = if hit.dragged() || hit.hovered() {
                let knob = link.what.knob();
                format!("{what} {}", said(knob, knob.value(link.at(now))))
            } else {
                what
            };
            name(60.0, &what, skin().text);
            let more = dial.links.len() - 1;
            let whose = if more > 0 { format!("{whose} +{more}") } else { whose };
            let whose = match dial.follows {
                Some(f) => format!("{}, {whose}", f.part.name()),
                None => whose,
            };
            name(74.0, &whose, skin().dim);
        }
        let turned = turn(ui, &hit, live.asked[i].unwrap_or(rest), rest);
        if hit.double_clicked() {
            live.asked[i] = None;
        } else if hit.dragged() && hit.drag_delta() != vec2(0.0, 0.0) {
            live.asked[i] = Some(turned);
        }
    } else {
        p.circle(c, 15.5, Color32::TRANSPARENT, Stroke::new(1.0, skin().rail));
        let cross = Rect::from_center_size(c, vec2(14.0, 14.0));
        icons::plus(p, cross, if hit.hovered() { skin().text } else { skin().dim });
        if let Some(link) = dial.links.first() {
            let (what, whose) = names(d, link);
            name(60.0, &what, skin().dim);
            name(74.0, &whose, skin().dim);
        }
    }

    let id = Id::unique("dial menu").with(i);
    let opens = if rest.is_some() {
        hit.secondary_clicked()
    } else {
        hit.clicked() || hit.secondary_clicked()
    };
    if opens && !live.midi.teaches {
        live.picking = Some((i, None));
        Popup::open_id(ui.ctx(), id);
    }
    let shown = Popup::from_response(&hit)
        .id(id)
        .open_memory(None)
        .frame(menu_frame())
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let picked = live.picking.filter(|(k, _)| *k == i).and_then(|(_, s)| s);
            let (next, done) = show_choices(d, ui, i, picked, wish);
            live.picking = Some((i, next));
            if done {
                ui.close();
            }
        });
    if shown.is_none() && !hit.dragged() && !live.midi.teaches {
        hit.on_hover_text(if rest.is_some() {
            "Drag it up and down. Double click: back to the drawing. Right click: what it moves."
        } else {
            "Choose what this knob moves"
        });
    }
    teach(ui, &live.midi, Touch::Dial(i as u8), cell.shrink(1.0), wish);
}

/// What a knob moves, and what it could. Returns whose knobs to show next, and whether
/// the choice is made.
fn show_choices(
    d: &Drawing,
    ui: &mut Ui,
    i: usize,
    source: Option<Source>,
    wish: &mut Option<Wish>,
) -> (Option<Source>, bool) {
    let dial = &d.dials[i];
    let mut chosen: Option<Link> = None;
    let mut next = source;
    let has = |pad: Option<Pad>, what: Target| {
        Some(dial.links.iter().any(|l| (l.pad, l.what) == (pad, what)))
    };
    match source {
        None => {
            for (k, link) in dial.links.iter().enumerate() {
                show_link(d, ui, i, k, link, wish);
            }
            if !dial.links.is_empty() {
                show_follow(d, ui, i, wish);
                ui.separator();
            }
            if dial.links.len() >= LINKS {
                return (None, false);
            }
            if item(ui, icons::sun, "Light", "of the whole stage", has(None, Target::Opacity))
                .clicked()
            {
                chosen = Some(Link::new(None, Target::Opacity));
            }
            let room = ScrollArea::vertical().max_height(300.0).id_salt("sources");
            room.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for pad in d.pads().into_iter().rev() {
                    let some = Some(dial.links.iter().any(|l| l.pad == Some(pad)));
                    let hint = "opacity, place, size\u{2026}";
                    if item(ui, icons::layers, &name_of(d, pad), hint, some).clicked() {
                        next = Some(Source::Pad(pad));
                    }
                }
                for e in d.effects.iter().filter(|e| !e.off && gpu::knows(e.filter)) {
                    let mine = |l: &Link| matches!(l.what, Target::Effect { id, .. } if id == e.id);
                    let some = Some(dial.links.iter().any(mine));
                    let hint = "on the whole sheet";
                    if item(ui, icons::effects, e.filter.spec().name, hint, some).clicked() {
                        next = Some(Source::Effect(e.id));
                    }
                }
            });
            if d.effects.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let text = "Effects of the whole sheet come here too.";
                    ui.label(RichText::new(text).size(11.0).color(skin().faint));
                });
                ui.add_space(5.0);
            }
        }
        Some(source) => {
            if item(ui, icons::back, "Back", "to the others", None).clicked() {
                next = None;
            }
            let (pad, all) = match source {
                Source::Pad(pad) => (Some(pad), Target::OWN.to_vec()),
                Source::Effect(id) => {
                    let e = d.effects.iter().find(|e| e.id == id);
                    let all = e.map(|e| {
                        let some = 0..=e.filter.spec().knobs.len() as u8;
                        some.map(|knob| Target::Effect { id, filter: e.filter, knob }).collect()
                    });
                    (None, all.unwrap_or_default())
                }
            };
            for what in all {
                let hint = match what {
                    Target::Opacity => "how much it is seen",
                    Target::X => "left and right",
                    Target::Y => "up and down",
                    Target::Size => "from the middle",
                    Target::Turn => "around the middle",
                    _ => "of the effect",
                };
                if item(ui, icons::curved, what.knob().name, hint, has(pad, what)).clicked() {
                    chosen = Some(Link::new(pad, what));
                }
            }
        }
    }
    let Some(link) = chosen else {
        return (next, false);
    };
    // Chosen again, it goes.
    let mut dial = dial.clone();
    let count = dial.links.len();
    dial.links.retain(|l| (l.pad, l.what) != (link.pad, link.what));
    if dial.links.len() == count {
        dial.links.push(link);
    }
    *wish = Some(Wish::Dial(i, dial, false));
    (None, true)
}

/// The sound that turns a knob, and how far.
fn show_follow(d: &Drawing, ui: &mut Ui, i: usize, wish: &mut Option<Wish>) {
    let dial = &d.dials[i];
    let mut follows = dial.follows;
    let mut slides = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new("Turned by the sound").size(12.5).color(skin().text));
    });
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.add_space(9.0);
        if choice(ui, "No", follows.is_none()).clicked() {
            follows = None;
        }
        for part in Part::ALL {
            let on = follows.is_some_and(|f| f.part == part);
            if choice(ui, part.name(), on).clicked() {
                let reach = follows.map(|f| f.reach);
                let new = Follow::new(part, d.rest_of(i).unwrap_or(0.0));
                follows = Some(Follow { reach: reach.unwrap_or(new.reach), ..new });
            }
        }
        ui.add_space(8.0);
    });
    if let Some(f) = &mut follows {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let (r, _) = ui.allocate_exact_size(vec2(42.0, 18.0), Sense::hover());
            let font = FontId::proportional(11.0);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "reach", font, skin().faint);
            slides = slider(ui, 150.0, &mut f.reach, -1.0..=1.0).dragged();
            ui.add_space(8.0);
            let value = format!("{:+.0} %", f.reach * 100.0);
            ui.label(RichText::new(value).size(11.0).color(skin().text));
        });
    }
    ui.add_space(5.0);
    if follows != dial.follows {
        *wish = Some(Wish::Dial(i, Dial { follows, ..dial.clone() }, slides));
    }
}

/// Something that a knob moves: from where, to where, and how to be rid of it.
fn show_link(d: &Drawing, ui: &mut Ui, i: usize, k: usize, link: &Link, wish: &mut Option<Wish>) {
    let (what, whose) = names(d, link);
    let knob = link.what.knob();
    ui.push_id(k, |ui| {
        ui.set_max_width(290.0);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(format!("{what}, {whose}")).size(12.5).color(skin().text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                let (r, hit) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                let ink = if hit.hovered() { skin().text } else { skin().faint };
                icons::clear(ui.painter(), r.shrink(4.0), ink);
                if hit.on_hover_text("The knob leaves it alone").clicked() {
                    let mut dial = d.dials[i].clone();
                    dial.links.remove(k);
                    *wish = Some(Wish::Dial(i, dial, false));
                }
            });
        });
        let (mut from, mut to) = (link.from, link.to);
        for (word, at) in [("down", &mut from), ("up", &mut to)] {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let (r, _) = ui.allocate_exact_size(vec2(42.0, 18.0), Sense::hover());
                let font = FontId::proportional(11.0);
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, word, font, skin().faint);
                slider(ui, 150.0, at, 0.0..=1.0);
                ui.add_space(8.0);
                let value = said(knob, knob.value(*at));
                ui.label(RichText::new(value).size(11.0).color(skin().text));
            });
        }
        if (from, to) != (link.from, link.to) {
            let mut dial = d.dials[i].clone();
            dial.links[k] = Link { from, to, ..*link };
            *wish = Some(Wish::Dial(i, dial, true));
        }
    });
}

/// How much of a loop is drawn.
fn ring(ui: &Ui, c: Pos2, share: f32) {
    ui.painter().circle_stroke(c, 5.0, Stroke::new(2.0, skin().rail));
    let points = (0..=(share * 24.0) as usize).map(|i| {
        let a = i as f32 / 24.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        c + vec2(a.cos(), a.sin()) * 5.0
    });
    ui.painter().add(Shape::line(points.collect(), Stroke::new(2.0, skin().gold)));
}

fn grant(app: &mut App, wish: Wish) {
    let Some(live) = &mut app.live else {
        return;
    };
    let on = |live: &Live, d: &Drawing| -> Vec<Pad> {
        d.pads().into_iter().filter(|p| live.show.is_on(*p)).collect()
    };
    match wish {
        Wish::Press(pad) => live.show.press(pad),
        Wish::Alone(pad) => live.show.play(&[pad]),
        Wish::Solo(pad, more) => live.show.toggle_solo(pad, more),
        Wish::Choose(pad) => {
            if let Some(top) = app.drawing.layers_of(pad).pop() {
                app.choose_layer(top);
            }
        }
        Wish::Play(i) => {
            if let Some(scene) = app.drawing.scenes.get(i) {
                live.show.play(&present(&app.drawing, scene));
            }
        }
        Wish::Keep => {
            let pads = on(live, &app.drawing);
            if pads.is_empty() {
                app.note = "Start some pads first: a scene keeps those that play.".into();
                return;
            }
            app.remember_on(icons::live, "New scene", "");
            let i = app.drawing.scenes.len();
            let name = format!("Scene {}", i + 1);
            app.panel.rename(Named::Scene(i), &name, false);
            app.drawing.scenes.push(Scene { name, pads });
        }
        Wish::Renew(i) => {
            let pads = on(live, &app.drawing);
            let name = app.drawing.scenes[i].name.clone();
            app.remember_on(icons::live, "Change scene", &name);
            app.drawing.scenes[i].pads = pads;
        }
        Wish::Rename(i) => {
            let name = app.drawing.scenes[i].name.clone();
            app.panel.rename(Named::Scene(i), &name, false);
        }
        Wish::Remove(i) => {
            let name = app.drawing.scenes[i].name.clone();
            app.remember_on(icons::live, "Remove scene", &name);
            app.drawing.scenes.remove(i);
        }
        Wish::DropTurn => app.drop_loops(false),
        Wish::Record => app.toggle_recording(),
        Wish::DropAll => app.drop_loops(true),
        Wish::Dial(i, dial, slides) => {
            let name = format!("Knob {}", i + 1);
            let old = &app.drawing.dials[i];
            let (same, starts) = (old.links == dial.links, old.follows.is_none());
            if slides {
                app.hold(icons::live, "Range of a knob", &name);
            } else if same {
                app.remember_on(icons::live, "Change the sound that turns it", &name);
            } else {
                app.remember_on(icons::live, "Change what it moves", &name);
            }
            if let Some(live) = &mut app.live {
                if !slides && !same {
                    // It points at the drawing again.
                    live.asked[i] = None;
                }
                // Who asks for the sound wants to see what it does.
                live.hears |= starts && dial.follows.is_some();
            }
            app.drawing.dials[i] = dial;
        }
        Wish::Teach(touch) => live.midi.want(touch),
        Wish::Close => app.toggle_live(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nigredo::{Sample, Settings};

    const VIEW: View = View { origin: pt(0.0, 0.0), scale: 1.0, paper: None };

    fn stroke(d: &mut Drawing, pass: Option<u32>) {
        let samples = (0..8).map(|i| Sample {
            at: pt(10.0 + i as f32 * 5.0, 30.0),
            time: i as f32 * 0.05,
            pressure: None,
            sound: 0.0,
        });
        let samples = samples.collect();
        let again = pass.map(|pass| Again { at: 0.0, pace: 1.0, times: 1, fades: None, pass });
        d.draw(Mark {
            settings: Settings::default(),
            patch: None,
            samples,
            centre: pt(0.0, 0.0),
            again,
            place: None,
            twin: None,
            import: None,
        });
    }

    fn drawn(t: &Arc<Take>) {
        let baker = Baker::new();
        baker.want(vec![t.clone()]);
        let start = Instant::now();
        while t.share() < 1.0 {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_control_takes_a_knob_when_it_meets_it() {
        assert!(!meets(0.5, None, 0.1) && !meets(0.5, Some(0.1), 0.3));
        assert!(meets(0.5, Some(0.3), 0.8) && meets(0.5, Some(0.8), 0.2));
        assert!(meets(0.5, None, 0.52));
        // Once it holds it, it can go as fast as it wants.
        assert!(meets(0.5, Some(0.5), 1.0));
    }

    #[test]
    fn a_pad_goes_back_at_once_and_a_jam_does_not_stop_its_loop() {
        let mut d = Drawing::with_seed(1);
        d.clock.length = 1.0;
        stroke(&mut d, None);
        let first = d.clone();
        let mut reel = Reel::new(Take::new(d.clone(), VIEW, [64, 48]));
        let go = |reel: &mut Reel, d: &Drawing| reel.follow(d.clone(), VIEW, [64, 48]);
        let base = reel.take.clone();
        drawn(&base);

        // Two gestures: the loop with the first one goes on being drawn.
        stroke(&mut d, Some(1));
        go(&mut reel, &d);
        let one = reel.next.clone().unwrap();
        stroke(&mut d, Some(2));
        go(&mut reel, &d);
        assert!(Arc::ptr_eq(reel.next.as_ref().unwrap(), &one));
        drawn(&one);
        let next = reel.next.take().unwrap();
        reel.turn_to(next);
        go(&mut reel, &d);
        assert_eq!(reel.next.as_ref().unwrap().drawing.layers[0].marks.len(), 3);

        // The last one goes: what plays is right already.
        d.layers[0].marks.pop();
        go(&mut reel, &d);
        assert!(Arc::ptr_eq(&reel.take, &one) && reel.next.is_none());
        // All of them: the first loop comes back, without waiting.
        go(&mut reel, &first);
        assert!(Arc::ptr_eq(&reel.take, &base) && reel.next.is_none());
        // One of the middle goes, and one comes: the nearest plays meanwhile.
        stroke(&mut d, Some(3));
        d.layers[0].marks.remove(1);
        go(&mut reel, &d);
        assert!(Arc::ptr_eq(&reel.take, &base) && reel.next.is_some());
    }
}
