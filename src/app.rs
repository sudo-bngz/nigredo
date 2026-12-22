use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, PointerButton, Popup, Pos2,
    Rect, Sense, TouchPhase, Ui, ViewportCommand, pos2, vec2,
};
use nigredo::geometry::{Bounds, Station, pt};
use nigredo::patch::{Family, Kind, Preset};
use nigredo::render::View;
use nigredo::track::{Excerpt, Track};
use nigredo::{Clock, Colour, Drawing, Ink, Layer, Mark, Patch, Sample, Settings, Shape, Tool};

use crate::ear::Ear;
use crate::export_screen::{ExportScreen, Habits, Outcome};
use crate::layers::{self, History, Moment, Panel, last_mark};
use crate::music::{Music, OUTLINE};
use crate::projector::Projector;
use crate::rack::{Live, Rack};
use crate::sheet::{self, Sheet};
use crate::surface::{Plates, Surface};
use crate::toolbar::Affect;
use crate::{tablet, toolbar};

/// What is around a sheet that has a format.
const TABLE: Color32 = Color32::from_rgb(92, 92, 92);

const HELP: &str = "\
f v i b s    shapes, speed, ink, blots, shards
l w g u a    letters, web, roots, brush, audio
up down      size
left right   chaos
o            style: fill or line
x            foreground or background color
t            opacity: 100, 50, 15
m k p        mirror, kaleidoscope, echo
j q y        displace, glitch, gradient
c n d        color switcher, sound, blindness
space        patch: modules and cables
enter        play and pause
r            reroll: same gestures, new chance
e            export: pictures, films, outlines
cmd/ctrl n   clear: new sheet
z            guides: center, thirds, zones that Instagram covers
tab          hide the toolbar
h            this help

cmd/ctrl z   undo, and shift to redo (cables in the rack)
cmd/ctrl l   layers, and shift n for a new one";

/// What plays on the sheet.
pub struct Film {
    pub runs: bool,
    /// Seconds since the beginning of the loop.
    pub now: f32,
    projector: Projector,
    /// The drawing as the projector last got it.
    copy: Arc<Drawing>,
    /// The drawing has changed since.
    stale: bool,
}

