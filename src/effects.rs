//! Under the layers: the effects of what is chosen, and where to find others.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    Align, Align2, Color32, ColorImage, Context, CursorIcon, FontId, Layout, Mesh, Popup,
    PopupCloseBehavior, Rect, RectAlign, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, epaint::Hsva, pos2, vec2,
};
use nigredo::effect::{Effect, Family, Filter, LOOKS, Lens, apply, number};
use nigredo::film::Stage;
use nigredo::geometry::{Bounds, pt};
use nigredo::layer::lay;
use nigredo::patch::{Curve, Knob, PRESETS};
use nigredo::render::{View, paper};
use nigredo::{Blend, Clock, Drawing, Ink, Layer, Mark, Sample, Settings, Target};
use tiny_skia::Pixmap;

use crate::app::{App, Trial};
use crate::icons;
use crate::rack::reading;
use crate::theme::{PRESSED, skin};
use crate::toolbar::{item, menu_frame, slider};

/// What effects are done to. The layer is the active one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Layer,
    Group(u32),
    Sheet,
}

impl Subject {
    pub fn effects(self, d: &Drawing) -> &[Effect] {
        match self {
            Self::Layer => &d.layers[d.active].effects,
            Self::Group(id) => d.group(id).map_or(&[], |g| &g.effects),
            Self::Sheet => &d.effects,
        }
    }

    pub fn effects_mut(self, d: &mut Drawing) -> &mut Vec<Effect> {
        match self {
            Self::Group(id) => match d.groups.iter().position(|g| g.id == id) {
                Some(i) => &mut d.groups[i].effects,
                None => &mut d.effects,
            },
            Self::Layer => &mut d.layers[d.active].effects,
            Self::Sheet => &mut d.effects,
        }
    }

    pub fn name(self, d: &Drawing) -> String {
        match self {
            Self::Layer => d.layers[d.active].name.clone(),
            Self::Group(id) => d.group(id).map(|g| g.name.clone()).unwrap_or_default(),
            Self::Sheet => "Whole sheet".to_owned(),
        }
    }
}

/// What the browser shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shelf {
    Looks,
    Of(Family),
}

pub struct Section {
    shelf: Shelf,
    /// The effects that show only their names, by what they are done to.
    folded: HashSet<(u32, u32, usize)>,
    /// The one being carried to another place in the list.
    carried: Option<usize>,
    /// Those that were copied, for another layer.
    copied: Vec<Effect>,
    samples: Option<Samples>,
}

impl Default for Section {
    fn default() -> Self {
        Self {
            shelf: Shelf::Looks,
            folded: HashSet::new(),
            carried: None,
            copied: Vec::new(),
            samples: None,
        }
    }
}

enum Wish {
    Add(Filter),
    /// The effects of a look, in place of the others or after them.
    Look(usize, bool),
    Toggle(usize),
    Remove(usize),
    Carry(usize, usize),
    Clear,
}

const HEAD: f32 = 32.0;
const TITLE: f32 = 25.0;
const KNOB: f32 = 21.0;

