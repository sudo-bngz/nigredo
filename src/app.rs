use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Button, Color32, Context, CursorIcon, Event, FontId, Frame, Id, Key, Modal,
    Modifiers, PointerButton, Popup, Pos2, Rect, RichText, Sense, TouchPhase, Ui, ViewportCommand,
    pos2, vec2,
};
use nigredo::geometry::{Bounds, Point, Station, pt};
use nigredo::live::Pad;
use nigredo::patch::{Family, Kind, Preset};
use nigredo::project::{Cue, EXTENSION, Hand, Paper, Project};
use nigredo::render::View;
use nigredo::track::{Excerpt, Track};
use nigredo::{
    Clock, Colour, Drawing, Effect, Ink, Layer, Mark, Patch, Placed, Sample, Settings, Shape,
    Target, Tool,
};

use crate::arrange::{self, Arrange};
use crate::bench::Bench;
use crate::ear::Ear;
use crate::effects::Subject;
use crate::export_screen::{ExportScreen, Habits, Outcome};
use crate::files::{Files, Print};
use crate::gpu::Gpu;
use crate::history::{Done, History, Moment};
use crate::icons::{self, Icon};
use crate::layers::{self, Panel};
use crate::music::{Music, OUTLINE};
use crate::palette;
use crate::projector::Projector;
use crate::rack::{self, Follows, Live, Rack, Tabs, Wish};
use crate::select::Select;
use crate::sheet::{self, Sheet};
use crate::stage;
use crate::surface::{Plates, Surface};
use crate::theme::{self, PRESSED, skin};
use crate::toolbar::Affect;
use crate::{tablet, toolbar};

const HELP: &str = "\
f v i b s    shapes, speed, ink, blots, shards
l w g u a    letters, web, roots, brush, audio
up down      size
left right   chaos
shift v b x  select, plain brush, eraser
shift l r e  line, rectangle, ellipse: shift again keeps them even
shift f      fill what is around a point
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
cmd/ctrl n   clear: new sheet, and shift for a new layer
cmd/ctrl s   save, and shift for another name
cmd/ctrl i   import pictures and videos
cmd/ctrl o   open
z            guides: center, thirds, zones that Instagram covers
tab          hide the toolbar
h            this help

cmd/ctrl z   undo, and shift to redo (cables in the rack)
cmd/ctrl k   keep this version, and shift h for the history
alt click    pick a mark and its patch
cmd/ctrl 1   first patch, 2 for the second...
cmd/ctrl l   layers and effects, and shift to play live
cmd/ctrl g   group the chosen layers, and shift to ungroup
f2           rename the layer or the group
cmd/ctrl t   arrangement: space plays, cmd d copies, cmd e splits";

/// What the sheet shows for a moment instead of the drawing.
pub enum Trial {
    Effects(Subject, Vec<Effect>),
    Moment(Moment),
}

