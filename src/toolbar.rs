//! The toolbar: a row of labelled icons, the Create and Affect menus, and under
//! them a strip with the options of whatever is active.

use eframe::egui::color_picker::{Alpha, color_picker_color32};
use eframe::egui::{
    Align, Align2, Color32, DragValue, FontId, Frame, Id, Label, Layout, Mesh, Painter, Popup,
    PopupCloseBehavior, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use nigredo::export::LONGEST_SIDE;
use nigredo::patch::Kind;
use nigredo::track::Track;
use nigredo::{Ink, Mirror, ROUND, Settings, Tool};

use crate::app::{App, Next};
use crate::icons::{self, Icon};
use crate::music::{Music, OUTLINE};
use crate::sheet::{SHEETS, Sheet};
use crate::theme::{self, PRESSED, skin};

pub const COMMAND: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
const ROW: f32 = 58.0;
const STRIP: f32 = 26.0;

/// What the menus list: the tool, its icon, its name and its key.
pub const TOOLS: [(Tool, Icon, &str, &str); 10] = [
    (Tool::Shape, icons::shape, "Shapes", "F"),
    (Tool::Speed, icons::speed, "Speed Shapes", "V"),
    (Tool::Ink, icons::ink, "Ink", "I"),
    (Tool::Blot, icons::blot, "Blots", "B"),
    (Tool::Shard, icons::shard, "Shards", "S"),
    (Tool::Type, icons::letters, "Type Shapes", "L"),
    (Tool::Web, icons::web, "Web", "W"),
    (Tool::Roots, icons::roots, "Roots", "G"),
    (Tool::Bristle, icons::bristle, "Dry Brush", "U"),
    (Tool::Mic, icons::mic, "Mic Shapes", "A"),
];

/// The affects that are a number in the settings, and off at its lowest.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Affect {
    Mirror,
    Kaleidoscope,
    Echo,
    Displace,
    Glitch,
    Gradient,
    Switcher,
    Sound,
}

const AFFECTS: [(Affect, Icon, &str, &str); 8] = [
    (Affect::Mirror, icons::mirror, "Mirror", "M"),
    (Affect::Kaleidoscope, icons::kaleidoscope, "Kaleidoscope", "K"),
    (Affect::Echo, icons::echo, "Echo", "P"),
    (Affect::Displace, icons::displace, "Displace", "J"),
    (Affect::Glitch, icons::glitch, "Glitch", "Q"),
    (Affect::Gradient, icons::gradient, "Gradient", "Y"),
    (Affect::Switcher, icons::switcher, "Color Switcher", "C"),
    (Affect::Sound, icons::sound, "Sound", "N"),
];

impl Affect {
    fn is_on(self, s: &Settings) -> bool {
        match self {
            Self::Mirror => s.mirror != Mirror::Off,
            Self::Kaleidoscope => s.folds > 1,
            Self::Echo => s.echoes > 0,
            Self::Displace => s.bend > 0.0,
            Self::Glitch => s.glitch > 0.0,
            Self::Gradient => s.fade > 0.0,
            Self::Switcher => s.drift > 0.0,
            Self::Sound => s.sound > 0.0,
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Self::Mirror => Kind::Mirror,
            Self::Kaleidoscope => Kind::Kaleidoscope,
            Self::Echo => Kind::Echo,
            Self::Displace => Kind::Displace,
            Self::Glitch => Kind::Glitch,
            Self::Gradient => Kind::Gradient,
            Self::Switcher => Kind::Switcher,
            Self::Sound => Kind::Sound,
        }
    }

    pub fn toggle(self, s: &mut Settings) {
        let on = !self.is_on(s);
        let amount = |value: f32| if on { value } else { 0.0 };
        match self {
            Self::Mirror => s.mirror = if on { Mirror::LeftRight } else { Mirror::Off },
            Self::Kaleidoscope => s.folds = if on { 6 } else { 1 },
            Self::Echo => s.echoes = if on { 4 } else { 0 },
            Self::Displace => s.bend = amount(0.4),
            Self::Glitch => s.glitch = amount(0.4),
            Self::Gradient => s.fade = amount(1.0),
            Self::Switcher => s.drift = amount(0.4),
            Self::Sound => s.sound = amount(0.8),
        }
    }
}