/// The colours that one wants first.
const QUICK: [Filter; 6] = [
    Filter::Contrast,
    Filter::Hue,
    Filter::Warmth,
    Filter::Levels,
    Filter::Grain,
    Filter::Vignette,
];

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let subject = app.panel.subject(&app.drawing);
    let mut wish = None;
    ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, skin().edge));
    let head = Rect::from_min_size(area.min, vec2(area.width(), HEAD)).shrink2(vec2(10.0, 0.0));
    let row = Layout::left_to_right(Align::Center);
    let mut head = ui.new_child(UiBuilder::new().max_rect(head).layout(row).id_salt("effects"));
    let mut trial = None;
    head.label(RichText::new("Effects").size(14.0).color(skin().text));
    head.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let looks = push(ui, "Looks").on_hover_text("Effects that go well together");
        let add = push(ui, "Add").on_hover_text("Colors, filters and textures");
        for (button, looks) in [(&add, false), (&looks, true)] {
            if button.clicked() {
                let shelf = &mut app.panel.effects.shelf;
                *shelf = match *shelf {
                    _ if looks => Shelf::Looks,
                    Shelf::Looks => Shelf::Of(Family::Color),
                    other => other,
                };
            }
            Popup::menu(button)
                .frame(menu_frame())
                .align(RectAlign::LEFT)
                .align_alternatives(&[RectAlign::TOP_END, RectAlign::BOTTOM_END])
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| browse(app, ui, subject, &mut wish, &mut trial));
        }
        let name = RichText::new(subject.name(&app.drawing)).size(11.5).color(skin().faint);
        let name = eframe::egui::Label::new(name).truncate();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(name));
    });
    app.try_on(trial.map(|(subject, list)| Trial::Effects(subject, list)));

    let list = area.with_min_y(area.top() + HEAD).shrink2(vec2(1.0, 0.0));
    let mut list = ui.new_child(UiBuilder::new().max_rect(list).id_salt("cards"));
    ScrollArea::vertical().auto_shrink(false).id_salt(owner(app, subject)).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if subject.effects(&app.drawing).is_empty() {
            nothing_yet(ui, &mut wish);
        } else {
            cards(app, ui, subject, &mut wish);
        }
    });
    if let Some(wish) = wish {
        grant(app, subject, wish);
    }
}

/// What tells the lists of effects apart.
fn owner(app: &App, subject: Subject) -> (u32, usize) {
    match subject {
        Subject::Layer => (0, app.drawing.active),
        Subject::Group(id) => (1, id as usize),
        Subject::Sheet => (2, 0),
    }
}

pub fn push(ui: &mut Ui, text: &str) -> Response {
    let font = FontId::proportional(11.5);
    let words = ui.painter().layout_no_wrap(text.into(), font, skin().text);
    let size = vec2(words.size().x + 16.0, 20.0);
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    let (fill, ink) =
        if hit.hovered() { (PRESSED, Color32::WHITE) } else { (skin().button, skin().text) };
    let line = Stroke::new(1.0, skin().edge);
    ui.painter().rect(r, 3.0, fill, line, StrokeKind::Inside);
    let at = r.center() - words.size() / 2.0;
    ui.painter().galley_with_override_text_color(at, words, ink);
    hit
}

/// An empty list offers what is most often wanted.
fn nothing_yet(ui: &mut Ui, wish: &mut Option<Wish>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        let text = "Start with one of these, or with a look.";
        ui.label(RichText::new(text).size(11.5).color(skin().faint));
    });
    ui.add_space(6.0);
    for pair in QUICK.chunks(2) {
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            for f in pair {
                let (r, hit) = ui.allocate_exact_size(vec2(113.0, 25.0), Sense::click());
                let on = hit.hovered();
                let ink = if on { Color32::WHITE } else { skin().text };
                let fill = if on { PRESSED } else { skin().menu };
                ui.painter().rect_filled(r, 3.0, fill);
                let at = r.left_center() + vec2(8.0, 0.0);
                let p = ui.painter().with_clip_rect(r.shrink2(vec2(4.0, 0.0)));
                let font = FontId::proportional(11.5);
                let name = f.spec().name;
                p.text(at, Align2::LEFT_CENTER, name, font, ink);
                if hit.on_hover_text(f.spec().about).clicked() {
                    *wish = Some(Wish::Add(*f));
                }
                ui.add_space(5.0);
            }
        });
        ui.add_space(5.0);
    }
}

