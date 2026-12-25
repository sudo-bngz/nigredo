//! The export screen: the proof on the left, the settings on the right.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Button, Checkbox, Color32, ColorImage, ComboBox, CursorIcon, DragValue,
    FontId, Frame, Grid, Key, Label, Layout, Margin, Modifiers, Panel, Popup, ProgressBar, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, TextureHandle, TextureOptions,
    TextureWrapMode, Ui, Vec2, pos2, vec2,
};
use image::imageops;
use nigredo::Drawing;
use nigredo::export::{self, Area, Compression, Fit, Format, LONGEST_SIDE, Motion, Options};
use nigredo::geometry::Bounds;
use nigredo::layer::acts;

use crate::proof::{Proof, Prover, on_screen};
use crate::sheet::{SHEETS, Sheet};
use crate::theme::{PRESSED, skin};

/// What is remembered from one export to the next.
#[derive(Clone)]
pub struct Habits {
    pub options: Options,
    /// The size of the picture relative to its area, or `None` once the
    /// proportions were set free.
    pub scale: Option<f32>,
    pub folder: PathBuf,
    /// The size for the other kind of picture. Stills and films each keep their
    /// own: a film at the size of a poster would take minutes, and a poster at
    /// the size of a film would be spoilt.
    other: Option<Size>,
    /// Which kind `options` and `scale` are for.
    moving: bool,
    /// The format of the sheet when the size was chosen.
    sheet: Option<Sheet>,
    /// Pixels for a point, for a size of 1.
    unit: f32,
}

#[derive(Clone, Copy)]
struct Size {
    scale: Option<f32>,
    width: u32,
    height: u32,
    density: u32,
}

impl Habits {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            options: Options::default(),
            scale: Some(2.0),
            folder,
            other: None,
            moving: false,
            sheet: None,
            unit: 1.0,
        }
    }
}

impl Habits {
    /// Takes the size of the sheet, once for each format: a size that is chosen
    /// afterwards stays.
    pub fn sheet(&mut self, sheet: Option<Sheet>, place: Bounds) {
        let unit = sheet.map_or(1.0, |s| s.width as f32 / (place.x1 - place.x0));
        if self.sheet == sheet && self.unit == unit {
            return;
        }
        (self.sheet, self.unit) = (sheet, unit);
        self.other = None;
        self.moving = false;
        self.options.area = Area::Sheet;
        self.scale = Some(if sheet.is_some() { unit } else { 2.0 });
        self.options.density = sheet.map_or(144, |s| s.density);
        if self.options.motion() != Motion::Still {
            self.options.motion = Motion::Still;
        }
    }

    /// Turns to a film that runs, or back to a still.
    pub fn film(&mut self, runs: bool, seconds: f32) {
        let o = &mut self.options;
        match &mut o.motion {
            Motion::Loop { seconds: s, .. } if runs => *s = seconds,
            motion if runs => *motion = Motion::Loop { seconds, rate: 30 },
            // A replay or a boil was asked for as such, and stays.
            motion @ Motion::Loop { .. } => *motion = Motion::Still,
            _ => {}
        }
        if runs && !o.format.is_video() {
            // Without ffmpeg, WebP is the next best for a film.
            let video = export::ffmpeg().is_some();
            o.format = if video { Format::Mp4 } else { Format::WebP };
        } else if !runs && o.format.is_video() && o.motion == Motion::Still {
            o.format = Format::Png;
        }
    }
}

pub enum Outcome {
    Stay,
    Close,
    Saved(PathBuf),
}

enum Preset {
    /// A multiple of the area.
    Times(f32),
    /// Exact pixels, at a density.
    Exact(u32, u32, u32),
}

/// Multiples of the sheet, then the formats.
fn presets() -> impl Iterator<Item = (&'static str, Preset)> {
    let times = [("Sheet × 1", 1.0), ("Sheet × 2", 2.0), ("Sheet × 4", 4.0)];
    let times = times.into_iter().map(|(name, k)| (name, Preset::Times(k)));
    let exact = |s: Sheet| (s.name, Preset::Exact(s.width, s.height, s.density));
    times.chain(SHEETS.into_iter().map(exact))
}