/// Draws over the top of `canvas` and returns the height it took.
pub fn show(app: &mut App, ui: &mut Ui, canvas: Rect) -> f32 {
    let row = Rect::from_min_size(canvas.min, vec2(canvas.width(), ROW));
    let units = units(app);
    let (places, lines) = arrange(ui, &units, canvas.width() - 24.0);
    let strip = Rect::from_min_size(row.left_bottom(), vec2(canvas.width(), lines as f32 * STRIP));
    ui.painter().add(gradient(row));
    ui.painter().rect_filled(strip, 0.0, skin().strip);
    for y in [row.bottom(), strip.bottom()] {
        ui.painter().hline(canvas.x_range(), y, Stroke::new(1.0, skin().edge));
    }
    let left = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 0.0))).layout(left), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        buttons(app, ui);
    });
    for (unit, at) in units.into_iter().zip(places) {
        let corner = strip.min + vec2(12.0, 0.0) + at;
        let place = Rect::from_min_max(corner, pos2(strip.right() - 12.0, corner.y + STRIP));
        let builder = UiBuilder::new().max_rect(place).layout(left).id_salt(unit);
        let mut child = ui.new_child(builder);
        child.spacing_mut().item_spacing.x = 8.0;
        options(app, &mut child, unit);
        let width = child.min_rect().width();
        let id = width_id(unit);
        if ui.data(|d| d.get_temp(id)) != Some(width) {
            ui.data_mut(|d| d.insert_temp(id, width));
            ui.ctx().request_repaint();
        }
    }
    ROW + strip.height()
}

/// A group of options that stays together when the strip wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Unit {
    Film,
    Music,
    Select,
    Tool,
    Patch,
    Affect(usize),
    Blindness,
    Input,
}

fn units(app: &App) -> Vec<Unit> {
    let mut units = Vec::new();
    if app.film.is_some() {
        units.push(Unit::Film);
    }
    if app.drawing.excerpt.is_some() || app.music.is_reading() {
        units.push(Unit::Music);
    }
    units.push(match () {
        () if app.select.on => Unit::Select,
        () if app.playing => Unit::Patch,
        () => Unit::Tool,
    });
    let draws = !app.playing && !app.select.on;
    let on = AFFECTS.iter().enumerate().filter(|(_, a)| draws && a.0.is_on(&app.settings));
    units.extend(on.map(|(i, _)| Unit::Affect(i)));
    if app.blind {
        units.push(Unit::Blindness);
    }
    if app.ear.is_some() {
        units.push(Unit::Input);
    }
    units
}

fn width_id(unit: Unit) -> Id {
    Id::unique("strip").with(unit)
}

/// Fills lines from left to right, with the widths measured last time.
fn arrange(ui: &Ui, units: &[Unit], available: f32) -> (Vec<Vec2>, usize) {
    let (mut x, mut line) = (0.0, 0);
    let places = units
        .iter()
        .map(|&unit| {
            let width: f32 = ui.data(|d| d.get_temp(width_id(unit))).unwrap_or(150.0);
            if x > 0.0 && x + width > available {
                (x, line) = (0.0, line + 1);
            }
            let at = vec2(x, line as f32 * STRIP);
            x += width + 8.0;
            at
        })
        .collect();
    (places, line + 1)
}