fn cards(app: &mut App, ui: &mut Ui, subject: Subject, wish: &mut Option<Wish>) {
    let list = subject.effects(&app.drawing).to_vec();
    let owner = owner(app, subject);
    let wide = ui.available_width();
    let mut tops = Vec::with_capacity(list.len() + 1);
    let mut let_go = false;
    for (i, e) in list.iter().enumerate() {
        let spec = e.filter.spec();
        let key = (owner.0, e.id, owner.1);
        let folded = app.panel.effects.folded.contains(&key);
        let ink = if e.off { skin().faint } else { skin().text };
        let (r, hit) = ui.allocate_exact_size(vec2(wide, TITLE), Sense::click_and_drag());
        tops.push(r.top());
        let held = app.panel.effects.carried == Some(i);
        ui.painter().rect_filled(r, 0.0, if held { skin().picked } else { skin().strip });
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, skin().line));
        let middle = r.center().y;

        let eye = Rect::from_center_size(pos2(r.left() + 16.0, middle), vec2(26.0, TITLE));
        let eye_hit = ui.interact(eye, hit.id.with("on"), Sense::click());
        let picture = if e.off { icons::shut } else { icons::eye };
        picture(ui.painter(), Rect::from_center_size(eye.center(), vec2(17.0, 17.0)), ink);
        if eye_hit.on_hover_text("With or without it").clicked() {
            *wish = Some(Wish::Toggle(i));
        }
        let font = FontId::proportional(12.5);
        let at = pos2(r.left() + 33.0, middle);
        ui.painter().text(at, Align2::LEFT_CENTER, spec.name, font, ink);

        let bin = Rect::from_center_size(pos2(r.right() - 16.0, middle), vec2(22.0, TITLE));
        let bin_hit = ui.interact(bin, hit.id.with("remove"), Sense::click());
        let shade = if bin_hit.hovered() { skin().lit } else { skin().faint };
        icons::clear(ui.painter(), Rect::from_center_size(bin.center(), vec2(11.0, 11.0)), shade);
        if bin_hit.on_hover_text("Remove this effect").clicked() {
            *wish = Some(Wish::Remove(i));
        }
        if hit.drag_started() {
            app.panel.effects.carried = Some(i);
        }
        let_go |= held && hit.drag_stopped();
        let hint = format!("{}. Click folds it, dragging moves it in the list.", spec.about);
        if hit.on_hover_text(hint).clicked() && !app.panel.effects.folded.remove(&key) {
            app.panel.effects.folded.insert(key);
        }
        if folded {
            continue;
        }
        ui.add_space(3.0);
        for k in 0..=spec.knobs.len() {
            knob(app, ui, subject, i, e, k);
        }
        ui.add_space(6.0);
    }
    tops.push(ui.cursor().top());
    if let Some(from) = app.panel.effects.carried {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
            let far = |y: &f32| (y - at.y).abs();
            let near = tops.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)));
            if let Some((gap, y)) = near {
                let x = ui.max_rect().x_range();
                let p = ui.ctx().debug_painter().with_clip_rect(ui.clip_rect());
                p.hline(x, *y, Stroke::new(3.0, PRESSED));
                if let_go {
                    *wish = Some(Wish::Carry(from, gap));
                }
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            app.panel.effects.carried = None;
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        if push(ui, "Remove all").clicked() {
            *wish = Some(Wish::Clear);
        }
    });
    ui.add_space(8.0);
}

/// A knob of an effect, as a slider.
fn knob(app: &mut App, ui: &mut Ui, subject: Subject, i: usize, e: &Effect, k: usize) {
    let Some(knob) = e.filter.knob(k) else {
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), KNOB), Sense::hover());
    let target = Target::Effect { id: e.id, filter: e.filter, knob: k as u8 };
    let active = app.drawing.active;
    let lined = subject == Subject::Layer && app.drawing.layers[active].lane(target).is_some();
    let ink = if e.off { skin().faint } else { skin().text };
    let font = FontId::proportional(11.5);
    let p = ui.painter();
    p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, knob.name, font.clone(), ink);
    if lined {
        p.circle_filled(r.left_center() + vec2(5.5, 0.0), 2.5, skin().gold);
    }
    let place = Rect::from_min_size(pos2(r.left() + 88.0, r.top()), vec2(112.0, KNOB));
    let row = Layout::left_to_right(Align::Center);
    let id = (e.id, k);
    let mut place = ui.new_child(UiBuilder::new().max_rect(place).layout(row).id_salt(id));
    let mut at = e.knobs.get(k).copied().unwrap_or_default();
    let mut hit = slider(&mut place, 112.0, &mut at, 0.0..=1.0);
    if knob.name.to_lowercase().contains("hue") && knob.high - knob.low >= 360.0 {
        rainbow(ui, hit.rect, at);
    }
    if matches!(knob.curve, Curve::Whole) {
        at = knob.position(knob.value(at).round());
    }
    let rest = knob.position(knob.rest);
    let mut usual = hit.double_clicked();
    let mut follow = false;
    Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        usual |= item(ui, icons::clear, "Back to its usual value", "", None).clicked();
        if subject == Subject::Layer {
            let text = "Change it over time";
            follow = item(ui, icons::curved, text, "", Some(lined)).clicked();
        }
    });
    if !hit.dragged() {
        let hint = match (subject, lined) {
            (_, true) => "A line of the arrangement turns it while the film goes.",
            (Subject::Layer, _) => {
                "Double click: its usual value. Right click: change it over time."
            }
            _ => "Double click: its usual value.",
        };
        hit = hit.on_hover_text(hint);
    }
    if usual {
        at = rest;
    }
    let _ = hit;
    let value = said(knob, knob.value(at));
    let end = pos2(r.right() - 10.0, r.center().y);
    ui.painter().text(end, Align2::RIGHT_CENTER, value, font, skin().faint);
    if e.knobs.get(k).is_some_and(|old| (old - at).abs() > 1e-6) {
        app.hold(icons::effects, e.filter.spec().name, &subject.name(&app.drawing));
        if let Some(e) = subject.effects_mut(&mut app.drawing).get_mut(i)
            && let Some(old) = e.knobs.get_mut(k)
        {
            *old = at;
        }
        app.changed();
    }
    if follow {
        app.automate(ui, active, target);
    }
}