pub struct ExportScreen {
    habits: Habits,
    drawing: Arc<Drawing>,
    /// The sheet, and the drawing alone.
    sources: [Bounds; 2],
    name: String,
    prover: Prover,
    asked: Option<Options>,
    proof: Option<Proof>,
    textures: Vec<(TextureHandle, u32)>,
    /// One pixel of the file for one pixel of the screen.
    actual: bool,
    /// The middle of what is seen at actual size, from 0 to 1.
    middle: Vec2,
    /// What the texture at actual size shows: where from, and how much.
    detail: Option<(TextureHandle, [u32; 4])>,
    chequers: TextureHandle,
    /// Save as soon as the proof is ready.
    pending: bool,
    problem: Option<String>,
}

impl ExportScreen {
    pub fn new(
        ui: &Ui,
        drawing: &Drawing,
        sheet: Bounds,
        habits: Habits,
        name: Option<String>,
    ) -> Self {
        let ink = match drawing.is_empty() {
            true => sheet,
            false => export::area(drawing, (1.0, 1.0), Area::Drawing),
        };
        let drawing = Arc::new(drawing.clone());
        let light = Color32::from_gray(255);
        let dark = Color32::from_gray(205);
        let tile = ColorImage::new([2, 2], vec![light, dark, dark, light]);
        let options =
            TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::NEAREST };
        Self {
            sources: [sheet, ink],
            name: name.unwrap_or_else(|| format!("nigredo-{}", drawing.seed)),
            prover: Prover::new(ui.ctx().clone(), drawing.clone()),
            chequers: ui.ctx().load_texture("chequers", tile, options),
            drawing,
            habits,
            asked: None,
            proof: None,
            textures: Vec::new(),
            actual: false,
            middle: vec2(0.5, 0.5),
            detail: None,
            pending: false,
            problem: None,
        }
    }

    pub fn habits(&self) -> &Habits {
        &self.habits
    }

    pub fn show(&mut self, ui: &mut Ui) -> Outcome {
        self.receive(ui);
        let mut outcome = Outcome::Stay;
        let side = Frame::new().fill(skin().panel).inner_margin(Margin::same(14));
        Panel::right("export settings").exact_size(318.0).resizable(false).frame(side).show(
            ui,
            |ui| {
                Panel::bottom("export buttons")
                    .show_separator_line(false)
                    .frame(Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO }))
                    .show(ui, |ui| self.buttons(ui, &mut outcome));
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.settings(ui));
            },
        );
        self.keep_two_sizes();
        self.fit_size();
        if self.asked.as_ref() != Some(&self.habits.options) {
            self.asked = Some(self.habits.options.clone());
            self.prover.ask(self.source(), self.habits.options.clone());
        }
        self.proof_view(ui);

        // A menu or a field being typed in takes these keys for itself.
        let free = !Popup::is_any_open(ui.ctx()) && ui.memory(|m| m.focused().is_none());
        if free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.pending = true;
        }
        if free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            outcome = Outcome::Close;
        }
        if self.pending && self.is_current() {
            self.pending = false;
            match self.save() {
                Ok(path) => outcome = Outcome::Saved(path),
                Err(why) => self.problem = Some(why),
            }
        }
        outcome
    }

    fn source(&self) -> Bounds {
        match self.habits.options.area {
            Area::Sheet => self.sources[0],
            Area::Drawing => self.sources[1],
        }
    }

    fn source_size(&self) -> Vec2 {
        let s = self.source();
        vec2(s.x1 - s.x0, s.y1 - s.y0)
    }

    fn keep_two_sizes(&mut self) {
        let moving = self.habits.options.motion() != Motion::Still;
        if moving == self.habits.moving {
            return;
        }
        let largest = self.source_size().max_elem();
        let h = &mut self.habits;
        // A sheet with a format is filmed at its own size, up to that of a reel.
        let most = match h.sheet {
            Some(_) => h.unit.min(1920.0 / largest),
            None => 1080.0 / largest,
        };
        let o = &mut h.options;
        let now = Size { scale: h.scale, width: o.width, height: o.height, density: o.density };
        let first = Size { scale: Some(most), density: 72, ..now };
        let next = h.other.replace(now).unwrap_or(first);
        h.scale = next.scale;
        (o.width, o.height, o.density) = (next.width, next.height, next.density);
        h.moving = moving;
    }

    /// Follows the area while the proportions are locked.
    fn fit_size(&mut self) {
        if let Some(scale) = self.habits.scale {
            let size = self.source_size() * scale;
            let side = |v: f32| (v.round() as u32).clamp(1, LONGEST_SIDE);
            self.habits.options.width = side(size.x);
            self.habits.options.height = side(size.y);
        }
    }

    /// Whether the proof shows the current settings.
    fn is_current(&self) -> bool {
        self.proof.as_ref().is_some_and(|p| p.options == self.habits.options)
    }

    fn receive(&mut self, ui: &Ui) {
        if let Some(draft) = self.prover.draft() {
            let texture = ui.ctx().load_texture("draft", draft, TextureOptions::LINEAR);
            self.textures = vec![(texture, 0)];
        }
        let Some(proof) = self.prover.latest() else {
            return;
        };
        self.detail = None;
        self.problem = proof.result.as_ref().err().cloned();
        self.pending &= self.problem.is_none();
        if let Ok(shown) = &proof.result {
            self.textures = shown
                .frames
                .iter()
                .map(|(image, delay)| {
                    let options = TextureOptions::LINEAR;
                    (ui.ctx().load_texture("proof", image.clone(), options), *delay)
                })
                .collect();
        }
        self.proof = Some(proof);
    }

    fn save(&self) -> Result<PathBuf, String> {
        let Some(Proof { result: Ok(shown), options }) = &self.proof else {
            return Err("nothing to save".into());
        };
        let folder = &self.habits.folder;
        // A name is a name, not a path.
        let name: String = self
            .name
            .trim()
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '-' } else { c })
            .collect();
        let name = if name.trim_matches('.').is_empty() { "nigredo" } else { &name };
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let path = export::free_path(folder, name, options.format);
        std::fs::write(&path, &shown.bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
        controls_stand_out(ui);
        ui.label(RichText::new("Export").size(19.0).color(skin().text));
        self.format_settings(ui);
        self.size_settings(ui);
        self.motion_settings(ui);
        heading(ui, "File");
        ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            if ui.button("Folder…").clicked()
                && let Some(folder) = pick_folder(&self.habits.folder)
            {
                self.habits.folder = folder;
            }
            let path = self.habits.folder.display().to_string();
            ui.add(Label::new(RichText::new(&path).size(11.5).color(skin().faint)).truncate())
                .on_hover_text(path);
        });
    }

    fn format_settings(&mut self, ui: &mut Ui) {
        let o = &mut self.habits.options;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for format in Format::ALL {
                if pill(ui, format.name(), o.format == format, 52.5) {
                    o.format = format;
                    if format.is_video() && o.motion == Motion::Still {
                        o.motion = Motion::Loop { seconds: self.drawing.clock.length, rate: 30 };
                    }
                }
            }
        });
        hint(
            ui,
            match o.format {
                Format::Png => "Exact. For the web, and to keep working on it.",
                Format::Jpeg => "Small files that open everywhere. No transparency.",
                Format::WebP => "Smaller than JPEG, with transparency and motion.",
                Format::Tiff => "Exact. For printers and image editors.",
                Format::Gif => "Up to 256 colors. Moves everywhere.",
                Format::Mp4 => "H.264, for Instagram, YouTube and everywhere else.",
                Format::Mov => "ProRes, for editing. Large files, with transparency.",
                Format::Svg => "Outlines, sharp at any size. For Illustrator, Figma, a plotter.",
                Format::Pdf => "Outlines, sharp at any size. For print.",
            },
        );
        if matches!(o.format, Format::Svg | Format::Pdf) && filters(&self.drawing) {
            let text = "Outlines have no effects: this file will be without them.";
            ui.label(RichText::new(text).size(11.5).color(skin().alert));
        }
        if o.format.is_video() && export::ffmpeg().is_none() {
            let text = format!("Needs ffmpeg, which was not found: {}", export::HOW_TO_GET_IT);
            ui.label(RichText::new(text).size(11.5).color(skin().alert));
        }
        if o.format == Format::WebP {
            ui.add(check(&mut o.lossless, "Lossless"));
        }
        if matches!(o.format, Format::Jpeg | Format::Mp4)
            || (o.format == Format::WebP && !o.lossless)
        {
            row(ui, "Quality", |ui| {
                ui.add(Slider::new(&mut o.quality, 1..=100));
            });
        }
        if o.format == Format::Jpeg {
            ui.add(check(&mut o.progressive, "Progressive"));
        }
        if o.format == Format::Png {
            ui.add(check(&mut o.indexed, "Limited palette"));
        }
        if o.format == Format::Gif || (o.format == Format::Png && o.indexed) {
            row(ui, "Colors", |ui| {
                ui.add(Slider::new(&mut o.colours, 2..=256).logarithmic(true));
            });
            ui.add(check(&mut o.dither, "Dither"));
        }
        if o.format == Format::Tiff {
            row(ui, "Compression", |ui| {
                for (value, name) in [
                    (Compression::None, "None"),
                    (Compression::Lzw, "LZW"),
                    (Compression::Deflate, "ZIP"),
                ] {
                    if pill(ui, name, o.compression == value, 50.0) {
                        o.compression = value;
                    }
                }
            });
        }
        if o.format.can_be_transparent() {
            ui.add(check(&mut o.transparent, "Transparent background"));
        }
    }

    fn size_settings(&mut self, ui: &mut Ui) {
        heading(ui, "Size");
        let current = presets().find(|(_, p)| match *p {
            Preset::Times(k) => self.habits.scale == Some(k * self.habits.unit),
            Preset::Exact(w, h, d) => {
                let o = &self.habits.options;
                self.habits.scale.is_none() && (o.width, o.height, o.density) == (w, h, d)
            }
        });
        ComboBox::from_id_salt("preset")
            .width(ui.available_width())
            .height(420.0)
            .selected_text(current.as_ref().map_or("Custom", |p| p.0))
            .show_ui(ui, |ui| {
                for (name, preset) in presets() {
                    let picked = current.as_ref().is_some_and(|c| c.0 == name);
                    if !ui.selectable_label(picked, name).clicked() {
                        continue;
                    }
                    match preset {
                        Preset::Times(k) => self.habits.scale = Some(k * self.habits.unit),
                        Preset::Exact(w, h, density) => {
                            self.habits.scale = None;
                            let o = &mut self.habits.options;
                            (o.width, o.height, o.density) = (w, h, density);
                        }
                    }
                }
            });
        let source = self.source_size();
        let o = &mut self.habits.options;
        Grid::new("size").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            let field = |v| DragValue::new(v).range(1..=LONGEST_SIDE).suffix(" px").speed(2.0);
            name(ui, "Width");
            let wide = ui.add(field(&mut o.width));
            ui.end_row();
            name(ui, "Height");
            let high = ui.add(field(&mut o.height));
            ui.end_row();
            // Only the side being changed decides, and the other follows.
            if self.habits.scale.is_some() {
                if wide.changed() {
                    self.habits.scale = Some(o.width as f32 / source.x);
                } else if high.changed() {
                    self.habits.scale = Some(o.height as f32 / source.y);
                }
            }
            name(ui, "Resolution");
            ui.add(DragValue::new(&mut o.density).range(1..=2400).suffix(" ppi"));
            ui.end_row();
        });
        let cm = |v: u32| v as f32 / o.density as f32 * 2.54;
        hint(ui, &format!("Prints at {:.1} × {:.1} cm.", cm(o.width), cm(o.height)));
        let mut locked = self.habits.scale.is_some();
        if ui.add(check(&mut locked, "Keep proportions")).changed() {
            self.habits.scale = locked.then_some(o.width as f32 / source.x);
        }
        row(ui, "Area", |ui| {
            for (value, name) in [(Area::Sheet, "Sheet"), (Area::Drawing, "Drawing only")] {
                if pill(ui, name, o.area == value, 88.0) {
                    o.area = value;
                }
            }
        });
        if !locked {
            row(ui, "Fit", |ui| {
                for (value, name) in [(Fit::Whole, "Whole"), (Fit::Fill, "Fill and cut")] {
                    if pill(ui, name, o.fit == value, 88.0) {
                        o.fit = value;
                    }
                }
            });
        }
    }

    fn motion_settings(&mut self, ui: &mut Ui) {
        if !self.habits.options.format.can_move() {
            return;
        }
        heading(ui, "Motion");
        let o = &mut self.habits.options;
        let length = self.drawing.clock.length;
        let longest = length.max(60.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let now = std::mem::discriminant(&o.motion);
            for (name, motion) in [
                ("Still", Motion::Still),
                ("Loop", Motion::Loop { seconds: length, rate: 30 }),
                ("Replay", Motion::Replay { seconds: 6.0, rate: 15, hold: 2.0, alive: false }),
                ("Boil", Motion::Boil { seeds: 6, rate: 8 }),
            ] {
                if motion == Motion::Still && o.format.is_video() {
                    continue;
                }
                let on = std::mem::discriminant(&motion) == now;
                if pill(ui, name, on, 67.0) && !on {
                    o.motion = motion;
                }
            }
        });
        let moves = self.drawing.moves();
        match &mut o.motion {
            Motion::Still => {}
            Motion::Loop { seconds, rate } => {
                hint(
                    ui,
                    if moves {
                        "The patches run, and the end meets the beginning."
                    } else {
                        "Nothing moves in this drawing: plug an LFO in the rack, \
                         or draw with Displace or Glitch."
                    },
                );
                row(ui, "Duration", |ui| {
                    // Not rounded to a tenth: bars of music would lose their beat.
                    let slider = Slider::new(seconds, 1.0..=longest).suffix(" s");
                    ui.add(slider.min_decimals(1).max_decimals(3));
                });
                row(ui, "Rate", |ui| {
                    ui.add(Slider::new(rate, 5..=60).suffix(" fps"));
                });
            }
            Motion::Replay { seconds, rate, hold, alive } => {
                hint(ui, "The drawing makes itself, gesture after gesture.");
                row(ui, "Duration", |ui| {
                    ui.add(Slider::new(seconds, 1.0..=30.0).suffix(" s").fixed_decimals(1));
                });
                row(ui, "End pause", |ui| {
                    ui.add(Slider::new(hold, 0.0..=5.0).suffix(" s").fixed_decimals(1));
                });
                row(ui, "Rate", |ui| {
                    ui.add(Slider::new(rate, 5..=60).suffix(" fps"));
                });
                if moves {
                    ui.add(check(alive, "Patches run meanwhile"));
                }
            }
            Motion::Boil { seeds, rate } => {
                hint(ui, "The same gestures with several seeds, in a loop.");
                row(ui, "Seeds", |ui| {
                    ui.add(Slider::new(seeds, 2..=16));
                });
                row(ui, "Rate", |ui| {
                    ui.add(Slider::new(rate, 2..=24).suffix(" fps"));
                });
            }
        }
        if o.format.is_video() {
            row(ui, "Repeat", |ui| {
                ui.add(Slider::new(&mut o.times, 1..=20).suffix(" ×"));
            });
            if let Some(excerpt) = &self.drawing.excerpt {
                let name = format!("With the music: {}", excerpt.track.name);
                ui.add(check(&mut o.sound, &name));
            }
        }
    }

    fn buttons(&mut self, ui: &mut Ui, outcome: &mut Outcome) {
        if let Some(problem) = &self.problem {
            ui.label(RichText::new(problem).size(12.0).color(skin().alert));
        }
        controls_stand_out(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = if self.pending { "Exporting…" } else { "Export" };
            let text = RichText::new(text).size(14.0).color(Color32::WHITE);
            let export = Button::new(text).fill(PRESSED).min_size(vec2(120.0, 32.0));
            if ui.add_enabled(!self.pending, export).on_hover_text("Enter").clicked() {
                self.pending = true;
                self.problem = None;
            }
            let cancel = Button::new(RichText::new("Cancel").size(14.0));
            if ui.add(cancel.min_size(vec2(90.0, 32.0))).on_hover_text("Esc").clicked() {
                *outcome = Outcome::Close;
            }
        });
    }

    fn proof_view(&mut self, ui: &mut Ui) {
        let (desk, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        ui.painter().rect_filled(desk, 0.0, skin().desk);
        let (bar, stage) = desk.split_top_bottom_at_y(desk.bottom() - 34.0);
        let (stage, bar) = (bar, stage);

        let full = match &self.proof {
            Some(Proof { result: Ok(shown), .. }) => shown.full.as_ref(),
            _ => None,
        };
        let ppp = ui.pixels_per_point();
        if self.actual
            && let Some(full) = full
        {
            // The part of the file that the stage can show.
            let room = stage.size() * ppp;
            let size = vec2(full.width() as f32, full.height() as f32);
            if response.dragged() {
                self.middle -= response.drag_delta() * ppp / size;
            }
            let half = (room / size / 2.0).min(vec2(0.5, 0.5));
            self.middle = self.middle.clamp(half, Vec2::splat(1.0) - half);
            let seen = [room.x.min(size.x) as u32, room.y.min(size.y) as u32].map(|v| v.max(1));
            let from = |m: f32, whole: u32, seen: u32| {
                ((m * whole as f32 - seen as f32 / 2.0).max(0.0) as u32).min(whole - seen)
            };
            let part = [
                from(self.middle.x, full.width(), seen[0]),
                from(self.middle.y, full.height(), seen[1]),
                seen[0],
                seen[1],
            ];
            if self.detail.as_ref().is_none_or(|d| d.1 != part) {
                let crop = imageops::crop_imm(full, part[0], part[1], part[2], part[3]).to_image();
                let image = on_screen(&crop);
                self.detail =
                    Some((ui.ctx().load_texture("detail", image, TextureOptions::NEAREST), part));
            }
            if let Some((texture, _)) = &self.detail {
                let size = vec2(seen[0] as f32, seen[1] as f32) / ppp;
                // On whole pixels, or the exact view would be blurred.
                let corner = ((stage.center() - size / 2.0).to_vec2() * ppp).round() / ppp;
                let place = Rect::from_min_size(corner.to_pos2(), size);
                self.picture(ui, place, texture);
            }
            ui.ctx().set_cursor_icon(if response.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Default
            });
        } else if let Some(texture) = self.current_frame(ui) {
            // The size of the file, so that a small picture is not blown up.
            let o = self.proof.as_ref().map_or(&self.habits.options, |p| &p.options);
            let size = vec2(o.width as f32, o.height as f32) / ppp;
            let room = stage.shrink(28.0).size();
            let shrink = (room.x / size.x).min(room.y / size.y).min(1.0);
            let place = Rect::from_center_size(stage.center(), size * shrink);
            self.picture(ui, place, texture);
        }
        self.status(ui, bar);
    }

    /// The frame of the film for this moment.
    fn current_frame(&self, ui: &Ui) -> Option<&TextureHandle> {
        let total: u32 = self.textures.iter().map(|t| t.1).sum();
        if total == 0 {
            return self.textures.first().map(|t| &t.0);
        }
        let mut now = (ui.input(|i| i.time) * 1000.0) as u64 % u64::from(total);
        for (texture, delay) in &self.textures {
            if now < u64::from(*delay) {
                let rest = u64::from(*delay) - now;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(rest));
                return Some(texture);
            }
            now -= u64::from(*delay);
        }
        self.textures.last().map(|t| &t.0)
    }

    fn picture(&self, ui: &Ui, place: Rect, texture: &TextureHandle) {
        let painter = ui.painter();
        if self.proof.as_ref().is_some_and(|p| p.options.is_transparent()) {
            let tiles = Rect::from_min_max(pos2(0.0, 0.0), (place.size() / 16.0).to_pos2());
            painter.image(self.chequers.id(), place, tiles, Color32::WHITE);
        }
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(texture.id(), place, whole, Color32::WHITE);
    }

    fn status(&mut self, ui: &mut Ui, bar: Rect) {
        ui.painter().rect_filled(bar, 0.0, skin().strip);
        ui.painter().hline(bar.x_range(), bar.top(), Stroke::new(1.0, skin().edge));
        let layout = Layout::left_to_right(Align::Center);
        let inner = egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 0.0))).layout(layout);
        let mut ui = ui.new_child(inner);
        let moving = self.textures.len() > 1;
        if pill(&mut ui, "Fit", !self.actual || moving, 44.0) {
            self.actual = false;
        }
        ui.add_enabled_ui(!moving, |ui| {
            if pill(ui, "100%", self.actual && !moving, 50.0) {
                self.actual = true;
            }
        });
        if self.is_current() {
            if let Some(Proof { result: Ok(shown), options }) = &self.proof {
                let mut text = format!(
                    "{}   {} × {} px   {}",
                    options.format.name(),
                    options.width,
                    options.height,
                    weight(shown.bytes.len())
                );
                let motion = options.motion();
                if motion != Motion::Still {
                    let times = if options.format.is_video() { options.times.max(1) } else { 1 };
                    let seconds = motion.seconds() * times as f32;
                    text += &format!("   {} frames, {:.1} s", motion.frames(), seconds);
                }
                ui.label(RichText::new(text).size(12.5).color(skin().text));
            }
        } else {
            let part = self.prover.progress();
            ui.add(ProgressBar::new(part).desired_width(160.0).desired_height(8.0));
            ui.label(RichText::new("Preparing the preview").size(12.5).color(skin().faint));
        }
    }
}