fn buttons(app: &mut App, ui: &mut Ui) {
    let file = button(ui, "File", true, icons::file);
    Popup::menu(&file).frame(menu_frame()).show(|ui| files(app, ui));
    let line = app.settings.line.is_some();
    let style = if line { icons::style_line } else { icons::style_fill };
    if button(ui, "Style", false, style).on_hover_text("Fill or line (O)").clicked() {
        app.toggle_line();
    }
    if button(ui, "Clear", false, icons::clear).on_hover_text("New sheet (Cmd/Ctrl N)").clicked() {
        app.clear(ui.ctx());
    }
    let format = button(ui, "Format", true, icons::format);
    let menu = Popup::menu(&format).frame(menu_frame());
    menu.close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| formats(app, ui));
    field(ui, "Weight", 62.0, 55.0, |ui| stepper(ui, &mut app.line_weight));
    app.sync_line();
    divider(ui);

    let active = app.active_colour();
    let wheel = button(ui, "Color", true, |p, r, _| icons::wheel(p, r, active));
    Popup::menu(&wheel).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().slider_width = 200.0;
        let [r, g, b] = app.active_colour();
        let mut picked = Color32::from_rgb(r, g, b);
        if color_picker_color32(ui, &mut picked, Alpha::Opaque) {
            app.set_active_colour([picked.r(), picked.g(), picked.b()]);
        }
    });
    let on_paper = app.settings.ink == Ink::Paper;
    let (front, back) =
        if on_paper { (app.drawing.paper, app.colour) } else { (app.colour, app.drawing.paper) };
    let name = if on_paper { "Background" } else { "Foreground" };
    let swatch = button(ui, name, false, |p, r, _| icons::swatches(p, r, front, back));
    if swatch.on_hover_text("Draw with the other colour (X)").clicked() {
        app.swap_ink();
    }
    field(ui, "Opacity", 78.0, 70.0, |ui| {
        slider(ui, 70.0, &mut app.settings.opacity, 0.05..=1.0);
    });
    divider(ui);

    let current =
        TOOLS.iter().find(|t| t.0 == app.settings.tool).map_or(icons::shape as Icon, |t| t.1);
    let create = button(ui, "Create", true, current);
    Popup::menu(&create).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (tool, icon, name, key) in TOOLS {
            let on = !app.playing && app.settings.tool == tool;
            if item(ui, icon, name, key, Some(on)).clicked() {
                app.choose_tool(tool);
            }
        }
    });
    let affect = button(ui, "Affect", true, icons::mirror);
    let menu = Popup::menu(&affect).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    menu.frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (affect, icon, name, key) in AFFECTS {
            let on = !app.playing && affect.is_on(&app.settings);
            if item(ui, icon, name, key, Some(on)).clicked() {
                app.choose_affect(affect);
            }
        }
        if item(ui, icons::blind, "Blindness", "D", Some(app.blind)).clicked() {
            app.blind = !app.blind;
        }
    });
    let patch = button(ui, "Patch", false, icons::cables);
    if patch.on_hover_text("Rewire it with modules and cables (Space)").clicked() {
        app.toggle_rack();
    }
    let layers = button(ui, "Layers", false, icons::layers);
    if layers.on_hover_text("Show or hide the layers (Cmd/Ctrl L)").clicked() {
        app.panel.open = !app.panel.open;
    }
    let arrange = button(ui, "Arrange", false, icons::tracks);
    let hint = format!("The layers in time: clips, automation, transitions ({COMMAND} T)");
    if arrange.on_hover_text(hint).clicked() {
        app.toggle_arrange(ui);
    }
    let live = button(ui, "Live", false, icons::live);
    let hint = format!("Play the layers in front of people ({COMMAND} Shift L)");
    if live.on_hover_text(hint).clicked() {
        app.toggle_live();
    }
    let runs = app.film.as_ref().is_some_and(|f| f.runs);
    let (name, picture): (_, Icon) =
        if runs { ("Pause", icons::pause) } else { ("Play", icons::play) };
    if button(ui, name, false, picture).on_hover_text("Run the patches (Enter)").clicked() {
        app.toggle_film(ui);
    }
    let music = button(ui, "Music", true, icons::note);
    Popup::menu(&music).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if item(ui, icons::note, "Open a track...", "", None).clicked()
            && let Some(path) = Music::ask()
        {
            app.load(ui.ctx(), path);
        }
        if item(ui, icons::steps, "Built-in groove", "", None).clicked() {
            app.take_off();
            app.put_on(Track::groove());
            app.run(ui);
        }
        if app.drawing.excerpt.is_some() && item(ui, icons::clear, "No music", "", None).clicked() {
            app.take_off();
        }
    });
    divider(ui);

    let reroll = button(ui, "Reroll", false, icons::die);
    if reroll.on_hover_text("Same gestures, new chance (R)").clicked() {
        app.reroll();
    }
    if button(ui, "Export", false, icons::export)
        .on_hover_text("Formats, size, motion (E)")
        .clicked()
    {
        app.open_export(ui);
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if button(ui, "Hide", false, icons::hide).on_hover_text("Tab brings it back").clicked() {
            app.bar = false;
        }
        if button(ui, "Help", false, icons::help).on_hover_text("H").clicked() {
            app.help = !app.help;
        }
        let (name, icon, hint): (_, Icon, _) = if theme::is_light() {
            ("Dark", icons::moon, "Put the lights out")
        } else {
            ("Light", icons::sun, "Put the lights on")
        };
        if button(ui, name, false, icon).on_hover_text(hint).clicked() {
            theme::switch(ui.ctx());
        }
        // The first to go in a narrow window.
        if ui.available_width() > 86.0 {
            label(ui, &format!("Seed {}", app.drawing.seed));
        }
    });
}