pub fn said(knob: &Knob, value: f32) -> String {
    if knob.high - knob.low >= 100.0 && knob.low.abs() != 0.3 {
        format!("{value:.0}")
    } else {
        reading(value)
    }
}

/// The way of a slider that chooses a colour shows them all.
fn rainbow(ui: &Ui, r: Rect, at: f32) {
    let (from, to) = (r.left() + 6.0, r.right() - 6.0);
    let y = r.center().y;
    let mut mesh = Mesh::default();
    for i in 0..=24_u32 {
        let t = i as f32 / 24.0;
        let ink = Color32::from(Hsva::new(t, 0.75, 0.9, 1.0));
        let x = from + (to - from) * t;
        mesh.colored_vertex(pos2(x, y - 2.5), ink);
        mesh.colored_vertex(pos2(x, y + 2.5), ink);
        if i > 0 {
            let k = i * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    let x = from + (to - from) * at.clamp(0.0, 1.0);
    let ink = Color32::from(Hsva::new(at, 0.75, 0.9, 1.0));
    ui.painter().circle(pos2(x, y), 6.0, ink, Stroke::new(1.5, Color32::WHITE));
    ui.painter().circle_stroke(pos2(x, y), 7.0, Stroke::new(1.0, skin().edge));
}

/// Two lines for the menu of a layer or a group.
pub fn menu(app: &mut App, ui: &mut Ui) {
    let subject = app.panel.subject(&app.drawing);
    let list = subject.effects(&app.drawing);
    if !list.is_empty() && item(ui, icons::effects, "Copy its effects", "", None).clicked() {
        app.panel.effects.copied = list.to_vec();
    }
    let copied = app.panel.effects.copied.clone();
    if !copied.is_empty() && item(ui, icons::effects, "Paste effects", "", None).clicked() {
        app.remember_on(icons::effects, "Paste effects", &subject.name(&app.drawing));
        add(subject.effects_mut(&mut app.drawing), copied);
        app.changed();
    }
}

fn add(list: &mut Vec<Effect>, more: Vec<Effect>) {
    for e in more {
        let e = number(list, e);
        list.push(e);
    }
}

/// The effects as they would be with this wish.
fn wished(list: &[Effect], wish: &Wish) -> Vec<Effect> {
    let mut list = list.to_vec();
    match *wish {
        Wish::Add(filter) => add(&mut list, vec![Effect::new(filter)]),
        Wish::Look(i, more) => {
            if !more {
                list.clear();
            }
            add(&mut list, LOOKS[i].effects());
        }
        Wish::Toggle(i) => list[i].off ^= true,
        Wish::Remove(i) => {
            list.remove(i);
        }
        Wish::Carry(from, gap) => {
            let e = list.remove(from);
            list.insert(if gap > from { gap - 1 } else { gap }, e);
        }
        Wish::Clear => list.clear(),
    }
    list
}

fn grant(app: &mut App, subject: Subject, wish: Wish) {
    let name = |i: usize| subject.effects(&app.drawing)[i].filter.spec().name;
    let text = match wish {
        Wish::Add(f) => format!("Add {}", f.spec().name),
        Wish::Look(i, _) => format!("Look {}", LOOKS[i].name),
        Wish::Toggle(i) => format!("{} on or off", name(i)),
        Wish::Remove(i) => format!("Remove {}", name(i)),
        Wish::Carry(from, _) => format!("Move {}", name(from)),
        Wish::Clear => "Remove effects".to_owned(),
    };
    app.remember_on(icons::effects, text, &subject.name(&app.drawing));
    app.try_on(None);
    let list = wished(subject.effects(&app.drawing), &wish);
    let d = &mut app.drawing;
    let lanes = match subject {
        Subject::Layer => Some(&mut d.layers[d.active].lanes),
        Subject::Sheet => Some(&mut d.lanes),
        Subject::Group(_) => None,
    };
    if let Some(lanes) = lanes {
        // A line has nothing to turn without its effect.
        let there = |id: u32, f: Filter| list.iter().any(|e| (e.id, e.filter) == (id, f));
        lanes.retain(|l| match l.target {
            Target::Effect { id, filter, .. } => there(id, filter),
            _ => true,
        });
    }
    *subject.effects_mut(&mut app.drawing) = list;
    app.panel.effects.carried = None;
    app.changed();
}

const CELL: (f32, f32) = (124.0, 82.0);
const COLUMNS: usize = 3;

/// All the filters and the looks, each on the drawing itself.
fn browse(
    app: &mut App,
    ui: &mut Ui,
    subject: Subject,
    wish: &mut Option<Wish>,
    trial: &mut Option<(Subject, Vec<Effect>)>,
) {
    let room = ui.ctx().content_rect().height() - 60.0;
    let size = vec2(126.0 + (CELL.0 + 8.0) * COLUMNS as f32 + 14.0, room.min(440.0));
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let (side, grid) = area.split_left_right_at_x(area.left() + 122.0);
    ui.painter().rect_filled(side, 0.0, skin().panel);
    ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0, skin().line));
    let mut y = side.top() + 8.0;
    let shelves = std::iter::once(Shelf::Looks).chain(Family::ALL.map(Shelf::Of));
    for shelf in shelves {
        let name = match shelf {
            Shelf::Looks => "Looks",
            Shelf::Of(f) => f.name(),
        };
        let r = Rect::from_min_size(pos2(side.left(), y), vec2(side.width() - 1.0, 28.0));
        y += if shelf == Shelf::Looks { 34.0 } else { 28.0 };
        let hit = ui.interact(r, ui.scope_id().with(name), Sense::click());
        let on = app.panel.effects.shelf == shelf;
        if on || hit.hovered() {
            ui.painter().rect_filled(r, 0.0, if on { PRESSED } else { skin().hover });
        }
        let ink = if on { Color32::WHITE } else { skin().text };
        let at = r.left_center() + vec2(12.0, 0.0);
        ui.painter().text(at, Align2::LEFT_CENTER, name, FontId::proportional(12.5), ink);
        if hit.clicked() {
            app.panel.effects.shelf = shelf;
        }
    }
    let shelf = app.panel.effects.shelf;
    if shelf == Shelf::Looks {
        let hint = Rect::from_min_max(pos2(side.left() + 12.0, side.bottom() - 88.0), side.max);
        let text = "A look takes the place of the effects that are there. \
                    With Shift, it comes after them.";
        let font = FontId::proportional(11.0);
        let words = ui.painter().layout(text.into(), font, skin().faint, side.width() - 24.0);
        ui.painter().galley(hint.min, words, skin().faint);
    }

    let place = app.place();
    let samples = app.panel.effects.samples.get_or_insert_with(|| Samples::new(ui.ctx().clone()));
    let scale = ui.pixels_per_point();
    samples.ask(ui.ctx(), &app.drawing, subject, place, scale);
    let mut all: Vec<(usize, &str, &str)> = Vec::new();
    match shelf {
        Shelf::Looks => {
            all.extend(LOOKS.iter().enumerate().map(|(i, l)| (i, l.name, l.about)));
        }
        Shelf::Of(family) => {
            let mine = |f: &Filter| {
                f.spec().family == family && !(subject == Subject::Sheet && f.needs_layer())
            };
            let filters = Filter::ALL.iter().enumerate().filter(|(_, f)| mine(f));
            let entry = |(i, f): (usize, &Filter)| (LOOKS.len() + i, f.spec().name, f.spec().about);
            all.extend(filters.map(entry));
        }
    }
    let samples = &app.panel.effects.samples;
    let more = ui.input(|i| i.modifiers.shift);
    let mut tried = None;
    let grid = grid.shrink2(vec2(8.0, 0.0)).with_max_x(area.right() - 2.0);
    let mut grid = ui.new_child(UiBuilder::new().max_rect(grid).id_salt("grid"));
    ScrollArea::vertical().auto_shrink(false).id_salt(shelf_name(shelf)).show(&mut grid, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.add_space(4.0);
        for line in all.chunks(COLUMNS) {
            ui.horizontal(|ui| {
                for (i, name, about) in line {
                    let (r, hit) =
                        ui.allocate_exact_size(vec2(CELL.0, CELL.1 + 20.0), Sense::click());
                    let picture = Rect::from_min_size(r.min, vec2(CELL.0, CELL.1));
                    let [red, green, blue] = app.drawing.paper;
                    ui.painter().rect_filled(picture, 2.0, Color32::from_rgb(red, green, blue));
                    if let Some(texture) = samples.as_ref().and_then(|s| s.list[*i].as_ref()) {
                        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        ui.painter().image(texture.id(), picture, whole, Color32::WHITE);
                    }
                    let lit = hit.hovered();
                    let line = if lit {
                        Stroke::new(2.5, skin().gold)
                    } else {
                        Stroke::new(1.0, skin().edge)
                    };
                    ui.painter().rect_stroke(picture, 2.0, line, StrokeKind::Outside);
                    let at = pos2(r.left() + 1.0, r.bottom() - 9.0);
                    let ink = if lit { skin().lit } else { skin().text };
                    let font = FontId::proportional(11.5);
                    ui.painter().text(at, Align2::LEFT_CENTER, *name, font, ink);
                    let this = if *i < LOOKS.len() {
                        Wish::Look(*i, more)
                    } else {
                        Wish::Add(Filter::ALL[*i - LOOKS.len()])
                    };
                    if hit.clicked() {
                        *wish = Some(this);
                        ui.close();
                    } else if lit {
                        tried = Some(wished(subject.effects(&app.drawing), &this));
                    }
                    hit.on_hover_text_at_pointer(*about);
                }
            });
        }
        ui.add_space(8.0);
    });
    if wish.is_none() {
        *trial = tried.map(|list| (subject, list));
    }
}