fn pick_folder(from: &Path) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title("Export to");
    // The default folder may not exist yet.
    let start = from.ancestors().find(|p| p.is_dir());
    start.map_or(dialog.clone(), |p| dialog.set_directory(p)).pick_folder()
}

fn weight(bytes: usize) -> String {
    let kb = bytes as f64 / 1000.0;
    match kb {
        k if k < 10.0 => format!("{k:.1} KB"),
        k if k < 1000.0 => format!("{k:.0} KB"),
        k => format!("{:.1} MB", k / 1000.0),
    }
}

/// The stock controls are as grey as the panel they lie on here.
fn controls_stand_out(ui: &mut Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
        state.bg_fill = skin().button;
        state.weak_bg_fill = skin().button;
        state.bg_stroke = Stroke::new(1.0, skin().edge);
    }
    // The rail of a slider takes this one.
    ui.visuals_mut().selection.bg_fill = PRESSED;
    ui.visuals_mut().slider_trailing_fill = true;
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new(text).size(14.0).color(skin().text));
}

/// Whether some effect that shows would be lost in outlines.
fn filters(d: &Drawing) -> bool {
    acts(&d.effects)
        || d.visible().any(|l| acts(&l.effects) || d.group_of(l).is_some_and(|g| acts(&g.effects)))
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(skin().faint));
}

fn name(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(skin().text));
}

fn check<'a>(value: &'a mut bool, text: &'a str) -> Checkbox<'a> {
    Checkbox::new(value, RichText::new(text).size(12.5).color(skin().text))
}

fn row(ui: &mut Ui, text: &str, controls: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (r, _) = ui.allocate_exact_size(vec2(78.0, 20.0), Sense::hover());
        let font = FontId::proportional(12.5);
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, font, skin().text);
        ui.spacing_mut().slider_width = 125.0;
        controls(ui);
    });
}

/// One of a few exclusive choices.
fn pill(ui: &mut Ui, text: &str, on: bool, width: f32) -> bool {
    let (fill, ink) = if on { (PRESSED, Color32::WHITE) } else { (skin().button, skin().text) };
    let text = RichText::new(text).size(12.5).color(ink);
    let button = Button::new(text)
        .fill(fill)
        .stroke(Stroke::new(1.0, skin().edge))
        .min_size(vec2(width, 24.0));
    ui.add(button).clicked()
}
