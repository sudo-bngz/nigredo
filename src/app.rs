use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, PointerButton, Popup, Pos2,
    Rect, Sense, TouchPhase, Ui, ViewportCommand,
};
use nigredo::geometry::pt;
use nigredo::{Colour, Drawing, Ink, Mark, Sample, Settings, Tool};

use crate::ear::Ear;
use crate::export_screen::{ExportScreen, Habits, Outcome};
use crate::surface::Surface;
use crate::toolbar::Affect;
use crate::{tablet, toolbar};

const HELP: &str = "\
f v i b s    shapes, speed, ink, blots, shards
l w g u a    letters, web, roots, brush, audio
up down      size
left right   chaos
o            style: fill or line
x            foreground or background colour
t            opacity: 100, 50, 15
m k p        mirror, kaleidoscope, echo
j q y        displace, glitch, gradient
c n d        color switcher, sound, blindness
r            reroll: same gestures, new chance
e            export: png, jpeg, webp, tiff, gif, svg, pdf
cmd/ctrl n   clear: new sheet
tab          hide the toolbar
h            this help

there is no undo";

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
    canvas: Rect,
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
    pub note: String,
    pub bar: bool,
    pub help: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, drawing: Drawing, out: PathBuf) -> Self {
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
            canvas: Rect::NOTHING,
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
            note: String::new(),
            bar: true,
            help: false,
        }
    }

    fn keys(&mut self, ui: &Ui) {
        // An open menu, such as the colour picker, may be taking text.
        if Popup::is_any_open(ui.ctx()) {
            return;
        }
        // Letters and arrows only: digits and brackets move between layouts.
        let hit = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let s = &mut self.settings;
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
                s.tool = tool;
            }
        }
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
            s.mirror = s.mirror.next();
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
                affect.toggle(&mut self.settings);
            }
        }
        if hit(Key::D) {
            self.blind = !self.blind;
        }
        if hit(Key::H) {
            self.help = !self.help;
        }
        if hit(Key::Tab) {
            self.bar = !self.bar;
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
    }

    /// Opens or closes the audio input to match what is in use.
    fn listen(&mut self, ui: &Ui) {
        let wanted = self.settings.tool == Tool::Mic || self.settings.sound > 0.0;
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

    pub fn reroll(&mut self) {
        self.drawing.reroll();
        self.surface = None;
        self.note.clear();
    }

    pub fn new_sheet(&mut self) {
        // The background is a setting of the table, not of the sheet.
        self.drawing = Drawing { paper: self.drawing.paper, ..Drawing::default() };
        self.surface = None;
        self.note = String::new();
    }

    pub fn open_export(&mut self, ui: &Ui) {
        // Nothing is drawn meanwhile, so nothing needs to be heard.
        self.ear = None;
        let size = self.canvas.size();
        let habits = self.habits.clone();
        self.export = Some(ExportScreen::new(ui, &self.drawing, (size.x, size.y), habits));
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
                } if hovered && self.wet.is_none() && self.canvas.contains(pos) => {
                    let size = self.canvas.size();
                    self.wet = Some(Mark {
                        settings: self.settings,
                        samples: Vec::new(),
                        centre: pt(size.x / 2.0, size.y / 2.0),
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
            let settings = Settings {
                echoes: if self.heavy { 0 } else { mark.settings.echoes },
                ..mark.settings
            };
            let preview = Mark { settings, samples: mark.samples.clone(), centre: mark.centre };
            let start = std::time::Instant::now();
            surface.show_wet(&preview.expand(self.drawing.seed, self.drawing.marks.len()));
            self.heavy |= start.elapsed().as_millis() > 30;
        }
    }

    fn sample(&mut self, pos: Pos2, time: f64) {
        let sound = self.level();
        if let Some(mark) = &mut self.wet {
            let at = pos - self.canvas.min;
            mark.samples.push(Sample {
                at: pt(at.x, at.y),
                time: time as f32,
                pressure: tablet::pressure().or(self.touch_force),
                sound,
            });
        }
    }

    fn lift(&mut self) {
        if let Some(mark) = self.wet.take() {
            if let Some(surface) = &mut self.surface {
                surface.dry(&mark.expand(self.drawing.seed, self.drawing.marks.len()));
            }
            self.drawing.marks.push(mark);
        }
    }

    fn show_canvas(&mut self, ui: &mut Ui) {
        let (canvas, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        // The toolbar floats over the sheet, so hiding it moves nothing.
        let bar = Rect::from_min_size(canvas.min, egui::vec2(canvas.width(), self.bar_height));
        // The click that closes a menu must not leave a mark.
        let open = !Popup::is_any_open(ui.ctx())
            && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
                canvas.contains(p)
                    && !(self.bar && bar.contains(p))
                    && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id())
            });
        // The sheet holds still while the hand is down.
        if self.wet.is_none() {
            self.canvas = canvas;
        }
        let scale = ui.pixels_per_point();
        let pixels = [canvas.width(), canvas.height()].map(|v| (v * scale).round() as u32);
        if self.wet.is_none()
            && !self.surface.as_ref().is_some_and(|s| s.fits(pixels, scale, self.drawing.paper))
        {
            self.surface = Surface::new(ui.ctx(), pixels, scale, &self.drawing);
        }
        self.hand(ui, open);
        if let Some(surface) = &self.surface {
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let size = surface.texture().resolution_vec2() / scale;
            let place = Rect::from_min_size(self.canvas.min, size);
            ui.painter().image(surface.texture().id(), place, whole, Color32::WHITE);
        }
        if open && response.contains_pointer() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if self.help {
            let galley =
                ui.painter().layout_no_wrap(HELP.into(), FontId::monospace(13.0), Color32::WHITE);
            let area = Align2::CENTER_CENTER.anchor_size(canvas.center(), galley.size());
            ui.painter().rect_filled(area.expand(24.0), 4.0, Color32::from_black_alpha(225));
            ui.painter().galley(area.min, galley, Color32::WHITE);
        }
        if self.bar {
            self.bar_height = toolbar::show(self, ui, canvas);
        }
        if !self.note.is_empty() {
            let galley = ui.painter().layout_no_wrap(
                self.note.clone(),
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            let corner = canvas.left_bottom() + egui::vec2(18.0, -16.0 - galley.size().y);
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