fn shelf_name(shelf: Shelf) -> &'static str {
    match shelf {
        Shelf::Looks => "Looks",
        Shelf::Of(f) => f.name(),
    }
}

/// What the pictures of the browser are made from.
struct Job {
    /// As it is, and without its effects, which a look replaces.
    with: Drawing,
    without: Drawing,
    whole: bool,
    view: View,
    size: [u32; 2],
    number: usize,
}

/// The pictures of the browser: the looks, then the filters.
struct Samples {
    jobs: Sender<Job>,
    done: Receiver<(usize, usize, ColorImage)>,
    list: Vec<Option<TextureHandle>>,
    of: Option<(Arc<Drawing>, Subject, Bounds)>,
    number: usize,
}

impl Samples {
    fn new(ctx: Context) -> Self {
        let (jobs, todo) = channel::<Job>();
        let (ready, done) = channel();
        // Ends when the panel is dropped, which closes the channel.
        std::thread::spawn(move || {
            let mut next = todo.recv().ok();
            while let Some(job) = next.take() {
                let done = develop(&job, |i, image| {
                    ctx.request_repaint();
                    next = todo.try_iter().last();
                    next.is_none() && ready.send((job.number, i, image)).is_ok()
                });
                if done && next.is_none() {
                    next = todo.recv().ok();
                } else if next.is_none() {
                    break;
                }
            }
        });
        let list = vec![None; LOOKS.len() + Filter::ALL.len()];
        Self { jobs, done, list, of: None, number: 0 }
    }