fn files(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let key = |k: &str| format!("{COMMAND} {k}");
    if item(ui, icons::file, "New", &key("N"), None).clicked() {
        app.clear(ui.ctx());
    }
    if item(ui, icons::folder, "Open...", &key("O"), None).clicked() {
        app.go_to(ui.ctx(), Next::Ask);
    }
    let hint = key("I");
    if item(ui, icons::picture, "Import pictures and videos...", &hint, None).clicked() {
        app.ask_for_import(ui.ctx());
    }
    if item(ui, icons::export, "Save", &key("S"), None).clicked() {
        app.save(false);
    }
    if item(ui, icons::export, "Save as...", &key("Shift S"), None).clicked() {
        app.save(true);
    }
    let recent = app.files.recent.clone();
    let mut recent = recent.iter().filter(|p| p.is_file()).peekable();
    if recent.peek().is_some() {
        ui.separator();
    }
    for path in recent {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let hit = item(ui, icons::file, &name, "", None);
        if hit.on_hover_text(path.display().to_string()).clicked() {
            app.go_to(ui.ctx(), Next::Open(path.clone()));
        }
    }
}

fn formats(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let size = |s: Sheet| format!("{} × {}", s.width, s.height);
    if item(ui, icons::format, "The window", "", Some(app.sheet.is_none())).clicked() {
        app.set_sheet(None);
        ui.close();
    }
    for s in SHEETS {
        // The density says nothing here, where all is on a screen.
        let name = s.name.trim_end_matches(", 300 ppi");
        if item(ui, icons::format, name, &size(s), Some(app.sheet == Some(s))).clicked() {
            app.set_sheet(Some(s));
            ui.close();
        }
    }
    ui.horizontal(|ui| {
        ui.add_space(11.0);
        ui.set_height(30.0);
        label(ui, "Custom");
        let current = app.sheet.map_or((1080, 1920), |s| (s.width, s.height));
        let (mut w, mut h) = current;
        let side = |v| DragValue::new(v).range(64..=LONGEST_SIDE).suffix(" px");
        ui.add(side(&mut w));
        ui.add(side(&mut h));
        if (w, h) != current {
            app.set_sheet(Some(Sheet::custom(w, h)));
        }
    });
    let hint = "The center, the thirds, and what Instagram covers. Not exported.";
    if item(ui, icons::guides, "Guides", "Z", Some(app.guides)).on_hover_text(hint).clicked() {
        app.guides = !app.guides;
    }
}

fn options(app: &mut App, ui: &mut Ui, unit: Unit) {
    let first = if app.film.is_some() { unit == Unit::Film } else { false };
    if !first && (app.film.is_some() || !matches!(unit, Unit::Tool | Unit::Patch | Unit::Select)) {
        divider(ui);
    }
    match unit {
        Unit::Film => film_options(app, ui),
        Unit::Music => music_options(app, ui),
        Unit::Select => {
            title(ui, "Select");
            app.select_options(ui);
        }
        Unit::Tool if app.erasing => {
            title(ui, "Eraser");
            width_option(&mut app.settings, ui);
        }
        Unit::Tool => tool_options(&mut app.settings, ui),
        Unit::Patch => patch_options(app, ui),
        Unit::Affect(i) => affect_options(i, &mut app.settings, ui),
        Unit::Blindness => title(ui, "Blindness"),
        Unit::Input => input_options(app, ui),
    }
}

fn film_options(app: &mut App, ui: &mut Ui) {
    let Some(film) = &mut app.film else {
        return;
    };
    let before = film.now;
    slider(ui, 190.0, &mut film.now, 0.0..=app.length);
    if film.now != before {
        // Taking the head stops the film, as with a tape.
        film.runs = false;
    }
    let time = format!("{:.1} s", film.now);
    let (r, _) = ui.allocate_exact_size(vec2(34.0, 18.0), Sense::hover());
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        time,
        FontId::proportional(11.5),
        skin().text,
    );
    if app.drawing.excerpt.is_some() {
        // The music decides, in bars.
        bars_menu(app, ui);
        if link(ui, "Stop").on_hover_text("Back to the still drawing").clicked() {
            app.stop_film();
        }
        return;
    }
    label(ui, "Loop");
    let share = film.now / app.length;
    let mut root = app.length.sqrt();
    slider(ui, 80.0, &mut root, 1.0..=app.length.max(60.0).sqrt());
    let length = (root * root * 2.0).round() / 2.0;
    if (length - app.length).abs() > 0.26 {
        // The film stays at the same place in the loop.
        app.length = length;
        film.now = share * length;
    }
    label(ui, &format!("{:.1} s", app.length));
    if link(ui, "Stop").on_hover_text("Back to the still drawing").clicked() {
        app.stop_film();
    }
}