pub struct App {
    pub drawing: Drawing,
    pub settings: Settings,
    /// The foreground colour, kept while drawing with the background.
    pub colour: Colour,
    /// Kept while the style is fill.
    pub line_weight: f32,
    /// Hides a mark until it is finished.
    pub blind: bool,
    /// The mark under the hand.
    wet: Option<Mark>,
    surface: Option<Surface>,
    plates: Plates,
    pub panel: Panel,
    history: History,
    /// The opacity of the layer is being dragged.
    fading: bool,
    /// Where the sheet lies in the window.
    canvas: Rect,
    /// The whole space around it.
    table: Rect,
    /// The part of the plane that it shows.
    place: Bounds,
    /// Its format, or `None` when it fills the window.
    pub sheet: Option<Sheet>,
    pub guides: bool,
    /// The space the toolbar took in the last frame.
    bar_height: f32,
    /// The open audio input, or why it could not be opened.
    pub ear: Option<Result<Ear, String>>,
    /// The chosen input, or `None` for the default one.
    pub input: Option<String>,
    /// The inputs offered in the menu, read when it opens.
    pub inputs: Vec<String>,
    pub gain: f32,
    touch_force: Option<f32>,
    /// Whether drawing the current mark has become slow.
    heavy: bool,
    last_frame: f64,
    habits: Habits,
    /// Takes the whole window while it is open.
    export: Option<ExportScreen>,
    /// What the rack holds, whether or not it is what draws.
    pub patch: Arc<Patch>,
    /// Whether marks are made by the patch rather than by the toolbar.
    pub playing: bool,
    pub rack_open: bool,
    rack: Rack,
    /// The patch as the toolbar last made it: replaced as long as it is untouched.
    untouched: Option<Arc<Patch>>,
    /// The last mark is still wet, and follows the patch.
    pending: bool,
    /// The film: `None` while the sheet is still.
    pub film: Option<Film>,
    /// Seconds of a loop.
    pub length: f32,
    pub music: Music,
    pub note: String,
    pub bar: bool,
    pub help: bool,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        drawing: Drawing,
        out: PathBuf,
        track: Option<PathBuf>,
    ) -> Self {
        let mut music = Music::default();
        if let Some(path) = track {
            music.open(&cc.egui_ctx, path);
        }
        tablet::watch();
        cc.egui_ctx.set_theme(egui::Theme::Light);
        Self {
            drawing,
            settings: Settings::default(),
            colour: [0; 3],
            line_weight: 2.0,
            blind: false,
            wet: None,
            surface: None,
            plates: Plates::default(),
            panel: Panel::default(),
            history: History::default(),
            fading: false,
            canvas: Rect::NOTHING,
            table: Rect::NOTHING,
            place: Bounds { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 },
            sheet: None,
            guides: false,
            bar_height: 0.0,
            ear: None,
            input: None,
            inputs: Vec::new(),
            gain: 1.0,
            touch_force: None,
            heavy: false,
            last_frame: 0.0,
            habits: Habits::new(out),
            export: None,
            patch: Arc::default(),
            playing: false,
            rack_open: false,
            rack: Rack::default(),
            untouched: Some(Arc::default()),
            pending: false,
            film: None,
            length: 8.0,
            music,
            note: String::new(),
            bar: true,
            help: false,
        }
    }

    fn keys(&mut self, ui: &Ui) {
        // An open menu, such as the colour picker, may be taking text.
        if Popup::is_any_open(ui.ctx()) || self.panel.types() {
            return;
        }
        // Before the letters, which would take them.
        let both = Modifiers::COMMAND | Modifiers::SHIFT;
        if ui.input_mut(|i| i.consume_key(both, Key::N)) && self.wet.is_none() {
            self.settle();
            self.remember();
            self.add_layer();
            self.panel.open = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L)) {
            self.panel.open = !self.panel.open;
        }
        if !self.rack_open {
            if ui.input_mut(|i| i.consume_key(both, Key::Z)) {
                self.undo(false);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                self.undo(true);
            }
        }
        // Letters and arrows only: digits and brackets move between layouts.
        let hit = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        for (tool, key) in [
            (Tool::Shape, Key::F),
            (Tool::Speed, Key::V),
            (Tool::Ink, Key::I),
            (Tool::Blot, Key::B),
            (Tool::Shard, Key::S),
            (Tool::Type, Key::L),
            (Tool::Web, Key::W),
            (Tool::Roots, Key::G),
            (Tool::Bristle, Key::U),
            (Tool::Mic, Key::A),
        ] {
            if hit(key) {
                self.choose_tool(tool);
            }
        }
        let s = &mut self.settings;
        if hit(Key::ArrowUp) {
            s.size = (s.size * 1.15).min(200.0);
        }
        if hit(Key::ArrowDown) {
            s.size = (s.size / 1.15).max(1.0);
        }
        if hit(Key::ArrowRight) {
            s.chaos = (s.chaos + 0.05).min(1.0);
        }
        if hit(Key::ArrowLeft) {
            s.chaos = (s.chaos - 0.05).max(0.0);
        }
        if hit(Key::T) {
            s.opacity = next_tone(s.opacity);
        }
        if hit(Key::M) {
            if self.playing {
                self.choose_affect(Affect::Mirror);
            } else {
                self.settings.mirror = self.settings.mirror.next();
            }
        }
        if hit(Key::O) {
            self.toggle_line();
        }
        if hit(Key::X) {
            self.swap_ink();
        }
        for (affect, key) in [
            (Affect::Kaleidoscope, Key::K),
            (Affect::Echo, Key::P),
            (Affect::Displace, Key::J),
            (Affect::Glitch, Key::Q),
            (Affect::Gradient, Key::Y),
            (Affect::Switcher, Key::C),
            (Affect::Sound, Key::N),
        ] {
            if hit(key) {
                self.choose_affect(affect);
            }
        }
        if hit(Key::D) {
            self.blind = !self.blind;
        }
        if hit(Key::Z) {
            self.guides = !self.guides;
        }
        if hit(Key::H) {
            self.help = !self.help;
        }
        if hit(Key::Tab) {
            self.bar = !self.bar;
        }
        if hit(Key::Enter) {
            self.toggle_film(ui);
        }
        if hit(Key::Space) || (self.rack_open && hit(Key::Escape)) {
            self.toggle_rack();
        }
        if self.rack_open && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
            let mut patch = (*self.patch).clone();
            self.rack.undo(&mut patch);
            self.repatch(patch);
        }
        // These replace the sheet, so they wait for the hand to lift.
        if self.wet.is_none() {
            if hit(Key::E) {
                self.open_export(ui);
            }
            if hit(Key::R) {
                self.reroll();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
                self.new_sheet();
            }
        }
    }

    pub fn toggle_film(&mut self, ui: &Ui) {
        if let Some(film) = &mut self.film {
            film.runs = !film.runs;
            return;
        }
        self.film = Some(Film {
            runs: true,
            now: 0.0,
            projector: Projector::new(ui.ctx().clone()),
            copy: Arc::new(self.drawing.clone()),
            stale: false,
        });
        // The projector takes over: the sheet is drawn again when it ends.
        self.surface = None;
        if !self.drawing.moves() && !(self.playing && self.patch.moves()) {
            self.note = if self.drawing.excerpt.is_some() {
                "Nothing moves to the music yet: in the rack (Space), add a Track \
                 and plug its Kick into a knob, then draw."
            } else {
                "Nothing moves yet: plug an LFO in the rack (Space), \
                 or draw with Displace or Glitch."
            }
            .into();
        }
    }

    /// Back to the still drawing.
    pub fn stop_film(&mut self) {
        self.music.rest();
        self.plates.clear();
        self.film = None;
        self.drawing.clock.now = 0.0;
    }

    /// Takes the track that has just been read, if there is one.
    fn receive(&mut self, ui: &Ui) {
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(path) = dropped {
            self.music.open(ui.ctx(), path);
        }
        match self.music.received() {
            Some(Ok(track)) => self.put_on(ui, track),
            Some(Err(problem)) => self.note = problem,
            None => {}
        }
    }

    /// Puts a track on, and plays its first bars.
    pub fn put_on(&mut self, ui: &Ui, track: Track) {
        self.note.clear();
        self.music.tempo = track.tempo;
        self.music.outline = track.outline(OUTLINE);
        // A loop is taken whole. A track begins with its first kick.
        let from = if track.seconds() < 20.0 { 0.0 } else { track.first_kick() };
        self.drawing.excerpt = Some(Excerpt { track: Arc::new(track), from });
        self.set_bars(4);
        self.changed();
        if !self.film.as_ref().is_some_and(|f| f.runs) {
            self.toggle_film(ui);
        }
        if let Some(film) = &mut self.film {
            film.now = 0.0;
        }
    }

    pub fn take_off(&mut self) {
        self.plates.clear();
        self.surface = None;
        self.drawing.excerpt = None;
        self.music.rest();
        self.length = (self.length * 2.0).round().clamp(2.0, 120.0) / 2.0;
        self.changed();
    }

    /// Loops this many bars from where the excerpt begins, or all that is left
    /// of the track with 0.
    pub fn set_bars(&mut self, bars: u32) {
        let Some(excerpt) = &self.drawing.excerpt else {
            return;
        };
        self.music.bars = bars;
        let left = (excerpt.track.seconds() - excerpt.from).max(1.0);
        let length = bars as f32 * 240.0 / self.music.tempo;
        self.length = if bars == 0 { left } else { length.min(left.max(4.0)) };
    }

    /// Moves the beginning of the excerpt.
    pub fn start_at(&mut self, from: f32) {
        if let Some(excerpt) = &mut self.drawing.excerpt
            && excerpt.from != from
        {
            excerpt.from = from.max(0.0);
            self.set_bars(self.music.bars);
            self.changed();
            if let Some(film) = &mut self.film {
                film.now = 0.0;
            }
        }
    }

    /// Moves the clock on, and shows the frame that it is time for.
    fn show_film(&mut self, ui: &Ui, sheet: Rect) {
        let Some(film) = &mut self.film else {
            return;
        };
        if film.runs {
            let excerpt = self.drawing.excerpt.as_ref();
            film.now = match self.music.play(excerpt, self.length, film.now) {
                Some(heard) => heard,
                None => (film.now + ui.input(|i| i.stable_dt).min(0.2)).rem_euclid(self.length),
            };
            ui.ctx().request_repaint();
        } else {
            self.music.rest();
        }
        film.now = film.now.min(self.length);
        self.drawing.clock = Clock { now: film.now, length: self.length };
        if std::mem::take(&mut film.stale) {
            film.copy = Arc::new(self.drawing.clone());
        }
        let wet = self.wet.as_ref().filter(|_| !self.blind);
        let clock = self.drawing.clock;
        let frame = film.projector.show(
            ui.ctx(),
            &film.copy,
            clock,
            wet,
            (sheet.size(), self.place),
            film.runs,
        );
        if let Some(texture) = frame {
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let place = Rect::from_min_size(sheet.min, sheet.size());
            ui.painter().image(texture.id(), place, whole, Color32::WHITE);
        } else {
            let [r, g, b] = self.drawing.paper;
            ui.painter().rect_filled(sheet, 0.0, Color32::from_rgb(r, g, b));
        }
    }

    /// Tells the projector that the drawing is no longer the one it has.
    fn changed(&mut self) {
        if let Some(film) = &mut self.film {
            film.stale = true;
        }
    }

    /// With the rack open, a tool is one more module. Otherwise it is the tool.
    pub fn choose_tool(&mut self, tool: Tool) {
        if self.rack_open {
            self.add_module(tool.kind());
        } else {
            self.playing = false;
            self.settings.tool = tool;
        }
    }

    pub fn choose_affect(&mut self, affect: Affect) {
        if self.rack_open {
            self.add_module(affect.kind());
        } else {
            self.playing = false;
            affect.toggle(&mut self.settings);
        }
    }

    fn add_module(&mut self, kind: Kind) {
        let mut patch = (*self.patch).clone();
        patch.insert(kind);
        self.repatch(patch);
    }

    pub fn toggle_rack(&mut self) {
        if self.wet.is_some() {
            return;
        }
        self.rack_open = !self.rack_open;
        if !self.rack_open {
            self.settle();
            return;
        }
        if !self.playing && self.untouched.as_ref() == Some(&self.patch) {
            self.patch = Arc::new(Patch::from_settings(&self.settings));
            self.untouched = Some(self.patch.clone());
        }
        self.playing = true;
        self.rack.start(&self.patch);
        // A mark made with this very patch is still in its hands.
        let own = |m: &Mark| match &m.patch {
            Some(patch) => *patch == self.patch,
            None => Patch::from_settings(&m.settings) == *self.patch,
        };
        self.pending =
            self.drawing.layers[self.drawing.active].marks.last().is_some_and(|p| own(&p.mark));
        if self.pending {
            // It has to be wet again.
            self.surface = None;
        }
    }

    pub fn leave_patch(&mut self) {
        self.settle();
        self.rack_open = false;
        self.playing = false;
    }

    /// Takes a new state of the patch, and shows it on the wet mark.
    fn repatch(&mut self, patch: Patch) {
        if patch == *self.patch {
            return;
        }
        self.patch = Arc::new(patch);
        if !self.pending {
            return;
        }
        if let Some(last) = last_mark(&mut self.drawing) {
            last.patch = Some(self.patch.clone());
        }
        self.changed();
        if self.film.is_some() {
            return;
        }
        let shapes = self.last_shapes();
        if let Some(surface) = &mut self.surface {
            surface.show_wet(&shapes);
        }
    }

    fn last_shapes(&self) -> Vec<Shape> {
        let last = self.drawing.layers[self.drawing.active].marks.last();
        let scene = self.drawing.scene(self.drawing.clock);
        last.map_or_else(Vec::new, |p| p.mark.expand_at(scene, p.id))
    }

    /// Lets the last mark dry: it no longer follows the patch.
    pub fn settle(&mut self) {
        if std::mem::take(&mut self.pending) && self.film.is_none() {
            let shapes = self.last_shapes();
            if let Some(surface) = &mut self.surface {
                surface.dry(&shapes);
            }
        }
    }

    fn show_rack(&mut self, ui: &mut Ui, canvas: Rect) {
        let last = self.drawing.layers[self.drawing.active].marks.last();
        let last = last.and_then(|p| p.mark.samples.last());
        let now = Station {
            at: last.map_or(pt(300.0, 200.0), |s| s.at),
            weight: 0.5,
            time: ui.input(|i| i.time) as f32,
            sound: self.level(),
            ..Station::default()
        };
        let clock = self.drawing.clock;
        let runs = self.film.as_ref().is_some_and(|f| f.runs);
        let excerpt = self.drawing.excerpt.clone();
        let follows = self.pending;
        let live = Live { now, clock, runs, follows, seed: self.drawing.seed, excerpt };
        let mut patch = (*self.patch).clone();
        let answer = self.rack.show(ui, canvas, &mut patch, &live, &self.settings);
        self.repatch(patch);
        if let Some(note) = answer.note {
            self.note = note;
        }
        if let Some(preset) = answer.preset {
            self.begin(ui, preset);
        }
        if answer.close {
            self.toggle_rack();
        }
    }

    /// Runs the film for a preset that needs it, with music if it needs that.
    fn begin(&mut self, ui: &Ui, preset: &Preset) {
        self.note.clear();
        match preset.family {
            Family::Music if self.drawing.excerpt.is_none() && !self.music.is_reading() => {
                self.put_on(ui, Track::groove());
                self.note = "This is the built-in groove. Music opens a track of yours.".into();
            }
            Family::Motion | Family::Music if !self.film.as_ref().is_some_and(|f| f.runs) => {
                self.toggle_film(ui);
            }
            _ => {}
        }
    }

    pub fn toggle_line(&mut self) {
        self.settings.line = match self.settings.line {
            None => Some(self.line_weight),
            Some(_) => None,
        };
    }

    /// Applies a changed line weight to the current style.
    pub fn sync_line(&mut self) {
        if let Some(width) = &mut self.settings.line {
            *width = self.line_weight.round();
        }
    }

    pub fn swap_ink(&mut self) {
        self.settings.ink = match self.settings.ink {
            Ink::Colour(_) => Ink::Paper,
            Ink::Paper => Ink::Colour(self.colour),
        };
    }

    /// The colour being drawn with, which is also the one the picker changes.
    pub fn active_colour(&self) -> Colour {
        self.settings.ink.on(self.drawing.paper)
    }

    pub fn set_active_colour(&mut self, colour: Colour) {
        match &mut self.settings.ink {
            Ink::Colour(c) => {
                *c = colour;
                self.colour = colour;
            }
            Ink::Paper => self.drawing.paper = colour,
        }
        self.changed();
    }

    /// Opens or closes the audio input to match what is in use.
    fn listen(&mut self, ui: &Ui) {
        let wanted = if self.playing {
            self.patch.uses(Kind::Mic) || self.patch.uses(Kind::Sound)
        } else {
            self.settings.tool == Tool::Mic || self.settings.sound > 0.0
        };
        if matches!(&self.ear, Some(Ok(ear)) if ear.is_lost()) {
            self.ear = Some(Err("the audio input was lost".into()));
        }
        if !wanted {
            self.ear = None;
        } else if self.ear.is_none() {
            self.ear = Some(Ear::open(self.input.as_deref()));
        }
        if matches!(self.ear, Some(Ok(_))) {
            // Keeps the meter alive, and the mark while the hand rests.
            ui.ctx().request_repaint();
        }
    }

    pub fn level(&self) -> f32 {
        match &self.ear {
            Some(Ok(ear)) => ear.level(self.gain),
            _ => 0.0,
        }
    }

    /// Keeps the drawing as it is now, for undo.
    pub fn remember(&mut self) {
        self.history.keep(Moment::of(&self.drawing));
    }

    fn undo(&mut self, back: bool) {
        if self.wet.is_some() {
            return;
        }
        if let Some(then) = self.history.step(back, Moment::of(&self.drawing)) {
            self.pending = false;
            then.put(&mut self.drawing);
            self.redraw_layers();
        }
    }

    /// Something changed in the layers: they are laid again on the sheet.
    pub fn redraw_layers(&mut self) {
        self.pending = false;
        self.surface = None;
        self.changed();
    }

    pub fn choose_layer(&mut self, i: usize) {
        if i != self.drawing.active {
            self.settle();
            self.drawing.active = i;
            self.redraw_layers();
        }
    }

    /// A new layer, over the one being drawn on.
    pub fn add_layer(&mut self) {
        let d = &mut self.drawing;
        // The first number that is free.
        let taken = |n: &usize| d.layers.iter().any(|l| l.name == format!("Layer {n}"));
        let n = (1..).find(|n| !taken(n)).unwrap_or(1);
        d.active += 1;
        d.layers.insert(d.active, Layer::new(format!("Layer {n}")));
        self.redraw_layers();
    }

    /// Follows the slider of the panel, as one step for undo.
    pub fn fade_layer(&mut self, ui: &Ui, opacity: f32) {
        if self.drawing.layers[self.drawing.active].opacity != opacity {
            if !self.fading {
                self.remember();
                self.fading = true;
            }
            self.drawing.layers[self.drawing.active].opacity = opacity;
            self.redraw_layers();
        }
        self.fading &= ui.input(|i| i.pointer.any_down());
    }

    /// The part of the plane that the sheet shows.
    pub fn place(&self) -> Bounds {
        self.place
    }

    pub fn reroll(&mut self) {
        self.remember();
        self.drawing.reroll();
        self.surface = None;
        self.changed();
        self.note.clear();
    }

    pub fn new_sheet(&mut self) {
        if !self.drawing.is_empty() {
            self.remember();
        }
        // The background is a setting of the table, not of the sheet.
        self.pending = false;
        self.drawing = Drawing {
            paper: self.drawing.paper,
            excerpt: self.drawing.excerpt.take(),
            ..Drawing::default()
        };
        // A sheet that had grown to hold everything takes its usual size.
        self.set_sheet(self.sheet);
        self.changed();
        self.note = String::new();
    }

    pub fn open_export(&mut self, ui: &Ui) {
        // Nothing is drawn meanwhile, so nothing needs to be heard.
        self.ear = None;
        self.music.rest();
        let mut habits = self.habits.clone();
        habits.sheet(self.sheet, self.place);
        // What is on the sheet is what is exported: a film while it runs, and
        // the very frame where it was paused.
        habits.film(self.film.as_ref().is_some_and(|f| f.runs), self.length);
        self.export = Some(ExportScreen::new(ui, &self.drawing, self.place, habits));
    }

    /// Returns whether the export screen has taken the window.
    fn show_export(&mut self, ui: &mut Ui) -> bool {
        let Some(screen) = &mut self.export else {
            return false;
        };
        let outcome = screen.show(ui);
        if !matches!(outcome, Outcome::Stay) {
            self.habits = screen.habits().clone();
            self.export = None;
            ui.ctx().request_repaint();
        }
        if let Outcome::Saved(path) = outcome {
            self.note = format!("saved {}", path.display());
        }
        true
    }

    fn hand(&mut self, ui: &Ui, hovered: bool) {
        let (events, now) = ui.input(|i| (i.events.clone(), i.time));
        let moves = events.iter().filter(|e| matches!(e, Event::PointerMoved(_))).count();
        // Events carry no time of their own: spread them over the frame.
        let step = (now - self.last_frame).min(0.1) / (moves + 1) as f64;
        let mut time = now - step * moves as f64;
        self.last_frame = now;
        let before = self.wet.as_ref().map(|m| m.samples.len());

        for event in events {
            match event {
                Event::Touch { force, phase, .. } => {
                    self.touch_force = match phase {
                        TouchPhase::Start | TouchPhase::Move => force,
                        TouchPhase::End | TouchPhase::Cancel => None,
                    };
                }
                Event::PointerButton {
                    pos, button: PointerButton::Primary, pressed: true, ..
                } if hovered && self.wet.is_none() => {
                    self.settle();
                    let layer = &self.drawing.layers[self.drawing.active];
                    if layer.locked || !layer.visible {
                        let why = if layer.locked { "locked" } else { "hidden" };
                        self.note = format!("{} is {why}: nothing can be drawn on it.", layer.name);
                        continue;
                    }
                    if let Some(surface) = &mut self.surface {
                        surface.expect(self.settings.ink == Ink::Paper);
                    }
                    self.wet = Some(Mark {
                        settings: self.settings,
                        patch: self.playing.then(|| self.patch.clone()),
                        samples: Vec::new(),
                        centre: sheet::centre(self.place),
                    });
                    self.note.clear();
                    self.heavy = false;
                    self.sample(pos, time);
                }
                Event::PointerMoved(pos) => {
                    self.sample(pos, time);
                    time += step;
                }
                Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => {
                    self.lift();
                }
                Event::WindowFocused(false) => self.lift(),
                _ => {}
            }
        }

        // Sound goes on while the hand rests, and must go on drawing.
        if moves == 0
            && self.ear.is_some()
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            self.sample(pos, now);
        }

        let after = self.wet.as_ref().map(|m| m.samples.len());
        if after != before
            && !self.blind
            && let (Some(mark), Some(surface)) = (&self.wet, &mut self.surface)
        {
            // Echoes are the first to go when the machine cannot follow the hand.
            // They come back once the mark is finished.
            let mut preview = mark.clone();
            if self.heavy {
                preview.settings.echoes = 0;
                preview.patch = preview.patch.map(|p| Arc::new(p.without(Kind::Echo)));
            }
            let start = std::time::Instant::now();
            let shapes =
                preview.expand_at(self.drawing.scene(self.drawing.clock), self.drawing.next_id());
            surface.show_wet(&shapes);
            self.heavy |= start.elapsed().as_millis() > 30;
        }
    }

    fn sample(&mut self, pos: Pos2, time: f64) {
        let sound = self.level();
        if let Some(mark) = &mut self.wet {
            let zoom = self.canvas.width() / (self.place.x1 - self.place.x0);
            let at = (pos - self.canvas.min) / zoom + vec2(self.place.x0, self.place.y0);
            mark.samples.push(Sample {
                at: pt(at.x, at.y),
                time: time as f32,
                pressure: tablet::pressure().or(self.touch_force),
                sound,
            });
        }
    }

    fn lift(&mut self) {
        let Some(mark) = self.wet.take() else {
            return;
        };
        self.remember();
        self.drawing.draw(mark);
        self.changed();
        // With the rack open the mark waits, to follow what is done there.
        self.pending = self.rack_open;
        if self.film.is_some() {
            return;
        }
        let shapes = self.last_shapes();
        if let Some(surface) = &mut self.surface {
            if self.pending {
                surface.show_wet(&shapes);
            } else {
                surface.dry(&shapes);
            }
        }
    }

    /// Draws everything again, on a sheet of this size.
    fn redraw(&mut self, ui: &Ui, pixels: [u32; 2], view: View) {
        let (drawing, plates) = (&self.drawing, &mut self.plates);
        self.surface = Surface::new(ui.ctx(), pixels, view, drawing, self.pending, plates);
        if self.pending {
            let shapes = self.last_shapes();
            if let Some(surface) = &mut self.surface {
                surface.show_wet(&shapes);
            }
        }
    }

    /// What the toolbar and the rack leave of the window.
    fn free(&self, table: Rect) -> Rect {
        let mut free = table;
        if self.bar {
            free.min.y += self.bar_height;
        }
        if self.rack_open {
            free.max.y = self.rack.area(table).top();
        }
        free
    }

    /// Puts the sheet in the window. One that has a format is seen whole, beside
    /// the toolbar and the rack; the other one lies under them.
    fn lay(&mut self, ui: &Ui, table: Rect) {
        if self.sheet.is_none() {
            self.canvas = table;
            self.place.x1 = self.place.x0 + table.width();
            self.place.y1 = self.place.y0 + table.height();
            return;
        }
        let mut free = self.free(table);
        if self.panel.open {
            free.max.x = self.panel.area(free).left();
        }
        let r = sheet::fit(sheet::size(self.place), free.shrink(18.0));
        // On whole pixels, or the texture would be blurred.
        let scale = ui.pixels_per_point();
        let whole = |v: f32| (v * scale).round() / scale;
        let corner = pos2(whole(r.left()), whole(r.top()));
        let size = vec2(whole(r.width()), whole(r.height()));
        self.canvas = Rect::from_min_size(corner, size);
    }

    /// Gives the sheet a format, or the window with `None`. What is drawn stays
    /// where it is, around the same centre.
    pub fn set_sheet(&mut self, sheet: Option<Sheet>) {
        let centre = sheet::centre(self.place);
        self.place = match sheet {
            Some(sheet) => sheet.around(centre, &self.drawing),
            // The next frame gives it the size of the window.
            None => {
                let half = self.table.size() / 2.0;
                let corner = pt(centre.x - half.x, centre.y - half.y);
                Bounds { x0: corner.x, y0: corner.y, x1: centre.x + half.x, y1: centre.y + half.y }
            }
        };
        self.sheet = sheet;
        self.surface = None;
    }

    fn show_canvas(&mut self, ui: &mut Ui) {
        let (table, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        // The toolbar floats over the sheet, so hiding it moves nothing.
        let bar = Rect::from_min_size(table.min, vec2(table.width(), self.bar_height));
        let layers = self.panel.open.then(|| self.panel.area(self.free(table)));
        // The click that closes a menu must not leave a mark.
        let open = !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
                table.contains(p)
                    && !(self.bar && bar.contains(p))
                    && !layers.is_some_and(|r| r.contains(p))
                    && !(self.rack_open && self.rack.area(table).expand(4.0).contains(p))
                    && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id())
            });
        // The sheet holds still while the hand is down.
        if self.wet.is_none() {
            self.table = table;
            self.lay(ui, table);
        }
        let scale = ui.pixels_per_point();
        let size = self.canvas.size() * scale;
        let pixels = [size.x, size.y].map(|v| (v.round() as u32).max(1));
        let view = View {
            origin: pt(self.place.x0, self.place.y0),
            scale: pixels[0] as f32 / (self.place.x1 - self.place.x0),
            paper: Some(self.drawing.paper),
        };
        if self.film.is_none()
            && self.wet.is_none()
            && !self.surface.as_ref().is_some_and(|s| s.fits(pixels, &view))
        {
            self.redraw(ui, pixels, view);
        }
        self.hand(ui, open);
        if self.sheet.is_some() {
            ui.painter().rect_filled(table, 0.0, TABLE);
            let shade = self.canvas.translate(vec2(0.0, 3.0)).expand(3.0);
            ui.painter().rect_filled(shade, 3.0, Color32::from_black_alpha(45));
        }
        self.show_film(ui, self.canvas);
        if let Some(surface) = self.surface.as_ref().filter(|_| self.film.is_none()) {
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let size = surface.texture().resolution_vec2() / scale;
            let place = Rect::from_min_size(self.canvas.min, size);
            ui.painter().image(surface.texture().id(), place, whole, Color32::WHITE);
        }
        if self.guides {
            sheet::guides(ui.painter(), self.canvas, self.sheet);
        }
        if open && response.contains_pointer() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if self.help {
            let galley =
                ui.painter().layout_no_wrap(HELP.into(), FontId::monospace(13.0), Color32::WHITE);
            let area = Align2::CENTER_CENTER.anchor_size(table.center(), galley.size());
            ui.painter().rect_filled(area.expand(24.0), 4.0, Color32::from_black_alpha(225));
            ui.painter().galley(area.min, galley, Color32::WHITE);
        }
        if self.rack_open {
            self.show_rack(ui, table);
        }
        if self.panel.open {
            layers::show(self, ui, self.free(table));
        }
        if self.bar {
            self.bar_height = toolbar::show(self, ui, table);
        }
        if !self.note.is_empty() {
            let galley = ui.painter().layout_no_wrap(
                self.note.clone(),
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            let floor = if self.rack_open { self.rack.area(table).top() } else { table.bottom() };
            let corner = pos2(table.left(), floor) + vec2(18.0, -16.0 - galley.size().y);
            let area = Rect::from_min_size(corner, galley.size());
            ui.painter().rect_filled(area.expand(7.0), 4.0, Color32::from_black_alpha(200));
            ui.painter().galley(corner, galley, Color32::WHITE);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q)) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        if self.show_export(ui) {
            return;
        }
        self.keys(ui);
        self.receive(ui);
        self.listen(ui);
        self.show_canvas(ui);
    }
}

fn next_tone(opacity: f32) -> f32 {
    match opacity {
        o if o > 0.7 => 0.5,
        o if o > 0.3 => 0.15,
        _ => 1.0,
    }
}