    /// Has the pictures made again if the drawing is another one.
    fn ask(&mut self, ctx: &Context, d: &Drawing, subject: Subject, place: Bounds, scale: f32) {
        for (number, i, image) in self.done.try_iter() {
            if number == self.number {
                self.list[i] = Some(ctx.load_texture("sample", image, TextureOptions::LINEAR));
            }
        }
        let same = |(was, on, at): &(Arc<Drawing>, Subject, Bounds)| {
            was.is_same(d) && *on == subject && *at == place
        };
        if self.of.as_ref().is_some_and(same) {
            return;
        }
        self.number += 1;
        self.of = Some((Arc::new(d.clone()), subject, place));
        let mut with = alone(d, subject);
        if with.placed().next().is_none() {
            with.layers[0].marks = example().layers.remove(0).marks;
        }
        let mut without = with.clone();
        subject_of(subject, &mut without).clear();
        let place = if subject == Subject::Sheet { place } else { around(&with, place) };
        // Its middle, in the shape of a cell.
        let (w, h) = (place.x1 - place.x0, place.y1 - place.y0);
        let size = [CELL.0, CELL.1].map(|v| (v * scale).round().max(1.0) as u32);
        let drawn = !d.is_empty();
        let (scale, origin) = if drawn {
            let scale = (size[0] as f32 / w).max(size[1] as f32 / h);
            let (w, h) = (w - size[0] as f32 / scale, h - size[1] as f32 / scale);
            (scale, pt(place.x0 + w / 2.0, place.y0 + h / 2.0))
        } else {
            (size[0] as f32 / 480.0, pt(0.0, 0.0))
        };
        let whole = subject == Subject::Sheet;
        let view = View { origin, scale, paper: whole.then_some(d.paper) };
        let _ = self.jobs.send(Job { with, without, whole, view, size, number: self.number });
    }
}