fn patch_options(app: &mut App, ui: &mut Ui) {
    title(ui, "Patch");
    let names = app.bench.names();
    let text = format!("{} \u{23f7}", names[app.bench.at()]);
    let chosen = link(ui, &text).on_hover_text("Draw with another patch of the rack");
    Popup::menu(&chosen).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, name) in names.iter().enumerate() {
            let key = if i < 9 { format!("{COMMAND} {}", i + 1) } else { String::new() };
            if item(ui, icons::cables, name, &key, Some(i == app.bench.at())).clicked() {
                app.choose_patch(i);
            }
        }
    });
    if !app.rack_open && link(ui, "Edit").clicked() {
        app.toggle_rack();
    }
    if link(ui, "Back to the toolbar").on_hover_text("The patch is kept").clicked() {
        app.leave_patch();
    }
}

pub fn link(ui: &mut Ui, text: &str) -> Response {
    let text = RichText::new(text).size(11.5).color(skin().link).underline();
    ui.add(Label::new(text).selectable(false).sense(Sense::click()))
}

fn tool_options(s: &mut Settings, ui: &mut Ui) {
    title(ui, s.tool.kind().spec().name);
    match s.tool {
        Tool::Brush => {
            width_option(s, ui);
            let hint = "The weight of a pen, or a slow hand, makes it wider";
            if link(ui, if s.pressed { "Pressed" } else { "Even" }).on_hover_text(hint).clicked() {
                s.pressed = !s.pressed;
            }
            return;
        }
        Tool::Line => return width_option(s, ui),
        Tool::Rectangle => {
            slider(ui, 70.0, &mut s.round, 0.0..=1.0);
            return label(ui, "Round corners");
        }
        Tool::Ellipse => {
            let mut sides = s.sides as f32;
            slider(ui, 70.0, &mut sides, 3.0..=ROUND as f32);
            s.sides = sides.round() as u32;
            let said =
                if s.sides >= ROUND { "Round".to_owned() } else { format!("{} sides", s.sides) };
            return label(ui, &said);
        }
        Tool::Fill => return label(ui, "Click inside something: it fills up to its edges."),
        _ => {}
    }
    if matches!(s.tool, Tool::Shape | Tool::Speed | Tool::Mic) {
        if choice(ui, s.curved, icons::curved).on_hover_text("Curves").clicked() {
            s.curved = true;
        }
        if choice(ui, !s.curved, icons::angular).on_hover_text("Straight segments").clicked() {
            s.curved = false;
        }
        label(ui, "Line Type");
    }
    let size = match s.tool {
        Tool::Shape => "Spikes",
        Tool::Speed => "Speed",
        Tool::Ink | Tool::Bristle => "Width",
        Tool::Web => "Reach",
        Tool::Mic => "Height",
        _ => "Size",
    };
    // Square root: fine control where small sizes live.
    let mut root = s.size.sqrt();
    slider(ui, 70.0, &mut root, 1.0..=200f32.sqrt());
    s.size = root * root;
    label(ui, size);
    slider(ui, 70.0, &mut s.chaos, 0.0..=1.0);
    label(ui, "Chaos");
}

fn width_option(s: &mut Settings, ui: &mut Ui) {
    let mut root = s.size.sqrt();
    slider(ui, 90.0, &mut root, 1.0..=200f32.sqrt());
    s.size = root * root;
    label(ui, &format!("Width {:.0}", s.size));
}

fn affect_options(i: usize, s: &mut Settings, ui: &mut Ui) {
    let (affect, _, name, _) = AFFECTS[i];
    title(ui, name);
    // The ranges start above zero, which would switch the affect off mid-drag.
    let share = 0.02..=1.0;
    match affect {
        Affect::Mirror => {
            for (axis, name) in
                [(Mirror::LeftRight, "X"), (Mirror::TopBottom, "Y"), (Mirror::Both, "XY")]
            {
                let paint = |p: &Painter, r: Rect, c: Color32| {
                    p.text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(11.0), c);
                };
                if choice(ui, s.mirror == axis, paint).clicked() {
                    s.mirror = axis;
                }
            }
        }
        Affect::Kaleidoscope => count(ui, &mut s.folds, 2, 12),
        Affect::Echo => count(ui, &mut s.echoes, 1, 6),
        Affect::Displace => drop(slider(ui, 60.0, &mut s.bend, share)),
        Affect::Glitch => drop(slider(ui, 60.0, &mut s.glitch, share)),
        Affect::Gradient => drop(slider(ui, 60.0, &mut s.fade, share)),
        Affect::Switcher => drop(slider(ui, 60.0, &mut s.drift, share)),
        Affect::Sound => drop(slider(ui, 60.0, &mut s.sound, share)),
    }
}

