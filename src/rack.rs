//! The rack: where a patch is built, module by module and cable by cable.
//!
//! It slides over the bottom of the sheet, so that one can draw and patch at
//! the same time.

use std::collections::HashMap;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Label, Layout, Painter,
    Popup, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, Vec2, pos2, vec2,
};
use nigredo::geometry::{Station, pt};
use nigredo::patch::{self, Family, Group, Input, Kind, Module, PRESETS, Patch, Preset, Signal};
use nigredo::timeline::Turned;
use nigredo::track::Excerpt;
use nigredo::{Clock, Scene, Settings};

use crate::icons::{self, Icon};
use crate::theme::{PRESSED, SCREEN, skin};
use crate::toolbar::{item, menu_frame};

/// How the presets are laid out in their menu.
const COLUMNS: [&[Family]; 5] = [
    &[Family::Ink, Family::Type],
    &[Family::Growth, Family::Noise],
    &[Family::Symmetry],
    &[Family::Motion],
    &[Family::Music, Family::Rave],
];

const HEAD: f32 = 34.0;
/// The height of the row of the patches.
const TABS: f32 = 30.0;
/// The height of a module.
const PANEL: f32 = 236.0;
const RAIL: f32 = 9.0;
const KNOB: f32 = 50.0;
const FADER: f32 = 21.0;
const PORT: f32 = 46.0;
/// How close to a jack a cable is caught.
const REACH: f32 = 17.0;

const GESTURE: Color32 = Color32::from_rgb(222, 170, 48);
const INK: Color32 = Color32::from_rgb(206, 78, 66);
/// Controls are many: each source has its own colour of cable.
const CONTROLS: [Color32; 5] = [
    Color32::from_rgb(62, 142, 204),
    Color32::from_rgb(60, 164, 126),
    Color32::from_rgb(150, 108, 200),
    Color32::from_rgb(46, 172, 184),
    Color32::from_rgb(204, 110, 168),
];

pub fn icon(kind: Kind) -> Icon {
    match kind {
        Kind::Hand => icons::hand,
        Kind::Shape => icons::shape,
        Kind::Speed => icons::speed,
        Kind::Ink => icons::ink,
        Kind::Blot => icons::blot,
        Kind::Shard => icons::shard,
        Kind::Type => icons::letters,
        Kind::Web => icons::web,
        Kind::Roots => icons::roots,
        Kind::Bristle => icons::bristle,
        Kind::Mic => icons::mic,
        Kind::Brush => icons::brush,
        Kind::Line => icons::straight,
        Kind::Rectangle => icons::rectangle,
        Kind::Ellipse => icons::ellipse,
        Kind::Fill => icons::bucket,
        Kind::Mirror => icons::mirror,
        Kind::Kaleidoscope => icons::kaleidoscope,
        Kind::Echo => icons::echo,
        Kind::Displace => icons::displace,
        Kind::Glitch => icons::glitch,
        Kind::Gradient => icons::gradient,
        Kind::Switcher => icons::switcher,
        Kind::Colour => icons::colour,
        Kind::Move => icons::shift,
        Kind::Vca => icons::vca,
        Kind::Mixer => icons::mixer,
        Kind::Lfo => icons::curved,
        Kind::Sequencer => icons::steps,
        Kind::Chance => icons::die,
        Kind::Terrain => icons::terrain,
        Kind::Envelope => icons::envelope,
        Kind::Sound => icons::sound,
        Kind::Track => icons::note,
        Kind::Combine => icons::combine,
        Kind::Sheet => icons::sheet,
    }
}

/// The end of a cable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Jack {
    Out(u32, u8),
    In(u32, Input),
}

/// A cable in the hand: where it is still plugged, and how far it was turned.
#[derive(Clone, Copy)]
struct Pull {
    from: Jack,
    amount: f32,
}

/// What the screens and the lights show: the hand as it is now.
pub struct Live {
    pub now: Station,
    /// The moment of the film.
    pub clock: Clock,
    pub runs: bool,
    /// What follows the patch.
    pub follows: Follows,
    pub seed: u64,
    /// The music, if there is any.
    pub excerpt: Option<Excerpt>,
    /// The knobs that the arrangement turns.
    pub turned: Vec<Turned>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Follows {
    Nothing,
    /// The last mark.
    Last,
    /// The one that was picked on the sheet.
    Picked,
    /// All those that the patch has made.
    All(usize),
}

/// What the row of the patches shows.
pub struct Tabs {
    /// Their names, and how many marks each has made.
    pub list: Vec<(String, usize)>,
    pub at: usize,
    pub all: bool,
    /// The next click on the sheet picks a mark.
    pub picking: bool,
    /// Undo brings a patch back.
    pub restores: bool,
}

pub enum Wish {
    Choose(usize),
    Add(Patch, Option<&'static Preset>),
    Rename(usize, String),
    Remove(usize),
    Restore,
    All(bool),
    Pick,
}

#[derive(Default)]
pub struct Answer {
    pub wish: Option<Wish>,
    pub close: bool,
    pub note: Option<String>,
    /// The preset that was just chosen.
    pub preset: Option<&'static Preset>,
}

pub struct Rack {
    pub height: f32,
    jacks: HashMap<Jack, Pos2>,
    panels: Vec<(u32, Rect)>,
    pull: Option<Pull>,
    /// The module being moved along the rail.
    moving: Option<u32>,
    /// The patch at rest, and the ones before it.
    trace: Trace,
    /// Those of the other patches, by their numbers.
    traces: HashMap<u32, Trace>,
    /// The number of the patch that is shown.
    on: u32,
    /// The patch whose name is being typed, and that name.
    renaming: Option<(usize, String)>,
}

#[derive(Default)]
struct Trace {
    settled: Patch,
    history: Vec<Patch>,
}

impl Default for Rack {
    fn default() -> Self {
        Self {
            height: 362.0,
            jacks: HashMap::new(),
            panels: Vec::new(),
            pull: None,
            moving: None,
            trace: Trace::default(),
            traces: HashMap::new(),
            on: 0,
            renaming: None,
        }
    }
}

impl Rack {
    /// Turns to a patch. Each has its own history, and undoing never goes behind
    /// its beginning.
    pub fn start(&mut self, id: u32, patch: &Patch) {
        if id != self.on {
            let next = self.traces.remove(&id).unwrap_or_default();
            let last = std::mem::replace(&mut self.trace, next);
            self.traces.insert(std::mem::replace(&mut self.on, id), last);
        }
        if self.trace.settled != *patch {
            self.trace = Trace { settled: patch.clone(), history: Vec::new() };
        }
        self.pull = None;
        self.moving = None;
    }

