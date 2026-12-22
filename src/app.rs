use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, PointerButton, Popup, Pos2,
    Rect, Sense, TouchPhase, Ui, ViewportCommand,
};
use nigredo::geometry::pt;
use nigredo::{Colour, Drawing, Ink, Mark, Mirror, Sample, Settings, Tool, export};

use crate::surface::Surface;
use crate::{tablet, toolbar};

const HELP: &str = "\
f v i b s    shapes, speed, ink, blots, shards
up down      size
left right   chaos
o            style: fill or line
x            foreground or background colour
t            opacity: 100, 50, 15
m            mirror: x, y, both, off
c            color switcher
d            blindness: see the mark once it is done
r            reroll: same gestures, new chance
e            export svg and png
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
    touch_force: Option<f32>,
    last_frame: f64,
    out: PathBuf,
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
            touch_force: None,
            last_frame: 0.0,
            out,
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
        if hit(Key::C) {
            self.toggle_drift();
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
        if hit(Key::E) {
            self.export();
        }
        // These replace the sheet, so they wait for the hand to lift.
        if self.wet.is_none() {
            if hit(Key::R) {
                self.reroll();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
                self.new_sheet();
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q)) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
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

    pub fn toggle_mirror(&mut self) {
        let off = self.settings.mirror == Mirror::Off;
        self.settings.mirror = if off { Mirror::LeftRight } else { Mirror::Off };
    }

    pub fn toggle_drift(&mut self) {
        self.settings.drift = if self.settings.drift > 0.0 { 0.0 } else { 0.4 };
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

    pub fn export(&mut self) {
        let size = self.canvas.size();
        self.note = match export::save(&self.drawing, (size.x, size.y), &self.out) {
            Ok(stem) => format!("saved {}.svg .png", stem.display()),
            Err(e) => format!("not saved: {e}"),
        };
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

        let after = self.wet.as_ref().map(|m| m.samples.len());
        if after != before
            && !self.blind
            && let (Some(mark), Some(surface)) = (&self.wet, &mut self.surface)
        {
            surface.show_wet(&mark.expand(self.drawing.seed, self.drawing.marks.len()));
        }
    }

    fn sample(&mut self, pos: Pos2, time: f64) {
        if let Some(mark) = &mut self.wet {
            let at = pos - self.canvas.min;
            mark.samples.push(Sample {
                at: pt(at.x, at.y),
                time: time as f32,
                pressure: tablet::pressure().or(self.touch_force),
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
        let bar = Rect::from_min_size(canvas.min, egui::vec2(canvas.width(), toolbar::HEIGHT));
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
            toolbar::show(self, ui, bar);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.keys(ui);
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