impl PartialEq for Trial {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Self::Effects(a, x), Self::Effects(b, y)) => a == b && x == y,
            (Self::Moment(a), Self::Moment(b)) => Arc::ptr_eq(&a.drawing, &b.drawing),
            _ => false,
        }
    }
}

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
    /// The brush has the colour of the paper until another tool is chosen.
    pub erasing: bool,
    /// How wide the plain brush and the line are, beside the size of the others.
    widths: [f32; 3],
    pub select: Select,
    /// The mark under the hand.
    pub wet: Option<Mark>,
    pub surface: Option<Surface>,
    plates: Plates,
    pub panel: Panel,
    /// What is played in front of people.
    pub live: Option<stage::Live>,
    /// Made the first time it is of use.
    pub gpu: Option<Gpu>,
    pub history: History,
    pub files: Files,
    /// What the person has to answer first.
    question: Option<Question>,
    ctx: Context,
    /// The track of a drawing that was opened, while it is read or when it was
    /// not found.
    cue: Option<Cue>,
    title: String,
    /// The opacity of the layer is being dragged.
    fading: bool,
    /// Where the sheet lies in the window.
    pub canvas: Rect,
    /// The whole space around it.
    pub table: Rect,
    /// A drawing for the window was opened, and has to find its middle.
    adrift: bool,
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
    pub bench: Bench,
    /// Whether marks are made by the patch rather than by the toolbar.
    pub playing: bool,
    pub rack_open: bool,
    rack: Rack,
    /// Lies under the rack when both are open.
    pub arrange: Arrange,
    /// The patch that is making the wet mark.
    maker: Option<u32>,
    /// A mark that was picked on the sheet, by its layer and its place in it. It
    /// follows the patch instead of the last one.
    picked: Option<(usize, usize)>,
    /// The next click on the sheet picks a mark.
    picking: bool,
    /// Shows where the picked mark is, since that moment.
    flash: Option<(Bounds, f64)>,
    /// Draws the sheet while a knob turns many marks at once.
    tuner: Option<(Projector, Arc<Drawing>)>,
    /// Draws the sheet when there are effects on it, and the drawing it has.
    lens: Option<(Projector, Arc<Drawing>)>,
    /// Effects that are only tried on, while the pointer is over their names.
    trial: Option<Trial>,
    /// The last mark is still wet, and follows the patch.
    pending: bool,
    /// The film: `None` while the sheet is still.
    pub film: Option<Film>,
    /// Seconds of a loop.
    pub length: f32,
    pub music: Music,
    /// Reads pictures and videos in the background.
    pub importer: crate::import::Importer,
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
        asked: Vec<PathBuf>,
    ) -> Self {
        let files = Files::new();
        let mut music = Music::default();
        if let Some(path) = track {
            music.open(&cc.egui_ctx, path);
        }
        tablet::watch();
        tablet::watch_quit(cc.egui_ctx.clone());
        theme::begin(&cc.egui_ctx);
        let mut app = Self {
            drawing,
            settings: Settings::default(),
            colour: [0; 3],
            line_weight: 2.0,
            blind: false,
            erasing: false,
            widths: [
                Settings::default().size,
                palette::first_width(Tool::Brush),
                palette::first_width(Tool::Line),
            ],
            select: Select::default(),
            wet: None,
            importer: Default::default(),
            surface: None,
            plates: Plates::default(),
            panel: Panel::default(),
            live: None,
            gpu: None,
            history: History::default(),
            ctx: cc.egui_ctx.clone(),
            question: files.lost().map(Question::Lost),
            files,
            cue: None,
            title: String::new(),
            fading: false,
            canvas: Rect::NOTHING,
            table: Rect::NOTHING,
            adrift: false,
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
            bench: Bench::default(),
            playing: false,
            rack_open: false,
            rack: Rack::default(),
            arrange: Arrange::default(),
            maker: None,
            picked: None,
            picking: false,
            flash: None,
            tuner: None,
            lens: None,
            trial: None,
            pending: false,
            film: None,
            length: 8.0,
            music,
            note: String::new(),
            bar: true,
            help: false,
        };
        let (media, drawings) = crate::import::sorted(asked);
        if let Some(path) = drawings.first() {
            app.open_file(&cc.egui_ctx, path);
        }
        app.import(&cc.egui_ctx, media);
        app
    }

    /// What a file would hold now.
    fn print(&self) -> Print {
        let d = &self.drawing;
        let (tempo, bars) = (self.music.tempo, self.music.bars);
        Print {
            versions: self.files.versions().iter().filter(|v| v.kept).cloned().collect(),
            layers: d.layers.clone(),
            groups: d.groups.clone(),
            scenes: d.scenes.clone(),
            dials: d.dials.clone(),
            effects: d.effects.clone(),
            // One that nobody touched comes and goes with the toolbar.
            patches: self.bench.stands()[..]
                .iter()
                .enumerate()
                .filter(|(i, _)| !(self.bench.fresh && *i == self.bench.at()))
                .map(|(_, s)| s.clone())
                .collect(),
            seed: d.seed,
            paper: d.paper,
            sheet: self.sheet,
            track: d.excerpt.as_ref().map(|e| (e.track.clone(), e.from)),
            // The tempo only counts with music.
            beat: d.excerpt.as_ref().map_or((0.0, 0, self.length), |_| (tempo, bars, self.length)),
        }
    }

    fn project(&self) -> Project {
        let mut drawing = self.drawing.clone();
        let excerpt = drawing.excerpt.take();
        drawing.clock = Clock { now: 0.0, length: self.length };
        let here = excerpt.map(|e| Cue {
            track: e.track.source.clone(),
            from: e.from,
            tempo: self.music.tempo,
            bars: self.music.bars,
        });
        Project {
            drawing,
            place: self.place,
            sheet: self.sheet.map(|s| Paper {
                name: s.name.into(),
                width: s.width,
                height: s.height,
                density: s.density,
            }),
            // A track that was not found is not forgotten.
            cue: here.or_else(|| self.cue.clone()),
            hand: Hand {
                settings: self.settings,
                colour: self.colour,
                patches: self.bench.stands().to_vec(),
                at: self.bench.at(),
                playing: self.playing,
            },
            versions: self.files.versions().to_vec(),
        }
    }

    /// Saves to the file of the drawing, or asks for one. Returns whether it is
    /// done.
    pub fn save(&mut self, elsewhere: bool) -> bool {
        let known = self.files.path().map(Path::to_owned).filter(|_| !elsewhere);
        let path = known.or_else(|| {
            let name = self.files.name().unwrap_or_else(|| "untitled".into());
            let dialog = self.files.dialog().set_file_name(format!("{name}.{EXTENSION}"));
            // Some systems do not add the end of the name.
            dialog.save_file().map(|p| match p.extension() {
                Some(e) if e == EXTENSION => p,
                _ => PathBuf::from(format!("{}.{EXTENSION}", p.display())),
            })
        });
        let Some(path) = path else {
            return false;
        };
        match self.project().save(&path) {
            Ok(()) => {
                self.note = format!("saved {}", path.display());
                self.files.saved(path, self.print());
                true
            }
            Err(why) => {
                self.note = format!("cannot save {}: {why}", path.display());
                false
            }
        }
    }

    /// Asks before anything would be lost, then does it.
    pub fn go_to(&mut self, ctx: &Context, next: Next) {
        if self.wet.is_some() {
            return;
        }
        if self.files.is_changed(&self.print()) {
            self.question = Some(Question::Save(next));
        } else {
            self.proceed(ctx, next);
        }
    }

    fn proceed(&mut self, ctx: &Context, next: Next) {
        match next {
            Next::Close => {
                // Nobody has to be asked again.
                self.files.take_as_saved(self.print());
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Next::Ask => {
                if let Some(path) = self.files.dialog().pick_file() {
                    self.open_file(ctx, &path);
                }
            }
            Next::Open(path) => self.open_file(ctx, &path),
            Next::New => self.new_sheet(),
        }
    }

    fn open_file(&mut self, ctx: &Context, path: &Path) {
        match Project::open(path) {
            Ok(project) => {
                self.take(ctx, project);
                let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
                self.files.opened(Some(path), Some(self.print()));
            }
            Err(why) => {
                self.files.recent.retain(|p| p != path || p.exists());
                self.note = format!("cannot open {}: {why}", path.display());
            }
        }
    }

    /// Puts a drawing on the table, in place of the one that is there.
    fn take(&mut self, ctx: &Context, project: Project) {
        self.stop_film();
        self.take_off();
        self.wet = None;
        self.pending = false;
        self.rack_open = false;
        self.history = History::from("Opened");
        self.files.put_versions(project.versions);
        self.note.clear();
        self.length = project.drawing.clock.length;
        self.drawing = project.drawing;
        self.sheet = project.sheet.map(Sheet::from);
        // In the window, the drawing keeps its centre whatever the new size.
        self.place = project.place;
        self.adrift = self.sheet.is_none();
        self.settings = project.hand.settings;
        self.colour = project.hand.colour;
        let all = self.bench.all;
        self.bench = Bench::of(project.hand.patches, project.hand.at);
        self.bench.all = all;
        self.rack.forget();
        self.playing = project.hand.playing;
        self.cue = project.cue;
        if self.cue.is_none() {
            self.music.tempo = self.drawing.round().map_or(120.0, |r| r.tempo());
        }
        if let Some(live) = &mut self.live {
            live.recorder = None;
        }
        self.load_media(ctx);
        match &self.cue {
            Some(Cue { track: Some(track), .. }) => self.music.open(ctx, track.clone()),
            Some(Cue { track: None, .. }) => self.put_on(Track::groove()),
            None => {}
        }
        self.redraw_layers();
    }

    fn keys(&mut self, ui: &Ui) {
        // An open menu, such as the colour picker, may be taking text.
        if Popup::is_any_open(ui.ctx())
            || self.panel.types()
            || self.rack.types()
            || self.question.is_some()
        {
            return;
        }
        // Before the letters, which would take them.
        let both = Modifiers::COMMAND | Modifiers::SHIFT;
        if ui.input_mut(|i| i.consume_key(both, Key::N)) && self.wet.is_none() {
            self.settle();
            self.remember_on(icons::plus, "New layer", "");
            self.add_layer();
            (self.panel.open, self.panel.history) = (true, false);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::I)) {
            self.ask_for_import(ui.ctx());
        }
        if ui.input_mut(|i| i.consume_key(both, Key::S)) {
            self.save(true);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save(false);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.go_to(ui.ctx(), Next::Ask);
        }
        if ui.input_mut(|i| i.consume_key(both, Key::L)) {
            self.toggle_live();
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::L)) {
            let shown = self.panel.open && !self.panel.history;
            (self.panel.open, self.panel.history) = (!shown, false);
        }
        self.select_keys(ui);
        palette::keys(self, ui);
        if self.wet.is_none() {
            layers::keys(self, ui);
        }
        if !self.rack_open {
            if ui.input_mut(|i| i.consume_key(both, Key::Z)) {
                self.undo(false);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                self.undo(true);
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            self.toggle_arrange(ui);
        }
        if self.arranges() && self.wet.is_none() {
            arrange::keys(self, ui);
        }
        if let Some(i) = number(ui) {
            self.choose_patch(i);
        }
        if self.live.is_some() && !self.rack_open {
            stage::keys(self, ui);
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
            if self.bench.can_restore() {
                self.restore_patch();
            } else {
                let mut patch = (**self.bench.patch()).clone();
                self.rack.undo(&mut patch);
                self.repatch(patch);
            }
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
                self.clear(ui.ctx());
            }
        }
    }

    pub fn toggle_film(&mut self, ui: &Ui) {
        if self.live.is_some() {
            self.toggle_live();
        }
        if let Some(film) = &mut self.film {
            film.runs = !film.runs;
            return;
        }
        self.film = Some(Film {
            runs: true,
            now: 0.0,
            projector: Projector::new(ui.ctx().clone()),
            copy: Arc::new(self.drawing.clone()),
            stale: true,
        });
        // The projector takes over: the sheet is drawn again when it ends.
        self.surface = None;
        if !self.drawing.moves() && !(self.playing && self.bench.patch().moves()) {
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
        self.drawing.plays = false;
    }

    /// Takes the track that has just been read, if there is one.
    fn receive(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> =
            ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if !dropped.is_empty() {
            self.take_dropped(ui.ctx(), dropped);
        }
        self.receive_media(ui);
        match self.music.received() {
            Some(Ok(track)) => {
                let waited = self.cue.is_some();
                self.put_on(track);
                if !waited {
                    self.run(ui);
                }
            }
            Some(Err(problem)) => {
                let missing = self.cue.as_ref().and_then(|c| c.track.as_deref());
                self.note = match missing.filter(|t| !t.is_file()).and_then(Path::file_name) {
                    Some(name) => format!(
                        "{} is missing. Open it again with Music: its bars are kept.",
                        name.to_string_lossy()
                    ),
                    None => problem,
                };
            }
            None => {}
        }
    }

    /// Reads a track that the person chose.
    pub fn load(&mut self, ctx: &Context, path: PathBuf) {
        // The one that is missing keeps its bars, even if it moved.
        let same = |c: &Cue| c.track.as_ref().is_some_and(|t| t.file_name() == path.file_name());
        self.cue = self.cue.take().filter(same);
        self.music.open(ctx, path);
    }

    /// Puts a track on, from its first bars or from those that a file told.
    pub fn put_on(&mut self, track: Track) {
        self.note.clear();
        // When the track arrives after its drawing, nothing was changed.
        let clean = self.cue.is_some() && !self.files.is_changed(&self.print());
        // An arrangement keeps its bars under other music.
        let bars = match self.is_arranged() && self.cue.is_none() {
            true => (self.length / self.music.bar()).round().max(1.0) as u32,
            false => 4,
        };
        if self.cue.is_none() {
            self.stretch(self.music.tempo / track.tempo);
        }
        self.music.tempo = track.tempo;
        self.music.outline = track.outline(OUTLINE);
        // A loop is taken whole. A track begins with its first kick.
        let from = if track.seconds() < 20.0 { 0.0 } else { track.first_kick() };
        self.drawing.excerpt = Some(Excerpt { track: Arc::new(track), from, every: None });
        self.set_bars(bars);
        if let Some(cue) = self.cue.take() {
            if let Some(excerpt) = &mut self.drawing.excerpt {
                excerpt.from = cue.from;
            }
            self.music.tempo = cue.tempo;
            self.set_bars(cue.bars);
        }
        if clean && self.files.path().is_some() {
            self.files.take_as_saved(self.print());
        }
        self.unheard();
        if let Some(film) = &mut self.film {
            film.now = 0.0;
        }
    }

    /// The music is another one, which even a still drawing hears.
    fn unheard(&mut self) {
        self.forget_pictures();
    }

    /// What was drawn already is not as it was.
    pub fn forget_pictures(&mut self) {
        self.plates.clear();
        (self.surface, self.lens) = (None, None);
        self.changed();
    }

    /// Runs the film, if it does not already.
    pub fn run(&mut self, ui: &Ui) {
        if !self.film.as_ref().is_some_and(|f| f.runs) {
            self.toggle_film(ui);
        }
    }

    pub fn take_off(&mut self) {
        self.cue = None;
        self.plates.clear();
        self.surface = None;
        self.drawing.excerpt = None;
        self.music.rest();
        if !self.is_arranged() {
            self.length = (self.length * 2.0).round().clamp(2.0, 120.0) / 2.0;
        }
        self.changed();
    }

    /// Loops this many bars from where the excerpt begins, or all that is left
    /// of the track with 0. Music that is shorter starts again.
    pub fn set_bars(&mut self, bars: u32) {
        let bar = self.music.bar();
        let Some(excerpt) = &mut self.drawing.excerpt else {
            return;
        };
        self.music.bars = bars;
        let left = (excerpt.track.seconds() - excerpt.from).max(1.0);
        self.length = if bars == 0 { left } else { bars as f32 * bar };
        // The end of a file is rarely exactly on its bar.
        let whole = ((left + 0.1) / bar).floor() * bar;
        let short = self.length > left + 0.1;
        excerpt.every = short.then_some(if whole > 0.0 { whole } else { left });
        self.changed();
    }

    /// Where the film ends: on a bar when there is music.
    pub fn set_end(&mut self, end: f32) {
        if self.drawing.excerpt.is_some() {
            let bars = (end / self.music.bar()).round().clamp(1.0, 512.0) as u32;
            if bars != self.music.bars {
                self.set_bars(bars);
            }
        } else {
            self.length = end.clamp(1.0, 1800.0);
        }
    }

    /// Whether some layer has a time of its own.
    fn is_arranged(&self) -> bool {
        !self.drawing.lanes.is_empty() || self.drawing.layers.iter().any(Layer::is_timed)
    }

    fn stretch(&mut self, by: f32) {
        self.drawing.stretch(by);
        self.changed();
    }

    /// Corrects the tempo. What is arranged stays on its bars.
    pub fn set_tempo(&mut self, tempo: f32) {
        self.stretch(self.music.tempo / tempo);
        self.music.tempo = tempo;
        self.set_bars(self.music.bars);
    }

    /// Goes to a moment of the film, which runs on from there if it ran.
    pub fn seek(&mut self, now: f32) {
        if let Some(film) = &mut self.film {
            film.now = now.clamp(0.0, self.length);
            self.music.rest();
        }
    }

    /// Only the times of the layers have changed.
    pub fn retimed(&mut self) {
        self.changed();
    }

    pub fn toggle_arrange(&mut self, ui: &Ui) {
        let hidden = self.rack_open;
        if hidden {
            self.toggle_rack();
        }
        self.arrange.open = hidden || !self.arrange.open;
        if self.arrange.open && self.film.is_none() {
            // It shows the film, but lets the person start it.
            self.toggle_film(ui);
            self.note.clear();
            if let Some(film) = &mut self.film {
                film.runs = false;
            }
        }
    }

    /// Opens the rack on the patch of a layer.
    pub fn edit_patch_of(&mut self, layer: usize) {
        self.choose_layer(layer);
        let maker = self.drawing.layers[layer].marks.last().and_then(|p| p.maker);
        match maker.and_then(|id| self.bench.find(|s| s.id == id)) {
            Some(i) => self.choose_patch(i),
            // The rack takes what the toolbar has just drawn.
            None => self.playing = false,
        }
        if !self.rack_open {
            self.toggle_rack();
        }
    }

    /// The arrangement, when nothing covers it.
    pub fn arranges(&self) -> bool {
        self.arrange.open && !self.rack_open
    }

    /// Moves the beginning of the excerpt.
    pub fn start_at(&mut self, from: f32) {
        if let Some(excerpt) = &mut self.drawing.excerpt
            && excerpt.from != from
        {
            excerpt.from = from.max(0.0);
            self.set_bars(self.music.bars);
            self.unheard();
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
        self.drawing.plays = true;
        if std::mem::take(&mut film.stale) {
            film.copy = Arc::new(shown(&self.drawing, self.trial.as_ref()));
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
    pub fn changed(&mut self) {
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
            self.select.on = false;
            if std::mem::take(&mut self.erasing) {
                self.settings.ink = Ink::Colour(self.colour);
            }
            let place = |tool: Tool| match tool {
                Tool::Brush => 1,
                Tool::Line => 2,
                _ => 0,
            };
            self.widths[place(self.settings.tool)] = self.settings.size;
            self.settings.size = self.widths[place(tool)];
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
        let mut patch = (**self.bench.patch()).clone();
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
        if !self.playing {
            // What the toolbar has just drawn goes on in the rack, beside the
            // patches that are there.
            let layer = &self.drawing.layers[self.drawing.active];
            let drew = layer.marks.last().is_some_and(|p| p.mark.patch.is_none());
            let patch = Arc::new(Patch::from_settings(&self.settings));
            let id = self.bench.id();
            let used = self.drawing.placed().any(|p| p.maker == Some(id));
            if self.bench.fresh && !used {
                self.bench.put(patch);
                self.bench.fresh = true;
            } else if drew {
                match self.bench.find(|s| s.patch == patch) {
                    Some(i) => self.bench.choose(i),
                    None => self.bench.add(patch, None),
                }
            }
        }
        self.playing = true;
        self.take_patch();
    }

    /// Turns the rack to the patch in the hand. The last mark follows it if it
    /// was made with it.
    fn take_patch(&mut self) {
        self.rack.start(self.bench.id(), self.bench.patch());
        self.picked = None;
        self.pending = false;
        if !self.rack_open {
            return;
        }
        let id = self.bench.id();
        let patch = self.bench.patch().clone();
        let seen = self.drawing.shows(&self.drawing.layers[self.drawing.active]);
        let layer = &mut self.drawing.layers[self.drawing.active];
        if let Some(last) = layer.marks.last_mut().filter(|_| !layer.locked && seen) {
            let same = match &last.mark.patch {
                Some(own) => *own == patch,
                None => Patch::from_settings(&last.mark.settings) == *patch,
            };
            if same && last.maker.is_none() {
                last.maker = Some(id);
            }
            self.pending = same && last.maker == Some(id);
        }
        if self.pending {
            // It has to be wet again.
            self.surface = None;
        }
    }

    pub fn choose_patch(&mut self, i: usize) {
        if self.wet.is_some() || i >= self.bench.stands().len() {
            return;
        }
        self.settle();
        self.bench.choose(i);
        self.playing = true;
        self.take_patch();
    }

    fn add_patch(&mut self, patch: Patch, name: Option<String>) {
        self.settle();
        self.bench.add(Arc::new(patch), name);
        self.playing = true;
        self.take_patch();
    }

    fn restore_patch(&mut self) {
        self.settle();
        if self.bench.restore() {
            self.take_patch();
        }
    }

    /// Takes the mark that is seen at this point, with its patch, wherever it is.
    fn pick(&mut self, ctx: &Context, at: Point) {
        self.picking = false;
        let found = self.drawing.layers.iter().enumerate().rev().find_map(|(l, layer)| {
            if !self.drawing.shows(layer) || layer.locked {
                return None;
            }
            let hit = |p: &Placed| self.drawing.touches(layer, p, at);
            layer.marks.iter().rposition(hit).map(|i| (l, i))
        });
        let Some((l, i)) = found else {
            self.note = "There is no mark there. Marks of a locked layer cannot be picked.".into();
            return;
        };
        self.settle();
        self.note.clear();
        let placed = &self.drawing.layers[l].marks[i];
        let patch = match &placed.mark.patch {
            Some(patch) => patch.clone(),
            None => Arc::new(Patch::from_settings(&placed.mark.settings)),
        };
        let bounds = self.drawing.bounds(&self.drawing.layers[l], placed);
        // Its own patch as it is, or one that is the same, or another one
        // beside its own, which has changed since.
        let own = self.bench.find(|s| Some(s.id) == placed.maker);
        let same = |i: &usize| self.bench.stands()[*i].patch == patch;
        match own.filter(same).or_else(|| self.bench.find(|s| s.patch == patch)) {
            Some(i) => self.bench.choose(i),
            None => {
                let name = own.and_then(|i| self.bench.stands()[i].name.clone());
                if let Some(own) = own {
                    self.bench.choose(own);
                }
                self.bench.add(patch, name);
            }
        }
        self.drawing.layers[l].marks[i].maker = Some(self.bench.id());
        if self.drawing.active != l {
            self.drawing.active = l;
            self.surface = None;
        }
        self.rack_open = true;
        self.playing = true;
        self.take_patch();
        if i + 1 < self.drawing.layers[l].marks.len() {
            // Not the last one, which `take_patch` may have taken.
            self.pending = false;
            self.picked = Some((l, i));
            self.surface = None;
        }
        self.flash = bounds.map(|b| (b, ctx.input(|i| i.time)));
        ctx.request_repaint();
    }

    /// The marks that change with the patch in the hand.
    fn followers(&self) -> Vec<(usize, usize)> {
        let active = self.drawing.active;
        let last = self.drawing.layers[active].marks.len().checked_sub(1);
        if self.bench.all {
            let id = Some(self.bench.id());
            let open = self.drawing.layers.iter().enumerate().filter(|(_, l)| !l.locked);
            let mine = open.flat_map(|(l, layer)| {
                let marks = layer.marks.iter().enumerate();
                marks.filter(|(_, p)| p.maker == id).map(move |(i, _)| (l, i))
            });
            return mine.collect();
        }
        let picked = self.picked.filter(|&(l, i)| {
            self.drawing.layers.get(l).is_some_and(|l| i < l.marks.len() && !l.locked)
        });
        picked.or(last.filter(|_| self.pending).map(|i| (active, i))).into_iter().collect()
    }

    pub fn leave_patch(&mut self) {
        self.settle();
        self.rack_open = false;
        self.playing = false;
    }

    /// Takes a new state of the patch, and shows it on the marks that follow it.
    fn repatch(&mut self, patch: Patch) {
        if patch == **self.bench.patch() {
            return;
        }
        let patch = Arc::new(patch);
        self.bench.put(patch.clone());
        let followers = self.followers();
        let last = self.drawing.layers[self.drawing.active].marks.len().checked_sub(1);
        let wet = self.pending && last.is_some_and(|i| followers == [(self.drawing.active, i)]);
        if followers.is_empty() {
            return;
        }
        if !wet {
            // The marks may have had patches of their own until now.
            let on = self.drawing.layers[followers[0].0].name.clone();
            self.hold(icons::cables, "Patch", &on);
        }
        for (l, i) in followers {
            let mark = &mut self.drawing.layers[l].marks[i].mark;
            Arc::make_mut(mark).patch = Some(patch.clone());
        }
        self.changed();
        if self.film.is_some() {
            return;
        }
        if !wet {
            self.tune();
            return;
        }
        let shapes = self.last_shapes();
        if let Some(surface) = &mut self.surface {
            surface.show_wet(&shapes);
        }
    }

    /// Many marks change at once: another thread draws them until the hand rests.
    pub fn tune(&mut self) {
        // The lens follows it anyway.
        if self.lens.is_some() {
            return;
        }
        let copy = Arc::new(self.drawing.clone());
        match &mut self.tuner {
            Some((_, drawing)) => *drawing = copy,
            None => self.tuner = Some((Projector::new(self.ctx.clone()), copy)),
        }
    }

    /// Shows what the tuner draws. Returns whether it has the sheet.
    fn show_tuned(&mut self, ui: &Ui) -> bool {
        if self.tuner.is_some() && !ui.input(|i| i.pointer.any_down()) {
            self.tuner = None;
            self.surface = None;
        }
        let Some((projector, drawing)) = &mut self.tuner else {
            return false;
        };
        let sheet = (self.canvas.size(), self.place);
        let frame = projector.show(ui.ctx(), drawing, drawing.clock, None, sheet, true);
        let Some(texture) = frame else {
            return false;
        };
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(texture.id(), self.canvas, whole, Color32::WHITE);
        true
    }

    /// Shows the sheet with its effects, which another thread computes. Returns
    /// whether it had some.
    fn show_lens(&mut self, ui: &Ui) -> bool {
        if self.film.is_some() || (self.trial.is_none() && !self.drawing.has_effects()) {
            self.lens = None;
            return false;
        }
        let ctx = self.ctx.clone();
        let drawing = shown(&self.drawing, self.trial.as_ref());
        let (projector, copy) =
            self.lens.get_or_insert_with(|| (Projector::new(ctx), Arc::new(drawing.clone())));
        if !copy.is_same(&drawing) || copy.clock != drawing.clock {
            *copy = Arc::new(drawing);
        }
        let wet = self.wet.as_ref().filter(|_| !self.blind);
        let busy = wet.is_some() || self.trial.is_some() || ui.input(|i| i.pointer.any_down());
        let sheet = (self.canvas.size(), self.place);
        let Some(texture) = projector.show(ui.ctx(), copy, copy.clock, wet, sheet, busy) else {
            // The first one: what was there stays until it comes.
            return false;
        };
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(texture.id(), self.canvas, whole, Color32::WHITE);
        self.surface = None;
        true
    }

    /// Shows these effects in place of those that are there, or no more.
    pub fn try_on(&mut self, trial: Option<Trial>) {
        if self.trial != trial {
            self.trial = trial;
            self.changed();
        }
    }

    fn last_shapes(&self) -> Vec<Shape> {
        let last = self.drawing.layers[self.drawing.active].marks.last();
        let scene = self.drawing.scene(self.drawing.clock);
        last.map_or_else(Vec::new, |p| p.mark.expand_at(scene, p.id))
    }

    /// Lets the last mark dry: it no longer follows the patch.
    pub fn settle(&mut self) {
        self.picked = None;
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
            sound: self.sound(),
            ..Station::default()
        };
        let clock = self.drawing.clock;
        let runs = self.film.as_ref().is_some_and(|f| f.runs);
        let excerpt = self.drawing.excerpt.clone();
        let follows = match self.followers().len() {
            _ if self.bench.all => Follows::All(self.followers().len()),
            0 => Follows::Nothing,
            _ if self.picked.is_some() => Follows::Picked,
            _ => Follows::Last,
        };
        let mut counts = std::collections::HashMap::new();
        for placed in self.drawing.placed() {
            *counts.entry(placed.maker).or_insert(0) += 1;
        }
        let names = self.bench.names().into_iter().zip(self.bench.stands());
        let tabs = Tabs {
            list: names.map(|(n, s)| (n, counts.get(&Some(s.id)).copied().unwrap_or(0))).collect(),
            at: self.bench.at(),
            all: self.bench.all,
            picking: self.picking,
            restores: self.bench.can_restore(),
        };
        // The knobs of this patch that the arrangement turns.
        let id = Some(self.bench.id());
        let mine = self.drawing.layers.iter().filter(|l| l.marks.iter().any(|p| p.maker == id));
        let turned: Vec<_> = mine.flat_map(|l| l.turned(clock.now)).collect();
        let live = Live { now, clock, runs, follows, seed: self.drawing.seed, excerpt, turned };
        let mut patch = (**self.bench.patch()).clone();
        let answer = self.rack.show(ui, canvas, &mut patch, &tabs, &live, &self.settings);
        self.repatch(patch);
        if let Some(note) = answer.note {
            self.note = note;
        }
        if let Some(preset) = answer.preset {
            self.bench.rename(self.bench.at(), preset.name);
            self.begin(ui, preset);
        }
        match answer.wish {
            Some(Wish::Choose(i)) => self.choose_patch(i),
            Some(Wish::Add(patch, preset)) => {
                self.add_patch(patch, preset.map(|p| p.name.to_owned()));
                if let Some(preset) = preset {
                    self.begin(ui, preset);
                }
            }
            Some(Wish::Rename(i, name)) => self.bench.rename(i, &name),
            Some(Wish::Remove(i)) => {
                self.settle();
                self.bench.remove(i);
                self.take_patch();
            }
            Some(Wish::Restore) => self.restore_patch(),
            Some(Wish::All(all)) => self.bench.all = all,
            Some(Wish::Pick) => self.picking = !self.picking,
            None => {}
        }
        if answer.close {
            self.toggle_rack();
        }
    }

    /// Runs the film for a preset that needs it, with music if it needs that.
    fn begin(&mut self, ui: &Ui, preset: &Preset) {
        self.note.clear();
        match preset.family {
            Family::Music | Family::Rave
                if self.drawing.excerpt.is_none() && !self.music.is_reading() =>
            {
                self.put_on(Track::groove());
                self.run(ui);
                self.note = "This is the built-in groove. Music opens a track of yours.".into();
            }
            Family::Motion | Family::Music | Family::Rave
                if !self.film.as_ref().is_some_and(|f| f.runs) =>
            {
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
        self.erasing = false;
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
            Ink::Paper => {
                if self.drawing.paper != colour {
                    self.hold(icons::sheet, "Background", "");
                    self.drawing.paper = colour;
                }
            }
        }
        self.changed();
    }

    /// Whether what is heard changes what the hand draws.
    fn hand_listens(&self) -> bool {
        if self.playing {
            self.bench.patch().uses(Kind::Mic) || self.bench.patch().uses(Kind::Sound)
        } else {
            self.settings.tool == Tool::Mic || self.settings.sound > 0.0
        }
    }

    /// Opens or closes the audio input to match what is in use.
    fn listen(&mut self, ui: &Ui) {
        let wanted = self.hand_listens() || self.live.as_ref().is_some_and(|l| l.hears);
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

    /// What the hand hears: nothing, if only the live view listens.
    fn sound(&self) -> f32 {
        if self.hand_listens() { self.level() } else { 0.0 }
    }

    /// Before a change to the layer being drawn on: keeps the drawing as it is now.
    pub fn remember(&mut self, icon: Icon, text: impl Into<String>) {
        let on = self.drawing.layers[self.drawing.active].name.clone();
        self.remember_on(icon, text, &on);
    }

    /// The same when the change is to something else.
    pub fn remember_on(&mut self, icon: Icon, text: impl Into<String>, on: &str) {
        let done = Done { icon, text: text.into(), on: on.to_owned() };
        let now = Moment::of(&self.drawing, self.files.which());
        if let Some((count, last)) = self.history.keep(now, done) {
            self.files.set_aside(count, last.drawing);
        }
    }

    fn undo(&mut self, back: bool) {
        if let Some(i) = self.history.beside(back) {
            self.travel(i);
        }
    }

    /// Goes to a step of the history.
    pub fn travel(&mut self, to: usize) {
        if self.wet.is_some() {
            return;
        }
        if let Some(then) = self.history.go(to, Moment::of(&self.drawing, self.files.which())) {
            self.put(&then);
        }
    }

    /// Takes the drawing as it was.
    pub fn put(&mut self, then: &Moment) {
        let set = self.drawing.round();
        let which = then.put(&mut self.drawing);
        self.files.back_to(which);
        // The film of a set is as long as the set, and what was there before is not.
        match (set, self.drawing.round()) {
            (Some(round), None) => self.set_end(round.length),
            (None, Some(_)) => {
                let bar = self.music.bar();
                self.set_end((self.drawing.ends() / bar - 0.01).ceil() * bar);
            }
            _ => {}
        }
        self.redraw_layers();
    }

    /// Something changed in the layers: they are laid again on the sheet.
    pub fn redraw_layers(&mut self) {
        self.pending = false;
        self.picked = None;
        self.surface = None;
        self.changed();
    }

    /// Shows a layer or a group alone, or everything again. It is no step for undo.
    pub fn toggle_solo(&mut self, pad: Pad, more: bool) {
        self.settle();
        let was = self.drawing.solo.contains(&pad);
        self.drawing.solo.retain(|p| more && *p != pad);
        if !was {
            self.drawing.solo.push(pad);
        }
        // The hand goes where one can see what it does.
        let d = &self.drawing;
        if !d.shows(&d.layers[d.active])
            && let Some(top) = d.layers_of(pad).pop().filter(|_| !was)
        {
            self.choose_layer(top);
        }
        self.redraw_layers();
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
        let group = d.layers[d.active - 1].group;
        d.layers.insert(d.active, Layer { group, ..Layer::new(format!("Layer {n}")) });
        self.redraw_layers();
    }

    /// Before each change that a slider makes: all of them are one step for undo.
    pub fn hold(&mut self, icon: Icon, text: &str, on: &str) {
        if !std::mem::replace(&mut self.fading, true) {
            self.remember_on(icon, text, on);
        }
    }

    /// Opens the arrangement on the line of a knob.
    pub fn automate(&mut self, ui: &Ui, layer: usize, target: Target) {
        self.choose_layer(layer);
        self.arrange.follow(layer, target);
        if !self.arranges() {
            self.toggle_arrange(ui);
        }
    }

    /// The part of the plane that the sheet shows.
    pub fn place(&self) -> Bounds {
        self.place
    }

    pub fn reroll(&mut self) {
        self.remember_on(icons::die, "Reroll", "");
        self.drawing.reroll();
        self.surface = None;
        self.changed();
        self.note.clear();
    }

    /// A new sheet. Only a file that is not up to date makes it ask: sketches
    /// that have none go as fast as they come, and undo brings them back.
    pub fn clear(&mut self, ctx: &Context) {
        if self.files.path().is_some() {
            self.go_to(ctx, Next::New);
        } else {
            self.new_sheet();
        }
    }

    fn new_sheet(&mut self) {
        if !self.drawing.is_empty() {
            self.remember_on(icons::clear, "New sheet", "");
            // The file keeps the drawing that was there, which undo brings back.
            self.files.begin();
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
        // Solo is only for the one who works.
        let all = Drawing { solo: Vec::new(), ..self.drawing.clone() };
        // Nothing is drawn meanwhile, so nothing needs to be heard.
        self.ear = None;
        self.music.rest();
        let mut habits = self.habits.clone();
        habits.sheet(self.sheet, self.place);
        // What is on the sheet is what is exported: a film while it runs, and
        // the very frame where it was paused.
        let film = self.film.as_ref();
        // An arrangement is a film, even while it rests.
        habits.film(film.is_some_and(|f| f.runs || self.is_arranged()), self.length);
        self.export = Some(ExportScreen::new(ui, &all, self.place, habits, self.files.name()));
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
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } if hovered && self.wet.is_none() => {
                    if self.picking || modifiers.alt {
                        let at = self.on_sheet(pos);
                        self.pick(ui.ctx(), at);
                        continue;
                    }
                    if self.select.on {
                        self.settle();
                        let at = self.on_sheet(pos);
                        self.select_press(pos, at, modifiers.shift);
                        continue;
                    }
                    self.maker = self.playing.then(|| self.bench.id());
                    self.settle();
                    let layer = &self.drawing.layers[self.drawing.active];
                    if layer.locked || !self.drawing.shows(layer) {
                        let why = if layer.locked { "locked" } else { "hidden" };
                        self.note = format!("{} is {why}: nothing can be drawn on it.", layer.name);
                        continue;
                    }
                    if let Some(surface) = &mut self.surface {
                        surface.expect(self.settings.ink == Ink::Paper);
                    }
                    if self.settings.tool == Tool::Fill && !self.playing {
                        let at = self.on_sheet(pos);
                        self.maker = None;
                        self.fill(at, time);
                        continue;
                    }
                    let again = stage::again(self);
                    self.wet = Some(Mark {
                        settings: self.settings,
                        patch: self.playing.then(|| self.bench.patch().clone()),
                        samples: Vec::new(),
                        centre: sheet::centre(self.place),
                        again,
                        place: None,
                        twin: None,
                        import: None,
                    });
                    self.note.clear();
                    if let Some(note) = stage::unseen(self) {
                        self.note = note;
                    }
                    let layer = &self.drawing.layers[self.drawing.active];
                    let away = self.film.as_ref().is_some_and(|f| layer.pose(f.now).is_none());
                    if away {
                        self.note = format!(
                            "{} is not in the film at this moment: the mark will show in its clips.",
                            layer.name
                        );
                    }
                    self.heavy = false;
                    self.sample(pos, time);
                }
                Event::PointerMoved(pos) => {
                    if self.select.holds() {
                        let at = self.on_sheet(pos);
                        self.select_drag(at, ui.input(|i| i.modifiers.shift));
                    }
                    self.sample(pos, time);
                    time += step;
                }
                Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => {
                    self.select_lift();
                    self.lift();
                }
                Event::WindowFocused(false) => {
                    self.select_lift();
                    self.lift();
                }
                _ => {}
            }
        }

        // Sound goes on while the hand rests, and must go on drawing.
        if moves == 0
            && self.ear.is_some()
            && self.hand_listens()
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

    /// The point of the plane under this one of the window.
    fn on_sheet(&self, pos: Pos2) -> Point {
        let zoom = self.canvas.width() / (self.place.x1 - self.place.x0);
        let at = (pos - self.canvas.min) / zoom;
        stage::beneath(self, pt(at.x + self.place.x0, at.y + self.place.y0))
    }

    fn sample(&mut self, pos: Pos2, time: f64) {
        let sound = self.sound();
        let mut at = self.on_sheet(pos);
        let steady = self.ctx.input(|i| i.modifiers.shift);
        if let Some(mark) = &mut self.wet {
            let tool = mark.settings.tool;
            if let Some(first) = mark.samples.first()
                && steady
                && tool.is_stretched()
                && mark.patch.is_none()
            {
                at = palette::straighten(tool, first.at, at);
            }
            mark.samples.push(Sample {
                at,
                time: time as f32,
                pressure: tablet::pressure().or(self.touch_force),
                sound,
            });
        }
    }

    pub fn lift(&mut self) {
        let Some(mark) = self.wet.take() else {
            return;
        };
        let (icon, text) = if mark.patch.is_some() {
            let name = self.bench.names().swap_remove(self.bench.at());
            (icons::cables as Icon, name)
        } else {
            let kind = mark.settings.tool.kind();
            (rack::icon(kind), kind.spec().name.to_owned())
        };
        self.remember(icon, text);
        self.drawing.draw(mark);
        let layer = &mut self.drawing.layers[self.drawing.active];
        if let Some(last) = layer.marks.last_mut() {
            last.maker = self.maker;
        }
        self.picked = None;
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
        free.max.y = self.floor(table);
        free
    }

    /// Where the rack or the arrangement begins.
    fn floor(&self, table: Rect) -> f32 {
        if self.rack_open {
            self.rack.area(table).top()
        } else if let Some(live) = &self.live {
            live.area(table).top()
        } else if self.arrange.open {
            self.arrange.area(table).top()
        } else {
            table.bottom()
        }
    }

    /// Puts the sheet in the window. One that has a format is seen whole, beside
    /// the toolbar and the rack; the other one lies under them.
    fn lay(&mut self, ui: &Ui, table: Rect) {
        if self.sheet.is_none() && self.live.is_none() {
            self.canvas = table;
            if std::mem::take(&mut self.adrift) {
                let centre = sheet::centre(self.place);
                self.place.x0 = centre.x - table.width() / 2.0;
                self.place.y0 = centre.y - table.height() / 2.0;
            }
            self.place.x1 = self.place.x0 + table.width();
            self.place.y1 = self.place.y0 + table.height();
            return;
        }
        let mut free = self.free(table);
        if self.panel.open {
            free.max.x = self.panel.area(free).left();
        }
        if self.bar && palette::area(free).is_some() {
            free.min.x += palette::ROOM;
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

    /// A frame around the mark that was picked, for a moment.
    fn show_picked(&mut self, ui: &Ui) {
        const LASTS: f64 = 1.4;
        let Some((b, since)) = self.flash else {
            return;
        };
        let gone = (ui.input(|i| i.time) - since) / LASTS;
        if gone >= 1.0 {
            self.flash = None;
            return;
        }
        let zoom = self.canvas.width() / (self.place.x1 - self.place.x0);
        let at =
            |x: f32, y: f32| self.canvas.min + vec2(x - self.place.x0, y - self.place.y0) * zoom;
        let r = Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1)).expand(5.0);
        let ink = Color32::from_rgb(222, 170, 48).gamma_multiply(1.0 - (gone as f32).powi(3));
        let line = egui::Stroke::new(2.0, ink);
        let clip = ui.painter().with_clip_rect(self.canvas);
        clip.rect_stroke(r, 3.0, line, egui::StrokeKind::Outside);
        ui.ctx().request_repaint();
    }

    fn show_canvas(&mut self, ui: &mut Ui) {
        let (table, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        // The toolbar floats over the sheet, so hiding it moves nothing.
        let bar = Rect::from_min_size(table.min, vec2(table.width(), self.bar_height));
        let layers = self.panel.open.then(|| self.panel.area(self.free(table)));
        let plain = palette::area(self.free(table)).filter(|_| self.bar);
        // The click that closes a menu must not leave a mark.
        let open = !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
                table.contains(p)
                    && !(self.bar && bar.contains(p))
                    && !layers.is_some_and(|r| r.contains(p))
                    && !plain.is_some_and(|r| r.contains(p))
                    && p.y
                        < self.floor(table)
                            - if self.floor(table) < table.bottom() { 4.0 } else { -1.0 }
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
        // Before anything is drawn again, for a mark that a knob still turns.
        let lensed = self.lens.as_ref().is_some_and(|(p, _)| p.has_shown())
            && (self.trial.is_some() || self.drawing.has_effects());
        let turning = self.tuner.is_some() && ui.input(|i| i.pointer.any_down());
        if self.film.is_none()
            && self.live.is_none()
            && self.wet.is_none()
            && !turning
            && !lensed
            && !self.surface.as_ref().is_some_and(|s| s.fits(pixels, &view))
        {
            self.redraw(ui, pixels, view);
        }
        self.hand(ui, open);
        if self.sheet.is_some() || self.live.is_some() {
            ui.painter().rect_filled(table, 0.0, skin().desk);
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
        if self.live.is_some() {
            self.show_live(ui, self.canvas);
            (self.lens, self.tuner, self.surface) = (None, None, None);
        } else if self.film.is_none() {
            if !self.show_lens(ui) {
                self.show_tuned(ui);
            }
        } else {
            self.lens = None;
            self.tuner = None;
        }
        self.show_picked(ui);
        self.show_selection(ui);
        if self.guides {
            sheet::guides(ui.painter(), self.canvas, self.sheet);
        }
        if open && response.contains_pointer() {
            let picks = self.picking || ui.input(|i| i.modifiers.alt);
            let pos = ui.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            let icon = if picks {
                CursorIcon::PointingHand
            } else if self.select.on {
                self.select_cursor(pos)
            } else {
                CursorIcon::Crosshair
            };
            ui.ctx().set_cursor_icon(icon);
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
        if self.arranges() {
            arrange::show(self, ui, table);
        }
        if self.live.is_some() && !self.rack_open {
            stage::show(self, ui, table);
        }
        if self.panel.open {
            layers::show(self, ui, self.free(table));
        } else {
            self.try_on(None);
        }
        // The hand may have let go of what it was turning.
        self.fading &= ui.input(|i| i.pointer.any_down());
        if self.bar {
            palette::show(self, ui, self.free(table));
            self.bar_height = toolbar::show(self, ui, table);
        }
        let note = self.importer.says().unwrap_or_else(|| self.note.clone());
        if !note.is_empty() {
            let galley =
                ui.painter().layout_no_wrap(note, FontId::proportional(12.0), Color32::WHITE);
            let floor = self.floor(table);
            let corner = pos2(table.left(), floor) + vec2(18.0, -16.0 - galley.size().y);
            let area = Rect::from_min_size(corner, galley.size());
            ui.painter().rect_filled(area.expand(7.0), 4.0, Color32::from_black_alpha(200));
            ui.painter().galley(corner, galley, Color32::WHITE);
        }
    }
}

/// The drawing, or what is tried on in its place.
fn shown(drawing: &Drawing, trial: Option<&Trial>) -> Drawing {
    let mut copy = match trial {
        Some(Trial::Moment(then)) => then.over(drawing),
        _ => drawing.clone(),
    };
    if let Some(Trial::Effects(subject, effects)) = trial {
        subject.effects_mut(&mut copy).clone_from(effects);
    }
    copy
}

/// What comes after the question whether to save.
#[derive(Clone)]
pub enum Next {
    Close,
    /// Opens the file that the person is about to choose.
    Ask,
    Open(PathBuf),
    New,
}

enum Question {
    Save(Next),
    /// There is a drawing that a crash left behind.
    Lost(PathBuf),
}

impl App {
    /// Asks what has to be asked, over everything else.
    fn ask(&mut self, ui: &Ui) {
        let Some(question) = self.question.take() else {
            return;
        };
        let ctx = ui.ctx();
        let (title, text, keep, leave) = match &question {
            Question::Save(_) => {
                let name = match self.files.name() {
                    Some(name) => format!("\u{201c}{name}\u{201d}"),
                    None => "this drawing".into(),
                };
                let text = "Without saving, what changed since the last time is lost.";
                (format!("Save {name}?"), text, "Save", "Do not save")
            }
            Question::Lost(_) => (
                "Bring back your last drawing?".to_owned(),
                "Nigredo stopped before it was saved. It is here as it was a few seconds before.",
                "Bring it back",
                "Throw it away",
            ),
        };
        let saves = matches!(question, Question::Save(_));
        let frame = Frame::popup(&ctx.global_style()).inner_margin(18.0);
        let modal = Modal::new(Id::unique("question")).frame(frame).show(ctx, |ui| {
            ui.set_width(330.0);
            ui.label(RichText::new(title).size(17.0));
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(13.0));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let yes = Button::new(RichText::new(keep).color(Color32::WHITE)).fill(PRESSED);
                if ui.add(yes.min_size(vec2(96.0, 28.0))).clicked() {
                    return Some(true);
                }
                if ui.add(Button::new(leave).min_size(vec2(96.0, 28.0))).clicked() {
                    return Some(false);
                }
                if saves && ui.add(Button::new("Cancel").min_size(vec2(76.0, 28.0))).clicked() {
                    ui.close();
                }
                None
            })
            .inner
        });
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let answer = modal.inner.or(enter.then_some(true));
        match (question, answer) {
            (Question::Save(next), Some(true)) => {
                // Without a file after all, nothing goes on.
                if self.save(false) {
                    self.proceed(ctx, next);
                }
            }
            (Question::Save(next), Some(false)) => self.proceed(ctx, next),
            // A click beside, or escape: never mind.
            (Question::Save(_), None) if modal.should_close() => {}
            (Question::Lost(path), Some(true)) => {
                match Project::open(&path) {
                    Ok(project) => {
                        self.take(ctx, project);
                        self.files.opened(None, None);
                        self.files.hurry();
                        self.note = "This is your drawing. Save it to keep it.".into();
                    }
                    Err(why) => self.note = format!("It cannot be brought back: {why}"),
                }
                Files::discard(&path);
            }
            (Question::Lost(path), Some(false)) => Files::discard(&path),
            (question, None) => self.question = Some(question),
        }
    }

    /// The title of the window: the name of the file, with a star when it is not
    /// up to date.
    fn entitle(&mut self, ctx: &Context, changed: bool) {
        let star = if changed { "*" } else { "" };
        let title = match self.files.name() {
            Some(name) => format!("{name}{star} - nigredo"),
            None if changed => "untitled* - nigredo".to_owned(),
            None => "nigredo".to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let quits = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q));
        if quits || tablet::wants_to_quit() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        let print = self.print();
        let changed = self.files.is_changed(&print);
        self.entitle(ui.ctx(), changed);
        if changed && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            self.question = Some(Question::Save(Next::Close));
        }
        if self.wet.is_none() {
            // Not `self` alone: the files are borrowed meanwhile.
            let project = self.files.is_due().then(|| self.project());
            if let Some(project) = project {
                self.files.keep_aside(&print, project);
            }
            // Even if nobody touches anything until then.
            if let Some(wait) = self.files.wait(&print) {
                ui.ctx().request_repaint_after(wait);
            }
        }
        self.drawing.number_layers();
        self.perform(ui, frame);
        self.show_output(ui.ctx());
        if !self.show_export(ui) {
            self.keys(ui);
            self.receive(ui);
            self.listen(ui);
            self.show_canvas(ui);
        }
        self.ask(ui);
    }

    /// The system can end the program without asking anything, from the Dock for
    /// instance. What is not saved is then offered at the next start.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.files.is_changed(&self.print()) {
            let project = self.project();
            self.files.leave_aside(&project);
        }
    }
}

/// The place of the digit pressed with Cmd or Ctrl. It is the key that counts, not
/// what it types: French keyboards have other signs there.
fn number(ui: &Ui) -> Option<usize> {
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
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key { key, physical_key, pressed: true, modifiers, .. }
                if modifiers.command && !modifiers.shift && !modifiers.alt =>
            {
                let key = physical_key.unwrap_or(*key);
                DIGITS.iter().position(|d| *d == key)
            }
            _ => None,
        })
    })
}

fn next_tone(opacity: f32) -> f32 {
    match opacity {
        o if o > 0.7 => 0.5,
        o if o > 0.3 => 0.15,
        _ => 1.0,
    }
}