/// The part of the sheet where the hand went, with some room.
fn around(d: &Drawing, place: Bounds) -> Bounds {
    let all = d.placed().flat_map(|p| &p.mark.samples).map(|s| s.at);
    let all =
        all.filter(|p| (place.x0..place.x1).contains(&p.x) && (place.y0..place.y1).contains(&p.y));
    let nothing = Bounds { x0: f32::MAX, y0: f32::MAX, x1: f32::MIN, y1: f32::MIN };
    let b = all.fold(nothing, |b, p| Bounds {
        x0: b.x0.min(p.x),
        y0: b.y0.min(p.y),
        x1: b.x1.max(p.x),
        y1: b.y1.max(p.y),
    });
    if b.x0 > b.x1 {
        return place;
    }
    let room = ((b.x1 - b.x0).max(b.y1 - b.y0) * 0.2).max(60.0);
    // Never less than the shape of a cell takes: the narrow side is not cut.
    let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    let (w, h) = (b.x1 - b.x0 + room * 2.0, b.y1 - b.y0 + room * 2.0);
    let shape = CELL.0 / CELL.1;
    let (w, h) = (w.max(h * shape), h.max(w / shape));
    Bounds { x0: cx - w / 2.0, y0: cy - h / 2.0, x1: cx + w / 2.0, y1: cy + h / 2.0 }
}

/// The drawing with nothing but what the effects are done to.
fn alone(d: &Drawing, subject: Subject) -> Drawing {
    let mut d = Drawing { plays: false, solo: Vec::new(), ..d.clone() };
    let bare = |l: Layer| Layer { visible: true, opacity: 1.0, blend: Blend::Normal, ..l };
    match subject {
        Subject::Sheet => {}
        Subject::Layer => {
            let layer = d.layers.swap_remove(d.active);
            d.layers = vec![Layer { group: None, ..bare(layer) }];
            (d.active, d.groups, d.effects) = (0, Vec::new(), Vec::new());
        }
        Subject::Group(id) => {
            d.layers.retain(|l| l.group == Some(id));
            d.groups.retain(|g| g.id == id);
            for g in &mut d.groups {
                (g.visible, g.opacity, g.blend) = (true, 1.0, Blend::Normal);
            }
            d.active = 0;
            d.effects.clear();
        }
    }
    d
}