fn bars_menu(app: &mut App, ui: &mut Ui) {
    let name = |bars: u32| match bars {
        0 => "To the end".to_owned(),
        1 => "1 bar".to_owned(),
        n => format!("{n} bars"),
    };
    label(ui, "Loop");
    let text = format!("{} \u{23f7}", name(app.music.bars));
    let button = link(ui, &text).on_hover_text(format!("{:.2} s", app.length));
    Popup::menu(&button).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for bars in [1, 2, 4, 8, 16, 32, 64, 0] {
            let on = Some(app.music.bars == bars);
            if item(ui, icons::steps, &name(bars), "", on).clicked() {
                app.set_bars(bars);
            }
        }
    });
}

fn music_options(app: &mut App, ui: &mut Ui) {
    if app.music.is_reading() {
        title(ui, "Listening to the track\u{2026}");
        return;
    }
    let Some(excerpt) = app.drawing.excerpt.clone() else {
        return;
    };
    let track = &excerpt.track;
    let mut name: String = track.name.chars().take(22).collect();
    if name.len() < track.name.len() {
        name.push('\u{2026}');
    }
    title(ui, &name);
    let (r, hit) = ui.allocate_exact_size(vec2(OUTLINE as f32, 20.0), Sense::click_and_drag());
    let hit = hit.on_hover_text("Where the loop begins. Shift ignores the kicks.");
    let long = track.seconds();
    let x = |s: f32| r.left() + r.width() * (s / long).clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(r, 2.0, skin().field);
    let window = Rect::from_x_y_ranges(x(excerpt.from)..=x(excerpt.from + app.length), r.y_range());
    p.rect_filled(window, 2.0, skin().hover);
    for (i, v) in app.music.outline.iter().enumerate() {
        let half = 0.5 + v * 8.5;
        let at = r.left() + i as f32 + 0.5;
        let ink = if window.x_range().contains(at) { skin().text } else { skin().faint };
        p.vline(at, r.center().y - half..=r.center().y + half, Stroke::new(1.0, ink));
    }
    if let Some(film) = &app.film {
        p.vline(x(excerpt.from + film.now), r.y_range(), Stroke::new(1.5, skin().alert));
    }
    if hit.is_pointer_button_down_on()
        && let Some(at) = hit.interact_pointer_pos()
    {
        let share = ((at.x - r.left()) / r.width()).clamp(0.0, 1.0);
        let free = ui.input(|i| i.modifiers.shift);
        let from = (share * long).min((long - 1.0).max(0.0));
        app.start_at(if free { from } else { track.snap(from) });
    }
    let mut tempo = app.music.tempo;
    let dial = DragValue::new(&mut tempo).range(40.0..=240.0).speed(0.05).suffix(" bpm");
    if ui.add(dial.max_decimals(2)).on_hover_text("Drag or type to correct it").changed() {
        app.set_tempo(tempo);
    }
    label(ui, "Volume");
    slider(ui, 60.0, &mut app.music.volume, 0.0..=1.0);
    if let Some(problem) = app.music.problem() {
        ui.add(Label::new(RichText::new(problem).size(11.5).color(skin().alert)).truncate());
    }
}

fn input_options(app: &mut App, ui: &mut Ui) {
    let name = app.input.clone().unwrap_or_else(|| "Default input".into());
    let button = ui.add(
        Label::new(RichText::new(format!("{name} \u{23f7}")).size(11.5).color(skin().text))
            .selectable(false)
            .sense(Sense::click()),
    );
    if button.clicked() {
        app.inputs = crate::ear::inputs();
    }
    Popup::menu(&button).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let named = app.inputs.iter().cloned().map(Some);
        let choices: Vec<Option<String>> = std::iter::once(None).chain(named).collect();
        for choice in choices {
            let text = choice.as_deref().unwrap_or("Default input");
            if item(ui, icons::mic, text, "", Some(app.input == choice)).clicked() {
                app.input = choice;
                // Reopened with the new choice in the next frame.
                app.ear = None;
            }
        }
    });
    if let Some(Err(problem)) = &app.ear {
        ui.add(Label::new(RichText::new(problem).size(11.5).color(skin().alert)).truncate());
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(70.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 2.0, skin().groove);
    let full = r.with_max_x(r.left() + r.width() * app.level());
    ui.painter().rect_filled(full, 2.0, PRESSED);
    let mut stops = app.gain.log2();
    slider(ui, 60.0, &mut stops, -4.0..=6.0);
    app.gain = stops.exp2();
    label(ui, "Gain");
}