    /// Other patches took the place of these.
    pub fn forget(&mut self) {
        self.trace = Trace::default();
        self.traces.clear();
    }

    /// Whether the keyboard belongs to it.
    pub fn types(&self) -> bool {
        self.renaming.is_some()
    }

    pub fn undo(&mut self, patch: &mut Patch) {
        if let Some(before) = self.trace.history.pop() {
            *patch = before;
            self.trace.settled = patch.clone();
        }
    }

    pub fn area(&self, canvas: Rect) -> Rect {
        let height = self.height.min(canvas.height() - 120.0);
        canvas.with_min_y(canvas.bottom() - height)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        patch: &mut Patch,
        tabs: &Tabs,
        live: &Live,
        toolbar: &Settings,
    ) -> Answer {
        let area = self.area(canvas);
        ui.painter().rect_filled(area, 0.0, skin().table);
        // Nothing drawn below may be reached through the rack.
        ui.interact(area, Id::unique("rack ground"), Sense::click_and_drag());
        let edge = Rect::from_x_y_ranges(area.x_range(), area.top() - 3.0..=area.top() + 4.0);
        let edge = ui.interact(edge, Id::unique("rack edge"), Sense::drag());
        if edge.hovered() || edge.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        self.height = (self.height - edge.drag_delta().y).clamp(TABS + HEAD + 90.0, 2000.0);

        let mut answer = Answer::default();
        let (top, rest) = area.split_top_bottom_at_y(area.top() + TABS);
        let (head, body) = rest.split_top_bottom_at_y(rest.top() + HEAD);
        self.tabs(ui, top, patch, tabs, toolbar, &mut answer);
        self.head(ui, head, patch, (toolbar, tabs), live.follows, &mut answer);
        self.jacks.clear();
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("rack"));
        child.set_clip_rect(body);
        ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            self.rails(ui, patch, live);
            self.cables(ui, patch, live);
        });
        if !ui.input(|i| i.pointer.any_down()) {
            self.moving = None;
            if *patch != self.trace.settled {
                let before = std::mem::replace(&mut self.trace.settled, patch.clone());
                self.trace.history.push(before);
            }
        }
        // The lights blink.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        answer
    }

    /// The row of the patches.
    fn tabs(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        patch: &Patch,
        tabs: &Tabs,
        toolbar: &Settings,
        answer: &mut Answer,
    ) {
        ui.painter().rect_filled(area, 0.0, skin().tabs);
        let row = area.shrink2(vec2(12.0, 0.0));
        let layout = Layout::right_to_left(Align::Center);
        let place = UiBuilder::new().max_rect(row).layout(layout).id_salt("rack side");
        let mut side = ui.new_child(place);
        side.spacing_mut().item_spacing.x = 0.0;
        let pick = choice(&mut side, "Pick a mark", tabs.picking);
        let hint = "Click a mark on the sheet to work on its patch. Alt click does it at any time.";
        if pick.on_hover_text(hint).clicked() {
            answer.wish = Some(Wish::Pick);
        }
        side.add_space(14.0);
        for (all, name, hint) in [
            (true, "all its marks", "Knobs and cables change all the marks of this patch"),
            (false, "one mark", "Knobs and cables change the last mark, or the one you picked"),
        ] {
            if choice(&mut side, name, tabs.all == all).on_hover_text(hint).clicked() {
                answer.wish = Some(Wish::All(all));
            }
        }
        side.add_space(6.0);
        let grey = skin().dim;
        side.label(RichText::new("Knobs change").size(11.5).color(grey));
        let edge = side.min_rect().left() - 12.0;

        let layout = Layout::left_to_right(Align::Center);
        let left = row.with_max_x(edge);
        let mut left = ui.new_child(UiBuilder::new().max_rect(left).layout(layout));
        ScrollArea::horizontal().id_salt("rack tabs").auto_shrink(false).show(&mut left, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, (name, count)) in tabs.list.iter().enumerate() {
                self.tab(ui, i, name, *count, tabs, answer);
            }
            let add = key(ui, "+");
            let add = add.on_hover_text("Another patch, beside this one");
            Popup::menu(&add).frame(menu_frame()).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if item(ui, icons::copy, "Copy of this one", "", None).clicked() {
                    answer.wish = Some(Wish::Add(patch.clone(), None));
                }
                if item(ui, icons::shape, "From the toolbar", "", None).clicked() {
                    answer.wish = Some(Wish::Add(Patch::from_settings(toolbar), None));
                }
                if let Some(preset) = presets_menu(ui, area.top() - 80.0) {
                    answer.wish = Some(Wish::Add((preset.make)(), Some(preset)));
                }
            });
        });
    }

    fn tab(
        &mut self,
        ui: &mut Ui,
        i: usize,
        name: &str,
        count: usize,
        tabs: &Tabs,
        answer: &mut Answer,
    ) {
        let active = i == tabs.at;
        if let Some((which, text)) = &mut self.renaming
            && *which == i
        {
            let edit = TextEdit::singleline(text).font(FontId::proportional(12.5));
            let edit = ui.add_sized(vec2(130.0, 21.0), edit);
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                self.renaming = None;
            } else if edit.lost_focus() {
                answer.wish = Some(Wish::Rename(i, text.clone()));
                self.renaming = None;
            } else {
                edit.request_focus();
            }
            return;
        }
        let ink = if active { skin().text } else { skin().words };
        let mut short: String = name.chars().take(24).collect();
        if short.len() < name.len() {
            short.push('\u{2026}');
        }
        let text = ui.painter().layout_no_wrap(short, FontId::proportional(12.5), ink);
        let marks = if count == 0 { String::new() } else { count.to_string() };
        let faint = if active { skin().faint } else { skin().dim };
        let marks = ui.painter().layout_no_wrap(marks, FontId::proportional(10.5), faint);
        // Room for the cross, whether or not it is seen.
        let closes = tabs.list.len() > 1;
        let end = if closes { 22.0 } else { 10.0 };
        let gap = if count == 0 { 0.0 } else { marks.size().x + 7.0 };
        let size = vec2(11.0 + text.size().x + gap + end, TABS - 5.0);
        let (r, hit) = ui.allocate_exact_size(size, Sense::click());
        let r = r.translate(vec2(0.0, 2.5));
        let fill = match (active, hit.hovered()) {
            (true, _) => skin().plate,
            (false, true) => skin().tab_hover,
            (false, false) => skin().tab,
        };
        let round = CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
        ui.painter().rect_filled(r, round, fill);
        let at = pos2(r.left() + 11.0, r.center().y - text.size().y / 2.0);
        let after = at.x + text.size().x + 7.0;
        ui.painter().galley(at, text, ink);
        ui.painter().galley(pos2(after, r.center().y - marks.size().y / 2.0), marks, faint);
        let cross = Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(17.0, 17.0));
        let shut = ui.interact(cross, hit.id.with("cross"), Sense::click());
        if closes && (active || hit.hovered() || shut.hovered()) {
            icons::clear(ui.painter(), cross.shrink(if shut.hovered() { 2.5 } else { 4.0 }), ink);
        }
        let hint = format!("{name}. Double click to rename it. Cmd/Ctrl {}", i + 1);
        if closes && shut.on_hover_text("Remove. Its marks stay as they are.").clicked() {
            answer.wish = Some(Wish::Remove(i));
        } else if hit.double_clicked() {
            self.renaming = Some((i, name.to_owned()));
        } else if hit.on_hover_text(hint).clicked() {
            answer.wish = Some(Wish::Choose(i));
        }
    }

    fn head(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        patch: &mut Patch,
        (toolbar, tabs): (&Settings, &Tabs),
        follows: Follows,
        answer: &mut Answer,
    ) {
        ui.painter().rect_filled(area, 0.0, skin().head);
        let layout = Layout::left_to_right(Align::Center);
        let place = UiBuilder::new().max_rect(area.shrink2(vec2(12.0, 0.0))).layout(layout);
        let ui = &mut ui.new_child(place.id_salt("rack head"));
        ui.spacing_mut().item_spacing.x = 6.0;
        let add = key(ui, "+ Module");
        Popup::menu(&add).frame(menu_frame()).show(|ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (group, title) in [
                    (Group::Create, "Create"),
                    (Group::Affect, "Affect"),
                    (Group::Control, "Control"),
                ] {
                    ui.vertical(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(290.0, 24.0), Sense::hover());
                        let font = FontId::proportional(11.5);
                        let at = r.left_center() + vec2(12.0, 0.0);
                        ui.painter().text(at, Align2::LEFT_CENTER, title, font, skin().faint);
                        for kind in Kind::ALL.into_iter().filter(|k| k.spec().group == group) {
                            let spec = kind.spec();
                            if item(ui, icon(kind), spec.name, spec.about, None).clicked() {
                                patch.insert(kind);
                            }
                        }
                    });
                }
            });
        });
        let presets = key(ui, "Presets");
        Popup::menu(&presets).frame(menu_frame()).show(|ui| {
            if let Some(preset) = presets_menu(ui, area.top() - TABS - 14.0) {
                *patch = (preset.make)();
                answer.preset = Some(preset);
            }
        });
        if key(ui, "From toolbar").on_hover_text("The tool and affects of the toolbar").clicked() {
            *patch = Patch::from_settings(toolbar);
        }
        let undoes = tabs.restores || !self.trace.history.is_empty();
        let undo = ui.add_enabled_ui(undoes, |ui| key(ui, "Undo")).inner;
        if undo.on_hover_text("Cmd/Ctrl Z").clicked() {
            if tabs.restores {
                answer.wish = Some(Wish::Restore);
            } else {
                self.undo(patch);
            }
        }
        ui.add_space(10.0);
        if key(ui, "Open…").clicked() {
            answer.note = open(patch);
        }
        if key(ui, "Save…").clicked() {
            answer.note = save(patch);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if key(ui, "Close").on_hover_text("Space").clicked() {
                answer.close = true;
            }
            let hint = match follows {
                _ if patch.cables.is_empty() => "Drag from jack to jack to plug a cable.".into(),
                Follows::Last => "Your last mark follows the patch.".into(),
                Follows::Picked => "The mark that you picked follows the patch.".into(),
                Follows::All(0) | Follows::Nothing => {
                    "Draw something: it will follow the patch.".to_owned()
                }
                Follows::All(1) => "Its mark follows the patch.".into(),
                Follows::All(n) => format!("Its {n} marks follow the patch."),
            };
            let hint = RichText::new(hint).size(11.5).color(skin().dim);
            ui.add(Label::new(hint).truncate());
        });
    }

    fn rails(&mut self, ui: &mut Ui, patch: &mut Patch, live: &Live) {
        let left = ui.max_rect().left();
        let right = ui.max_rect().right();
        let mut corner = pos2(left + 10.0, ui.cursor().top() + RAIL);
        let mut places = Vec::new();
        for m in &patch.modules {
            let size = vec2(width(ui, m.kind), PANEL);
            if corner.x + size.x > right - 14.0 && corner.x > left + 10.0 {
                corner = pos2(left + 10.0, corner.y + PANEL + RAIL * 2.0);
            }
            places.push((m.id, Rect::from_min_size(corner, size)));
            corner.x += size.x + 3.0;
        }
        // Room for the cables that hang from the last row.
        let bottom = corner.y + PANEL + RAIL + 34.0;
        ui.allocate_rect(
            Rect::from_min_max(pos2(left, ui.cursor().top()), pos2(right - 12.0, bottom)),
            Sense::hover(),
        );
        // The rails, with their screw holes.
        let mut tops: Vec<f32> = places.iter().map(|p| p.1.top()).collect();
        tops.dedup();
        for top in tops {
            for y in [top - RAIL / 2.0, top + PANEL + RAIL / 2.0] {
                let bar = Rect::from_x_y_ranges(left..=right, y - RAIL / 2.0..=y + RAIL / 2.0);
                ui.painter().rect_filled(bar, 0.0, skin().rail);
                let holes =
                    (0..((right - left) / 16.0) as u32).map(|i| left + 8.0 + i as f32 * 16.0);
                for x in holes {
                    ui.painter().circle_filled(pos2(x, y), 1.8, skin().hole);
                }
            }
        }
        self.panels.clone_from(&places);
        let mut gone = None;
        for (id, place) in &places {
            if self.panel(ui, patch, *id, *place, live) {
                gone = Some(*id);
            }
        }
        if let Some(id) = gone {
            patch.remove(id);
        }
        self.reorder(ui, patch);
    }

    /// Moves a module along the rail while its title is dragged.
    fn reorder(&self, ui: &Ui, patch: &mut Patch) {
        let (Some(id), Some(pointer)) = (self.moving, ui.input(|i| i.pointer.latest_pos())) else {
            return;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let at = |id: u32| self.panels.iter().position(|p| p.0 == id);
        let over = self.panels.iter().find(|p| p.1.contains(pointer));
        let (Some(from), Some(&(other, place))) = (at(id), over) else {
            return;
        };
        let Some(to) = at(other) else { return };
        // Past the middle only, or modules of unequal widths would dance.
        let past =
            if from < to { pointer.x > place.center().x } else { pointer.x < place.center().x };
        if from != to && past {
            let module = patch.modules.remove(from);
            patch.modules.insert(to, module);
        }
    }

    /// Draws a module and returns whether it is to be taken out.
    fn panel(&mut self, ui: &mut Ui, patch: &mut Patch, id: u32, r: Rect, live: &Live) -> bool {
        let Some(module) = patch.module(id).cloned() else {
            return false;
        };
        let spec = module.kind.spec();
        let hovered = ui.rect_contains_pointer(r);
        let lifted = self.moving == Some(id);
        let plate = if lifted { skin().lifted } else { skin().plate };
        let edge = Stroke::new(1.0, skin().edge);
        ui.painter().rect(r, 2.0, plate, edge, StrokeKind::Inside);
        let accent = match spec.group {
            Group::Control => CONTROLS[0],
            Group::Create => INK,
            Group::Affect => Color32::from_rgb(226, 130, 100),
            Group::Ends => GESTURE,
        };
        ui.painter().rect_filled(r.with_max_y(r.top() + 3.0), 0.0, accent);

        let title = r.with_max_y(r.top() + 26.0);
        let grip = ui.interact(title, ident(id, "title", 0), Sense::click_and_drag());
        if grip.drag_started() {
            self.moving = Some(id);
        }
        grip.on_hover_text(spec.about);
        let middle = title.center() + vec2(0.0, 2.0);
        let ink = if module.off { skin().faint } else { skin().text };
        let font = FontId::proportional(12.5);
        ui.painter().text(middle, Align2::CENTER_CENTER, spec.name, font, ink);
        let mut gone = false;
        if spec.group != Group::Ends {
            // The light is the switch.
            let light = pos2(r.left() + 12.0, middle.y);
            let hit = Rect::from_center_size(light, Vec2::splat(18.0));
            let power = ui.interact(hit, ident(id, "power", 0), Sense::click());
            let lit = if module.off { skin().off } else { accent };
            ui.painter().circle(light, 4.0, lit, Stroke::new(1.0, Color32::from_gray(90)));
            if power.on_hover_text("On or off").clicked()
                && let Some(m) = patch.module_mut(id)
            {
                m.off = !m.off;
            }
            if hovered && self.pull.is_none() {
                let cross = pos2(r.right() - 11.0, middle.y);
                let hit = Rect::from_center_size(cross, Vec2::splat(18.0));
                let out = ui.interact(hit, ident(id, "remove", 0), Sense::click());
                let ink = if out.hovered() { INK } else { skin().faint };
                icons::clear(ui.painter(), Rect::from_center_size(cross, Vec2::splat(11.0)), ink);
                gone = out.on_hover_text("Take out").clicked();
            }
        }

        let screen = Rect::from_min_max(
            pos2(r.left() + 8.0, r.top() + 29.0),
            pos2(r.right() - 8.0, r.top() + 71.0),
        );
        display(ui.painter(), patch, &module, screen, live);

        for (i, switch) in spec.switches.iter().enumerate() {
            let y = r.top() + 85.0 + i as f32 * 19.0;
            let place = Rect::from_center_size(pos2(r.center().x, y), vec2(74.0, 16.0));
            let hit = ui.interact(place, ident(id, "switch", i), Sense::click());
            let now = usize::from(module.switches[i]);
            let fill = if hit.hovered() { skin().hover } else { skin().button };
            ui.painter().rect(place, 8.0, fill, edge, StrokeKind::Inside);
            let font = FontId::proportional(11.0);
            let text = switch.options[now];
            ui.painter().text(place.center(), Align2::CENTER_CENTER, text, font, skin().text);
            let all = switch.options.join(", ");
            if hit.on_hover_text(all).clicked()
                && let Some(m) = patch.module_mut(id)
            {
                m.switches[i] = ((now + 1) % switch.options.len()) as u8;
            }
        }

        let row: f32 = spec.knobs.iter().enumerate().map(|(i, _)| cell(module.kind, i)).sum();
        let mut x = r.center().x - row / 2.0;
        for i in 0..spec.knobs.len() {
            let wide = cell(module.kind, i);
            let place = Rect::from_min_size(pos2(x, r.top() + 118.0), vec2(wide, 74.0));
            if wide == FADER {
                fader(ui, patch, id, i, place);
            } else {
                self.knob(ui, patch, id, i, place, live);
            }
            x += wide;
        }

        // What comes in on the left, what goes out on the right.
        let y = r.bottom() - 17.0;
        for (i, port) in spec.inputs.iter().enumerate() {
            let at = pos2(r.left() + PORT * (i as f32 + 0.5) + 2.0, y);
            self.port(ui, patch, Jack::In(id, Input::Port(i as u8)), port.name, at);
        }
        let outs = spec.outputs.len();
        for (i, port) in spec.outputs.iter().enumerate() {
            let at = pos2(r.right() - PORT * ((outs - i) as f32 - 0.5) - 2.0, y);
            self.port(ui, patch, Jack::Out(id, i as u8), port.name, at);
            if port.signal == Signal::Control {
                let value = read(patch, (id, i as u8), &[live.now], live)[0];
                let glow = accent.gamma_multiply(0.15 + 0.85 * value.abs().min(1.0));
                ui.painter().circle_filled(at + vec2(14.0, -13.0), 2.6, glow);
            }
        }
        gone
    }

    fn port(&mut self, ui: &mut Ui, patch: &mut Patch, jack: Jack, name: &str, at: Pos2) {
        let font = FontId::proportional(10.5);
        ui.painter().text(at - vec2(0.0, 17.0), Align2::CENTER_CENTER, name, font, skin().text);
        self.jack(ui, patch, jack, at, 8.0);
    }

    fn jack(&mut self, ui: &mut Ui, patch: &mut Patch, jack: Jack, at: Pos2, size: f32) {
        self.jacks.insert(jack, at);
        let colour = colour_of(patch, jack);
        let hit = Rect::from_center_size(at, Vec2::splat(size * 2.0 + 6.0));
        let hit = ui.interact(hit, Id::unique(("jack", jack)), Sense::click_and_drag());
        let wanted =
            self.pull.is_some_and(|p| ends(p.from, jack).is_some_and(|(f, t)| patch.accepts(f, t)));
        let painter = ui.painter();
        if wanted {
            painter.circle_filled(at, size + 5.0, colour.gamma_multiply(0.45));
        }
        painter.circle(at, size, Color32::from_gray(200), Stroke::new(2.0, colour));
        painter.circle_filled(at, size * 0.52, Color32::from_gray(28));
        if hit.hovered() && self.pull.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if hit.drag_started() {
            // A plugged input gives its cable back, still held at its other end.
            let taken = match jack {
                Jack::In(id, input) => patch.unplug((id, input)),
                Jack::Out(..) => None,
            };
            self.pull = Some(match taken {
                Some(c) => Pull { from: Jack::Out(c.from.0, c.from.1), amount: c.amount },
                None => Pull { from: jack, amount: 0.2 },
            });
        }
        if hit.double_clicked()
            && let Jack::In(id, input) = jack
        {
            patch.unplug((id, input));
        }
    }

    fn knob(&mut self, ui: &mut Ui, patch: &mut Patch, id: u32, i: usize, r: Rect, live: &Live) {
        let Some(module) = patch.module(id) else {
            return;
        };
        let knob = &module.kind.spec().knobs[i];
        let position = module.knobs[i];
        let input = (id, Input::Knob(i as u8));
        let cable = patch.cable_to(input).copied();
        let font = FontId::proportional(10.5);
        let top = pos2(r.center().x, r.top() + 5.0);
        ui.painter().text(top, Align2::CENTER_CENTER, knob.name, font, skin().text);

        if knob.is_flow() {
            flow_mark(ui.painter(), pos2(r.center().x + 18.0, r.top() + 5.0), live.runs);
        }
        let centre = pos2(r.center().x, r.top() + 29.0);
        let hit = Rect::from_center_size(centre, Vec2::splat(36.0));
        let hit = ui.interact(hit, ident(id, "knob", i), Sense::click_and_drag());
        if let Some(c) = cable {
            // How far the cable can turn it, and where it is right now.
            let tint = colour_of(patch, Jack::Out(c.from.0, c.from.1));
            let span = [position - c.amount, position + c.amount].map(|v| v.clamp(0.0, 1.0));
            arc(ui.painter(), centre, 16.0, span[0], span[1], Stroke::new(2.5, tint));
            let now = read(patch, c.from, &[live.now], live)[0];
            let now = (position + now * c.amount).clamp(0.0, 1.0);
            ui.painter().circle_filled(centre + needle(now) * 16.0, 2.6, tint);
        }
        let face = if hit.dragged() { Color32::from_gray(20) } else { Color32::from_gray(48) };
        ui.painter().circle(centre, 12.0, face, Stroke::new(1.0, Color32::from_gray(110)));
        let mark = [centre + needle(position) * 4.0, centre + needle(position) * 11.0];
        ui.painter().line_segment(mark, Stroke::new(2.0, Color32::WHITE));

        let nth = patch.modules.iter().take_while(|m| m.id != id);
        let nth = nth.filter(|m| m.kind == module.kind).count();
        let same = |t: &&Turned| {
            t.kind == module.kind && usize::from(t.nth) == nth && usize::from(t.knob) == i
        };
        if let Some(turned) = live.turned.iter().find(same) {
            // This knob follows a line of the arrangement: a ring, and where it is now.
            ui.painter().circle_stroke(centre, 14.5, Stroke::new(1.5, GESTURE));
            ui.painter().circle_filled(centre + needle(turned.position) * 14.5, 3.0, GESTURE);
        }

        let value = reading(knob.value(position));
        if hit.dragged() || hit.hovered() {
            // In place of the name, where the eye already is.
            let plate = Rect::from_center_size(top, vec2(r.width() - 2.0, 13.0));
            ui.painter().rect_filled(plate, 3.0, SCREEN);
            let font = FontId::proportional(10.5);
            ui.painter().text(top, Align2::CENTER_CENTER, value, font, Color32::WHITE);
        }
        let turned = turn(ui, &hit, position, knob.position(knob.rest));

        if knob.jack {
            let shift = if cable.is_some() { 10.0 } else { 0.0 };
            let at = pos2(centre.x - shift, r.bottom() - 8.0);
            self.jack(ui, patch, Jack::In(id, input.1), at, 6.0);
        }
        if let Some(c) = cable {
            let at = pos2(centre.x + 11.0, r.bottom() - 8.0);
            let hit = Rect::from_center_size(at, Vec2::splat(18.0));
            let hit = ui.interact(hit, ident(id, "amount", i), Sense::click_and_drag());
            let share = (c.amount + 1.0) / 2.0;
            ui.painter().circle(at, 6.5, skin().button, Stroke::new(1.0, skin().faint));
            let mark = [at, at + needle(share) * 6.0];
            ui.painter().line_segment(mark, Stroke::new(1.6, skin().text));
            let turned = turn(ui, &hit, share, 0.5) * 2.0 - 1.0;
            hit.on_hover_text(format!("Amount {:.0} %", c.amount * 100.0));
            if let Some(c) = patch.cables.iter_mut().find(|c| c.to == input) {
                c.amount = turned.clamp(-1.0, 1.0);
            }
        }
        if let Some(m) = patch.module_mut(id) {
            m.knobs[i] = turned;
        }
    }

    fn cables(&mut self, ui: &Ui, patch: &mut Patch, live: &Live) {
        let painter = ui.painter();
        for c in &patch.cables {
            let ends = (
                self.jacks.get(&Jack::Out(c.from.0, c.from.1)),
                self.jacks.get(&Jack::In(c.to.0, c.to.1)),
            );
            if let (Some(&a), Some(&b)) = ends {
                let tint = colour_of(patch, Jack::Out(c.from.0, c.from.1));
                // A cable lights up with what runs through it.
                let glow = match patch.signal_from(c.from) {
                    Some(Signal::Control) => {
                        read(patch, c.from, &[live.now], live)[0].abs().min(1.0)
                    }
                    _ => 0.0,
                };
                draw_cable(painter, a, b, tint, glow);
            }
        }
        let Some(pull) = self.pull else {
            return;
        };
        let Some((&held, pointer)) =
            self.jacks.get(&pull.from).zip(ui.input(|i| i.pointer.latest_pos()))
        else {
            self.pull = None;
            return;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let target = self.target(patch, pull.from, pointer);
        let end = target.and_then(|j| self.jacks.get(&j)).copied().unwrap_or(pointer);
        draw_cable(painter, held, end, colour_of(patch, pull.from), 0.0);
        if ui.input(|i| i.pointer.any_released()) {
            if let Some((from, to)) = target.and_then(|j| ends(pull.from, j)) {
                patch.connect(from, to, pull.amount);
            }
            self.pull = None;
        }
    }

    /// Where a cable would go if it were dropped here: the nearest jack, or the
    /// first that takes it on the module below.
    fn target(&self, patch: &Patch, from: Jack, at: Pos2) -> Option<Jack> {
        let takes = |j: &Jack| ends(from, *j).is_some_and(|(f, t)| patch.accepts(f, t));
        let near = self
            .jacks
            .iter()
            .filter(|(j, _)| takes(j))
            .map(|(j, p)| (*j, p.distance(at)))
            .filter(|(_, d)| *d < REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((jack, _)) = near {
            return Some(jack);
        }
        let id = self.panels.iter().find(|p| p.1.contains(at))?.0;
        let spec = patch.module(id)?.kind.spec();
        let ports = (0..spec.inputs.len()).map(|i| Jack::In(id, Input::Port(i as u8)));
        let outs = (0..spec.outputs.len()).map(|i| Jack::Out(id, i as u8));
        // A knob is never guessed: which one to turn is the whole point.
        ports.chain(outs).find(takes)
    }
}

/// The output and the input of a cable between two jacks, in either order.
fn ends(a: Jack, b: Jack) -> Option<((u32, u8), (u32, Input))> {
    match (a, b) {
        (Jack::Out(f, o), Jack::In(t, i)) | (Jack::In(t, i), Jack::Out(f, o)) => {
            Some(((f, o), (t, i)))
        }
        _ => None,
    }
}

fn ident(id: u32, part: &str, i: usize) -> Id {
    Id::unique(("module", id, part, i))
}

fn cell(kind: Kind, i: usize) -> f32 {
    if kind == Kind::Sequencer && i < 8 { FADER } else { KNOB }
}

fn width(ui: &Ui, kind: Kind) -> f32 {
    let spec = kind.spec();
    let knobs: f32 = (0..spec.knobs.len()).map(|i| cell(kind, i)).sum();
    let ports = (spec.inputs.len() + spec.outputs.len()) as f32 * PORT;
    let font = FontId::proportional(12.5);
    let title = ui.painter().layout_no_wrap(spec.name.into(), font, skin().text).size().x + 44.0;
    (knobs + 10.0).max(ports + 4.0).max(title).max(92.0)
}

fn colour_of(patch: &Patch, jack: Jack) -> Color32 {
    let signal = match jack {
        Jack::Out(id, out) => patch.signal_from((id, out)),
        Jack::In(id, input) => patch.signal_to((id, input)),
    };
    match (signal, jack) {
        (Some(Signal::Gesture), _) => GESTURE,
        (Some(Signal::Ink), _) => INK,
        // By its place among the sources, so that neighbours differ.
        (Some(Signal::Control), Jack::Out(id, out)) => {
            let sources = patch.modules.iter().filter(|m| m.kind.spec().group == Group::Control);
            let place = sources.map(|m| m.id).position(|other| other == id);
            CONTROLS[(place.unwrap_or(3) + usize::from(out)) % CONTROLS.len()]
        }
        _ => CONTROLS[0],
    }
}

fn read(patch: &Patch, from: (u32, u8), at: &[Station], live: &Live) -> Vec<f32> {
    let scene =
        Scene { seed: live.seed, clock: live.clock, excerpt: live.excerpt.as_ref(), plays: false };
    patch::read_control(patch, from, at, 0.0, scene)
}

/// Turns a knob with the pointer: up and down, slower with shift, and back to
/// its place with a double click.
pub fn turn(ui: &Ui, hit: &Response, position: f32, rest: f32) -> f32 {
    if hit.double_clicked() {
        return rest;
    }
    if hit.hovered() || hit.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    let fine = ui.input(|i| i.modifiers.shift);
    let step = (hit.drag_delta().x - hit.drag_delta().y) * if fine { 0.001 } else { 0.006 };
    (position + step).clamp(0.0, 1.0)
}

fn fader(ui: &mut Ui, patch: &mut Patch, id: u32, i: usize, r: Rect) {
    let hit = ui.interact(r, ident(id, "fader", i), Sense::click_and_drag());
    let slot = Rect::from_x_y_ranges(r.x_range(), r.top() + 14.0..=r.bottom() - 4.0);
    let Some(m) = patch.module_mut(id) else {
        return;
    };
    // The pointer sets it, so that a sweep across draws the whole row.
    let pointer = ui.input(|i| i.pointer.primary_down().then(|| i.pointer.latest_pos()).flatten());
    let origin = ui.input(|i| i.pointer.press_origin());
    let row = r.expand2(vec2(FADER * 8.0, 0.0));
    if let (Some(p), Some(o)) = (pointer, origin)
        && r.x_range().contains(p.x)
        && row.contains(o)
        && ui.ctx().dragged_id().is_some_and(|d| (0..8).any(|k| d == ident(id, "fader", k)))
    {
        m.knobs[i] = ((slot.bottom() - p.y) / slot.height()).clamp(0.0, 1.0);
    }
    if hit.double_clicked() {
        m.knobs[i] = 0.5;
    }
    let font = FontId::proportional(10.5);
    let name = m.kind.spec().knobs[i].name;
    ui.painter().text(
        pos2(r.center().x, r.top() + 5.0),
        Align2::CENTER_CENTER,
        name,
        font,
        skin().text,
    );
    let bar = slot.shrink2(vec2(4.0, 0.0));
    ui.painter().rect_filled(bar, 2.0, SCREEN);
    let y = slot.bottom() - slot.height() * m.knobs[i];
    let middle = slot.center().y;
    let level = Rect::from_x_y_ranges(bar.x_range(), y.min(middle)..=y.max(middle));
    ui.painter().rect_filled(level, 1.0, CONTROLS[0]);
    ui.painter().hline(bar.x_range(), y, Stroke::new(2.0, Color32::WHITE));
}

/// The direction of a knob at a position from 0 to 1, over three quarters.
pub fn needle(position: f32) -> Vec2 {
    let angle = (0.375 + 0.75 * position) * std::f32::consts::TAU;
    vec2(angle.cos(), angle.sin())
}

pub fn arc(p: &Painter, centre: Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) {
    let (from, to) = (from.min(to), from.max(to));
    let points =
        (0..=20).map(|i| centre + needle(from + (to - from) * i as f32 / 20.0) * radius).collect();
    p.add(Shape::line(points, stroke));
}

pub fn reading(value: f32) -> String {
    match value.abs() {
        v if v >= 100.0 || value.fract() == 0.0 => format!("{value:.0}"),
        v if v >= 10.0 => format!("{value:.1}"),
        _ => format!("{value:.2}"),
    }
}

/// A small triangle beside the name of a knob that works while the film runs.
fn flow_mark(p: &Painter, at: Pos2, runs: bool) {
    let ink = if runs { PRESSED } else { skin().faint };
    let tip = [vec2(-2.5, -3.0), vec2(3.0, 0.0), vec2(-2.5, 3.0)].map(|v| at + v);
    p.add(Shape::convex_polygon(tip.to_vec(), ink, Stroke::NONE));
}

fn draw_cable(p: &Painter, a: Pos2, b: Pos2, tint: Color32, glow: f32) {
    // It hangs, more when it is long, but never out of sight.
    let sag = (20.0 + a.distance(b) * 0.2).min(56.0);
    let at = |t: f32| {
        let straight = a + (b - a) * t;
        straight + vec2(0.0, sag * 4.0 * t * (1.0 - t))
    };
    let points: Vec<Pos2> = (0..=28).map(|i| at(i as f32 / 28.0)).collect();
    p.add(Shape::line(points.clone(), Stroke::new(6.0, Color32::from_black_alpha(70))));
    p.add(Shape::line(points.clone(), Stroke::new(4.0, tint.gamma_multiply(0.9))));
    if glow > 0.02 {
        let light = Color32::from_white_alpha((glow * 190.0) as u8);
        p.add(Shape::line(points, Stroke::new(1.4, light)));
    }
    for end in [a, b] {
        p.circle(end, 5.0, tint, Stroke::new(1.0, Color32::from_black_alpha(110)));
        p.circle_filled(end, 1.8, Color32::from_white_alpha(170));
    }
}

/// The small screen of a module: its signal, or its emblem.
fn display(p: &Painter, patch: &Patch, m: &Module, r: Rect, live: &Live) {
    let spec = m.kind.spec();
    if spec.group != Group::Control {
        let ink = if m.off { skin().faint.gamma_multiply(0.5) } else { skin().text };
        let place = Rect::from_center_size(r.center(), Vec2::splat(32.0));
        icon(m.kind)(p, place, ink);
        return;
    }
    p.rect_filled(r, 3.0, SCREEN);
    if m.off {
        return;
    }
    let from = (m.id, 0);
    let tint = colour_of(patch, Jack::Out(m.id, 0));
    match m.kind {
        Kind::Terrain => {
            // A map of the sheet around the hand.
            let (across, down) = (30, 10);
            let step = vec2(r.width() / across as f32, r.height() / down as f32);
            let stations: Vec<Station> = (0..across * down)
                .map(|i| {
                    let x = (i % across) as f32 / across as f32 * 1000.0;
                    let y = (i / across) as f32 / down as f32 * 400.0;
                    Station { at: pt(x, y), ..live.now }
                })
                .collect();
            for (i, v) in read(patch, from, &stations, live).into_iter().enumerate() {
                let corner = r.min + vec2((i % across) as f32, (i / across) as f32) * step;
                let cell = Rect::from_min_size(corner, step);
                p.rect_filled(cell, 0.0, tint.gamma_multiply((v * 0.5 + 0.5) * 0.95));
            }
        }
        Kind::Sound => {
            let level = Rect::from_min_max(
                pos2(r.left() + 5.0, r.center().y - 5.0),
                pos2(r.left() + 5.0 + (r.width() - 10.0) * live.now.sound, r.center().y + 5.0),
            );
            p.rect_filled(level, 2.0, tint);
        }
        Kind::Track => {
            if live.excerpt.is_none() {
                let font = FontId::proportional(11.0);
                let text = "Load a track with Music, above";
                p.text(r.center(), Align2::CENTER_CENTER, text, font, skin().faint);
                return;
            }
            let step = (r.width() - 6.0) / spec.outputs.len() as f32;
            for i in 0..spec.outputs.len() as u8 {
                let v = read(patch, (m.id, i), &[live.now], live)[0].clamp(0.0, 1.0);
                let left = r.left() + 4.0 + step * f32::from(i);
                let floor = r.bottom() - 4.0;
                let top = floor - 1.5 - v * (r.height() - 9.5);
                let bar = Rect::from_min_max(pos2(left, top), pos2(left + step - 2.0, floor));
                p.rect_filled(bar, 1.0, colour_of(patch, Jack::Out(m.id, i)));
            }
        }
        _ => {
            // Two seconds of it: the last ones, or the first of a stroke.
            let runs = spec.switches.iter().zip(&m.switches);
            let clock = runs.filter(|(s, _)| s.options[0] == "Time").map(|(_, v)| *v).next();
            let begin =
                if clock == Some(0) || m.kind == Kind::Combine { live.now.time - 2.0 } else { 0.0 };
            let count = (r.width() / 1.5) as usize;
            // An envelope is shown whole, whatever its length.
            let span = if m.kind == Kind::Envelope {
                let knobs = spec.knobs.iter().zip(&m.knobs).filter(|(k, _)| !k.is_flow());
                knobs.map(|(k, p)| k.value(*p)).sum()
            } else {
                2.0
            };
            let stations: Vec<Station> = (0..count)
                .map(|i| {
                    let t = span * i as f32 / (count - 1) as f32;
                    Station { time: begin + t, along: t * 400.0, ..live.now }
                })
                .collect();
            let points = read(patch, from, &stations, live)
                .into_iter()
                .enumerate()
                .map(|(i, v)| {
                    let x = r.left() + 3.0 + (r.width() - 6.0) * i as f32 / (count - 1) as f32;
                    pos2(x, r.center().y - v.clamp(-1.0, 1.0) * (r.height() / 2.0 - 5.0))
                })
                .collect();
            let rest = Stroke::new(1.0, Color32::from_white_alpha(28));
            p.hline(r.x_range(), r.center().y, rest);
            p.add(Shape::line(points, Stroke::new(1.6, tint)));
        }
    }
}

/// The presets by family, in as many columns as there are in [`COLUMNS`].
fn presets_menu(ui: &mut Ui, height: f32) -> Option<&'static Preset> {
    let mut chosen = None;
    ScrollArea::vertical().max_height(height).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            for families in COLUMNS {
                ui.vertical(|ui| {
                    ui.set_width(168.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for family in families {
                        let (r, _) = ui.allocate_exact_size(vec2(168.0, 26.0), Sense::hover());
                        let at = r.left_center() + vec2(12.0, 2.0);
                        let font = FontId::proportional(11.5);
                        ui.painter().text(
                            at,
                            Align2::LEFT_CENTER,
                            family.name(),
                            font,
                            skin().faint,
                        );
                        for preset in PRESETS.iter().filter(|p| p.family == *family) {
                            // The icon of the tool it begins with.
                            let made = (preset.make)();
                            let mut kinds = made.modules.iter().map(|m| m.kind);
                            let tool = kinds.find(|k| k.spec().group == Group::Create);
                            let picture = tool.map_or(icons::cables as Icon, icon);
                            let hit = item(ui, picture, preset.name, "", None);
                            if hit.on_hover_text(preset.about).clicked() {
                                chosen = Some(preset);
                            }
                        }
                    }
                });
            }
        });
    });
    chosen
}