/// The list of effects, in a drawing that `alone` made.
fn subject_of(subject: Subject, d: &mut Drawing) -> &mut Vec<Effect> {
    subject.effects_mut(d)
}

/// Makes the pictures one after the other, until `each` has enough.
fn develop(job: &Job, mut each: impl FnMut(usize, ColorImage) -> bool) -> bool {
    let [w, h] = job.size;
    let still = |d: &Drawing| Stage::still(d, &job.view, w, h);
    let (Some(with), Some(without)) = (still(&job.with), still(&job.without)) else {
        return true;
    };
    // Grain and dots would be too fine to be seen: the picture passes for a part
    // of a sheet, seen closer.
    let lens = Lens {
        scale: job.view.scale.max(0.55),
        origin: pt(0.0, 0.0),
        paper: job.with.paper,
        whole: job.whole,
        seed: job.with.seed,
        clock: Clock { now: 0.4, length: 8.0 },
    };
    let looks = LOOKS.iter().map(|l| (&without, l.effects()));
    let filters = Filter::ALL.iter().map(|f| (&with, vec![Effect::new(*f)]));
    for (i, (from, effects)) in looks.chain(filters).enumerate() {
        let mut picture = from.clone();
        apply(&mut picture, &effects, &lens);
        if let Some(mut sheet) = paper(w, h, job.with.paper).filter(|_| !job.whole) {
            lay(&mut sheet, &picture, 1.0, Blend::Normal, 0..h as usize);
            picture = sheet;
        }
        if !each(i, image(&picture)) {
            return false;
        }
    }
    true
}

fn image(p: &Pixmap) -> ColorImage {
    let size = [p.width() as usize, p.height() as usize];
    ColorImage::from_rgba_premultiplied(size, p.data())
}

/// Something to look at when nothing is drawn yet.
fn example() -> Drawing {
    let mut d = Drawing::with_seed(12);
    for (name, ink, y, bend) in [
        ("Cathedral", [40, 60, 150], 150.0, 7.0),
        ("Coral", [206, 78, 66], 190.0, 6.0),
        ("Splatter", [230, 170, 40], 100.0, 5.0),
    ] {
        let patch = PRESETS.iter().find(|p| p.name == name).map(|p| Arc::new((p.make)()));
        let at = |i: usize| {
            let t = i as f32 / 60.0;
            Sample {
                at: pt(60.0 + t * 360.0, y + (t * bend).sin() * 55.0),
                time: t * 1.5,
                pressure: Some(0.3 + 0.6 * (t * 3.1).sin()),
                sound: 0.3,
            }
        };
        let settings = Settings { ink: Ink::Colour(ink), ..Settings::default() };
        let samples = (0..60).map(at).collect();
        d.draw(Mark {
            settings,
            patch,
            samples,
            centre: pt(240.0, 160.0),
            again: None,
            place: None,
            twin: None,
            import: None,
        });
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_takes_the_place_of_the_others_or_follows_them() {
        let list = wished(&[], &Wish::Add(Filter::Blur));
        let two = wished(&list, &Wish::Add(Filter::Blur));
        assert_ne!(two[0].id, two[1].id);
        let look = LOOKS[0].effects().len();
        assert_eq!(wished(&two, &Wish::Look(0, false)).len(), look);
        assert_eq!(wished(&two, &Wish::Look(0, true)).len(), look + 2);
        assert_eq!(wished(&two, &Wish::Carry(0, 2))[1].id, two[0].id);
    }

    #[test]
    fn the_browser_has_a_picture_for_everything() {
        let d = example();
        let view = View { origin: pt(0.0, 0.0), scale: 0.2, paper: None };
        let with = alone(&d, Subject::Layer);
        let without = with.clone();
        let job = Job { with, without, whole: false, view, size: [96, 64], number: 1 };
        let mut count = 0;
        develop(&job, |i, image| {
            assert_eq!((i, image.resolution()), (count, [96, 64]));
            count += 1;
            true
        });
        assert_eq!(count, LOOKS.len() + Filter::ALL.len());
    }
}