fn title(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(11.5).color(skin().text).strong()).extend());
}

pub fn label(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(11.5).color(skin().text)).extend());
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, ui.available_height()), Sense::hover());
    let dots = Shape::dotted_line(
        &[r.center_top() + vec2(0.0, 5.0), r.center_bottom() - vec2(0.0, 5.0)],
        skin().edge,
        3.0,
        0.6,
    );
    ui.painter().extend(dots);
}

/// An icon over its name, with an arrow when it opens a menu.
fn button(ui: &mut Ui, name: &str, menu: bool, icon: impl Fn(&Painter, Rect, Color32)) -> Response {
    let text = ui.painter().layout_no_wrap(name.into(), FontId::proportional(12.0), skin().text);
    let size = vec2(text.size().x.max(34.0) + 12.0, ROW - 6.0);
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    if response.is_pointer_button_down_on()
        || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response))
    {
        ui.painter().rect_filled(r, 4.0, (skin().veil)(40));
    } else if response.hovered() {
        ui.painter().rect_filled(r, 4.0, (skin().veil)(14));
    }
    let middle = pos2(r.center().x, r.top() + 18.0);
    icon(ui.painter(), Rect::from_center_size(middle, Vec2::splat(24.0)), skin().text);
    if menu {
        let tip = middle + vec2(19.0, 9.0);
        ui.painter().add(Shape::convex_polygon(
            vec![tip + vec2(-3.0, -4.0), tip + vec2(3.0, -4.0), tip],
            skin().text,
            Stroke::NONE,
        ));
    }
    let at = pos2(r.center().x - text.size().x / 2.0, r.bottom() - text.size().y - 3.0);
    ui.painter().galley(at, text, skin().text);
    response
}

/// A control in place of an icon, over its name.
fn field(ui: &mut Ui, name: &str, width: f32, inner: f32, control: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(width, ROW - 6.0), Sense::hover());
    let place = Rect::from_center_size(pos2(r.center().x, r.top() + 18.0), vec2(inner, 24.0));
    let layout = Layout::left_to_right(Align::Center);
    // A child, not a scope: a scope would move the row's cursor back inside.
    control(&mut ui.new_child(UiBuilder::new().max_rect(place).layout(layout).id_salt(name)));
    let at = pos2(r.center().x, r.bottom() - 3.0);
    ui.painter().text(at, Align2::CENTER_BOTTOM, name, FontId::proportional(12.0), skin().text);
}

fn stepper(ui: &mut Ui, value: &mut f32) {
    ui.spacing_mut().item_spacing.x = 3.0;
    let (r, drag) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::drag());
    *value += drag.drag_delta().x * 0.1;
    ui.painter().rect(
        r,
        0.0,
        skin().field,
        Stroke::new(1.0, skin().edge),
        eframe::egui::StrokeKind::Inside,
    );
    let right = r.right_center() - vec2(5.0, 0.0);
    let number = format!("{:.0}", value.round());
    ui.painter().text(right, Align2::RIGHT_CENTER, number, FontId::proportional(13.0), skin().text);

    let (r, click) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::click());
    ui.painter().rect(
        r,
        6.0,
        skin().button,
        Stroke::new(1.0, skin().edge),
        eframe::egui::StrokeKind::Inside,
    );
    for up in [-1.0, 1.0] {
        let c = r.center() + vec2(0.0, up * 5.0);
        let arrow =
            vec![c + vec2(-3.0, -up * 1.5), c + vec2(3.0, -up * 1.5), c + vec2(0.0, up * 2.5)];
        ui.painter().add(Shape::convex_polygon(arrow, skin().text, Stroke::NONE));
    }
    if click.clicked()
        && let Some(p) = click.interact_pointer_pos()
    {
        *value = value.round() + if p.y < r.center().y { 1.0 } else { -1.0 };
    }
    *value = value.clamp(1.0, 60.0);
}

