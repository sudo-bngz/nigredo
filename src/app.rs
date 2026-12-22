use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, DragValue, Event, FontId, Frame, Key, Layout,
    Margin, Modifiers, Panel, PointerButton, Pos2, Rect, RichText, Sense, TextStyle, TouchPhase,
    Ui, ViewportCommand,
};
use nigredo::geometry::pt;
use nigredo::{Drawing, Ink, Mark, Mirror, Sample, Settings, Tool, export};

use crate::surface::Surface;
use crate::tablet;

const BLACK: Color32 = Color32::from_rgb(10, 10, 10);
const GREY: Color32 = Color32::from_rgb(140, 140, 140);
const WHITE: Color32 = Color32::from_rgb(240, 240, 240);

const TOOLS: [(Tool, Key, &str); 4] = [
    (Tool::Ink, Key::I, "ink"),
    (Tool::Form, Key::F, "form"),
    (Tool::Blot, Key::B, "blot"),
    (Tool::Shard, Key::S, "shard"),
];

const HELP: &str = "\
i f b s      ink, form, blot, shard
up down      size
left right   chaos
x            black or white
t            tone
o            outline
m            mirror
r            reroll: same gestures, new chance
e            export svg and png
cmd/ctrl n   new sheet
tab          hide the bar
h            this help

there is no undo";

pub struct App {
    drawing: Drawing,
    settings: Settings,
    /// The mark under the hand.
    wet: Option<Mark>,
    surface: Option<Surface>,
    canvas: Rect,
    touch_force: Option<f32>,
    last_frame: f64,
    out: PathBuf,
    note: String,
    bar: bool,
    help: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, drawing: Drawing, out: PathBuf) -> Self {
        tablet::watch();
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.all_styles_mut(|style| {
            for font in style.text_styles.values_mut() {
                *font = FontId::monospace(12.0);
            }
            style.spacing.item_spacing.x = 10.0;
            style.spacing.button_padding = egui::vec2(2.0, 2.0);
        });
        Self {
            drawing,
            settings: Settings::default(),
            wet: None,
            surface: None,
            canvas: Rect::NOTHING,
            touch_force: None,
            last_frame: 0.0,
            out,
            note: "h for help".into(),
            bar: true,
            help: false,
        }
    }

    fn keys(&mut self, ui: &Ui) {
        // Letters and arrows only: digits and brackets move between layouts.
        let hit = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let s = &mut self.settings;
        for (tool, key, _) in TOOLS {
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
        if hit(Key::X) {
            s.ink = s.ink.other();
        }
        if hit(Key::T) {
            s.opacity = next_tone(s.opacity);
        }
        if hit(Key::O) {
            s.outline = !s.outline;
        }
        if hit(Key::M) {
            s.mirror = s.mirror.next();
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

    fn reroll(&mut self) {
        self.drawing.reroll();
        self.surface = None;
        self.note.clear();
    }

    fn new_sheet(&mut self) {
        self.drawing = Drawing::default();
        self.surface = None;
        self.note = "new sheet".into();
    }

    fn export(&mut self) {
        let size = self.canvas.size();
        self.note = match export::save(&self.drawing, (size.x, size.y), &self.out) {
            Ok(stem) => format!("saved {}.svg .png", stem.display()),
            Err(e) => format!("not saved: {e}"),
        };
    }

    fn show_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            for (tool, _, name) in TOOLS {
                let on = self.settings.tool == tool;
                if cell(ui, name, on).clicked() {
                    self.settings.tool = tool;
                }
            }
            let s = &mut self.settings;
            ui.label(RichText::new("size").color(GREY));
            ui.add(DragValue::new(&mut s.size).range(1.0..=200.0).speed(0.5).fixed_decimals(0));
            ui.label(RichText::new("chaos").color(GREY));
            let mut percent = s.chaos * 100.0;
            if ui
                .add(DragValue::new(&mut percent).range(0.0..=100.0).speed(0.5).fixed_decimals(0))
                .changed()
            {
                s.chaos = percent / 100.0;
            }
            let ink = match s.ink {
                Ink::Black => "x:black",
                Ink::White => "x:white",
            };
            if cell(ui, ink, true).clicked() {
                s.ink = s.ink.other();
            }
            if cell(ui, &format!("tone:{:.0}", s.opacity * 100.0), s.opacity < 1.0).clicked() {
                s.opacity = next_tone(s.opacity);
            }
            if cell(ui, "outline", s.outline).clicked() {
                s.outline = !s.outline;
            }
            let mirror = match s.mirror {
                Mirror::Off => "mirror",
                Mirror::LeftRight => "mirror:x",
                Mirror::TopBottom => "mirror:y",
                Mirror::Both => "mirror:xy",
            };
            if cell(ui, mirror, s.mirror != Mirror::Off).clicked() {
                s.mirror = s.mirror.next();
            }
            if cell(ui, "reroll", false).clicked() {
                self.reroll();
            }
            if cell(ui, "export", false).clicked() {
                self.export();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("seed {}", self.drawing.seed)).color(WHITE));
                ui.add(egui::Label::new(RichText::new(&self.note).color(GREY)).truncate());
            });
        });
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
        // The sheet holds still while the hand is down.
        if self.wet.is_none() {
            self.canvas = canvas;
        }
        let scale = ui.pixels_per_point();
        let pixels = [canvas.width(), canvas.height()].map(|v| (v * scale).round() as u32);
        if self.wet.is_none() && !self.surface.as_ref().is_some_and(|s| s.fits(pixels, scale)) {
            self.surface = Surface::new(ui.ctx(), pixels, scale, &self.drawing);
        }
        self.hand(ui, response.contains_pointer());
        if let Some(surface) = &self.surface {
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let size = surface.texture().resolution_vec2() / scale;
            let place = Rect::from_min_size(self.canvas.min, size);
            ui.painter().image(surface.texture().id(), place, whole, Color32::WHITE);
        }
        if response.contains_pointer() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if self.help {
            let galley = ui.painter().layout_no_wrap(HELP.into(), FontId::monospace(13.0), WHITE);
            let area = Align2::CENTER_CENTER.anchor_size(canvas.center(), galley.size());
            ui.painter().rect_filled(area.expand(24.0), 0.0, BLACK);
            ui.painter().galley(area.min, galley, WHITE);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.keys(ui);
        if self.bar {
            let frame = Frame::new().fill(BLACK).inner_margin(Margin::symmetric(10, 0));
            Panel::bottom("bar")
                .exact_size(28.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ui, |ui| self.show_bar(ui));
        }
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

fn cell(ui: &mut Ui, text: &str, on: bool) -> egui::Response {
    let colour = if on { WHITE } else { GREY };
    let text = RichText::new(text).text_style(TextStyle::Button).color(colour);
    ui.add(Button::new(text).frame(false))
}