/// One of several, on the dark head of the rack.
fn choice(ui: &mut Ui, text: &str, on: bool) -> Response {
    let ink = if on { Color32::WHITE } else { skin().words };
    let text = ui.painter().layout_no_wrap(text.into(), FontId::proportional(11.5), ink);
    let (r, hit) = ui.allocate_exact_size(vec2(text.size().x + 16.0, 20.0), Sense::click());
    let fill = match (on, hit.hovered()) {
        (true, _) => PRESSED,
        (false, true) => skin().tab_hover,
        (false, false) => skin().tab,
    };
    ui.painter().rect_filled(r, 3.0, fill);
    ui.painter().galley(r.center() - text.size() / 2.0, text, ink);
    hit
}

/// A button on the dark head of the rack.
fn key(ui: &mut Ui, text: &str) -> Response {
    let font = FontId::proportional(12.0);
    let ink = if ui.is_enabled() { skin().words } else { skin().off };
    let text = ui.painter().layout_no_wrap(text.into(), font, ink);
    let size = text.size() + vec2(18.0, 0.0);
    let (r, hit) = ui.allocate_exact_size(vec2(size.x, 22.0), Sense::click());
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&hit));
    let fill = if hit.hovered() || open { PRESSED } else { skin().key };
    ui.painter().rect_filled(r, 4.0, fill);
    ui.painter().galley(r.center() - text.size() / 2.0, text, ink);
    hit
}

fn files() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("Nigredo patch", &["patch"])
}

fn open(patch: &mut Patch) -> Option<String> {
    let path = files().pick_file()?;
    let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
    Some(match read.and_then(|text| Patch::from_file(&text)) {
        Ok(read) => {
            *patch = read;
            format!("opened {}", path.display())
        }
        Err(why) => format!("cannot open {}: {why}", path.display()),
    })
}

fn save(patch: &Patch) -> Option<String> {
    let path = files().set_file_name("nigredo.patch").save_file()?;
    Some(match std::fs::write(&path, patch.to_file()) {
        Ok(()) => format!("saved {}", path.display()),
        Err(why) => format!("cannot save {}: {why}", path.display()),
    })
}