/// Unlike the stock slider, it never takes the keyboard from the shortcuts.
pub fn slider(
    ui: &mut Ui,
    width: f32,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let track = r.x_range().shrink(6.0);
    let (low, high) = (*range.start(), *range.end());
    // The other button opens a menu, and moves nothing.
    let menu = ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_released());
    if let Some(p) = response.interact_pointer_pos().filter(|_| !menu) {
        let t = ((p.x - track.min) / track.span()).clamp(0.0, 1.0);
        *value = low + (high - low) * t;
    }
    let rail = Rect::from_x_y_ranges(track, r.center().y - 1.5..=r.center().y + 1.5);
    ui.painter().rect(
        rail,
        1.5,
        skin().groove,
        Stroke::new(0.5, skin().edge),
        eframe::egui::StrokeKind::Outside,
    );
    let x = track.min + track.span() * ((*value - low) / (high - low)).clamp(0.0, 1.0);
    let knob = if response.dragged() { skin().held } else { skin().handle };
    ui.painter().circle(pos2(x, r.center().y), 6.0, knob, Stroke::new(1.0, skin().edge));
    response
}

/// A slider over whole numbers that shows its value.
fn count(ui: &mut Ui, value: &mut u32, low: u32, high: u32) {
    let mut exact = *value as f32;
    slider(ui, 60.0, &mut exact, low as f32..=high as f32);
    *value = exact.round() as u32;
    label(ui, &value.to_string());
}

/// One of a few small exclusive buttons in the strip.
fn choice(ui: &mut Ui, on: bool, icon: impl Fn(&Painter, Rect, Color32)) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::click());
    let (fill, ink) = if on { (PRESSED, Color32::WHITE) } else { (skin().button, skin().text) };
    ui.painter().rect(
        r,
        2.0,
        fill,
        Stroke::new(1.0, skin().edge),
        eframe::egui::StrokeKind::Inside,
    );
    icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(16.0)), ink);
    response
}

pub fn menu_frame() -> Frame {
    Frame::new().fill(skin().menu).stroke(Stroke::new(1.0, skin().edge)).shadow(
        eframe::egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(70),
        },
    )
}

/// A line of a menu. `on` is `None` when there is nothing to be on or off.
pub fn item(ui: &mut Ui, icon: Icon, name: &str, key: &str, on: Option<bool>) -> Response {
    let font = FontId::proportional(12.5);
    let text = ui.painter().layout_no_wrap(name.into(), font.clone(), skin().text);
    // A key on the right, or a few words, which make for a denser list.
    let words = key.len() > 1;
    let small = FontId::proportional(if words { 11.0 } else { 12.5 });
    let hint = ui.painter().layout_no_wrap(key.into(), small, skin().faint);
    let least = if words { 290.0 } else { 190.0 };
    let wide = text.size().x + hint.size().x + 84.0;
    let size = vec2(wide.max(least), if words { 27.0 } else { 32.0 });
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    let lit = response.hovered();
    let (ink, faint) =
        if lit { (Color32::WHITE, Color32::WHITE) } else { (skin().text, skin().faint) };
    if lit {
        ui.painter().rect_filled(r, 0.0, PRESSED);
    }
    let middle = r.center().y;
    let dot = pos2(r.left() + 13.0, middle);
    if let Some(on) = on {
        ui.painter().circle_stroke(dot, 3.0, Stroke::new(1.0, faint));
        if on {
            ui.painter().circle_filled(dot, 3.0, ink);
        }
    }
    let place = Rect::from_center_size(
        pos2(r.left() + 36.0, middle),
        Vec2::splat(if words { 19.0 } else { 24.0 }),
    );
    icon(ui.painter(), place, ink);
    ui.painter().text(pos2(r.left() + 56.0, middle), Align2::LEFT_CENTER, name, font.clone(), ink);
    let at = pos2(r.right() - 12.0 - hint.size().x, middle - hint.size().y / 2.0);
    ui.painter().galley_with_override_text_color(at, hint, faint);
    response
}

fn gradient(r: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    let corners: [(Pos2, Color32); 4] = [
        (r.left_top(), skin().top),
        (r.right_top(), skin().top),
        (r.right_bottom(), skin().bottom),
        (r.left_bottom(), skin().bottom),
    ];
    for (at, colour) in corners {
        mesh.colored_vertex(at, colour);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}
