//! The panel of the layers.

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{
    Align, Align2, Color32, ColorImage, Context, CursorIcon, FontId, Id, Key, Layout, Modifiers,
    Popup, Rangef, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    TextEdit, TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2,
};
use nigredo::film::Stage;
use nigredo::geometry::{Bounds, pt};
use nigredo::live::Pad;
use nigredo::render::View;
use nigredo::{Blend, Colour, Drawing, Effect, Group, Layer, Placed};

use crate::app::App;
use crate::effects::{self, Subject};
use crate::history;
use crate::icons::{self, Icon};
use crate::surface::same;
use crate::theme::{PRESSED, skin};
use crate::toolbar::{COMMAND, item, label, menu_frame, slider};

pub const WIDTH: f32 = 252.0;
const ROW: f32 = 46.0;
const GROUP: f32 = 28.0;
const THUMB: f32 = 38.0;
/// How far the layers of a group are to the right.
const INSET: f32 = 16.0;
const HEAD: f32 = 60.0;
const FOOT: f32 = 34.0;

pub struct Panel {
    pub open: bool,
    /// Shows the history instead of the layers.
    pub history: bool,
    pub past: history::Tab,
    /// What the opacity, the blend mode and the effects are those of.
    on: Subject,
    /// Layers chosen with the active one.
    others: Vec<usize>,
    renaming: Option<Naming>,
    /// What is being carried.
    carried: Option<Row>,
    thumbs: Option<Thumbs>,
    /// The part of the height that the layers have; the effects have the rest.
    share: f32,
    pub effects: effects::Section,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            history: false,
            past: history::Tab::default(),
            on: Subject::Layer,
            others: Vec::new(),
            renaming: None,
            carried: None,
            thumbs: None,
            share: 0.5,
            effects: effects::Section::default(),
        }
    }
}

/// What has a name that can change.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Layer(usize),
    Group(u32),
    /// A version of the history.
    Version(usize),
    /// A scene of the live view.
    Scene(usize),
}

/// A name being typed.
struct Naming {
    what: Named,
    text: String,
    /// In the arrangement rather than in the panel.
    away: bool,
    /// The field has just come, and takes the keyboard.
    fresh: bool,
}

impl Panel {
    /// Whether the keyboard belongs to it.
    pub fn types(&self) -> bool {
        self.renaming.is_some()
    }

    pub fn area(&self, free: Rect) -> Rect {
        free.with_min_x(free.right() - WIDTH)
    }

    /// What is chosen, or the layer if it is a group that is gone.
    pub fn subject(&self, d: &Drawing) -> Subject {
        match self.on {
            Subject::Group(id) if d.group(id).is_none() => Subject::Layer,
            on => on,
        }
    }

    pub fn rename(&mut self, what: Named, name: &str, away: bool) {
        self.renaming = Some(Naming { what, text: name.to_owned(), away, fresh: true });
    }

    /// The chosen layers, from the bottom.
    fn chosen(&self, d: &Drawing) -> Vec<usize> {
        match self.subject(d) {
            Subject::Group(id) => d.members(id),
            Subject::Layer => {
                let all = 0..d.layers.len();
                all.filter(|i| *i == d.active || self.others.contains(i)).collect()
            }
            Subject::Sheet => vec![d.active],
        }
    }
}

/// A line of the list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Group(u32),
    Layer(usize),
}

/// From the top.
fn rows_of(d: &Drawing) -> Vec<Row> {
    let mut out = Vec::new();
    let mut last = None;
    for (i, layer) in d.layers.iter().enumerate().rev() {
        if layer.group != last {
            last = layer.group;
            out.extend(last.map(Row::Group));
        }
        if !d.group_of(layer).is_some_and(|g| g.folded) {
            out.push(Row::Layer(i));
        }
    }
    out
}

/// What a click asks for. Nothing changes while the panel is being drawn.
enum Wish {
    Pick(Subject, usize),
    /// Chooses one more layer, or one less.
    Also(usize),
    /// Up to this one.
    Until(usize),
    Show(Row),
    /// Hides all the others, or shows them again.
    Alone(usize),
    Fold(u32),
    /// Shows it alone, or with those that are already.
    Solo(Pad, bool),
    Lock(usize),
    Blend(Blend),
    /// Where it goes: over that many layers, and in which group.
    Carry(Row, usize, Option<u32>),
    Add,
    Gather,
    Scatter(u32),
    /// Out of its group, and right over it.
    Out(usize),
    Copy,
    Merge,
    Remove,
}

/// The shortcuts of the panel, which work without it.
pub fn keys(app: &mut App, ui: &Ui) {
    let hit = |m, key| ui.input_mut(|i| i.consume_key(m, key));
    if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::G) {
        let d = &app.drawing;
        let id = match app.panel.subject(d) {
            Subject::Group(id) => Some(id),
            _ => d.layers[d.active].group,
        };
        if let Some(id) = id {
            grant(app, Wish::Scatter(id));
        }
    } else if hit(Modifiers::COMMAND, Key::G) {
        (app.panel.open, app.panel.history) = (true, false);
        grant(app, Wish::Gather);
    }
    if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::H) {
        let shown = app.panel.open && app.panel.history;
        (app.panel.open, app.panel.history) = (!shown, true);
    }
    if hit(Modifiers::COMMAND, Key::K) {
        history::keep(app);
    }
    if hit(Modifiers::NONE, Key::F2) {
        (app.panel.open, app.panel.history) = (true, false);
        let d = &app.drawing;
        match app.panel.subject(d) {
            Subject::Group(id) => {
                let name = d.group(id).map(|g| g.name.clone()).unwrap_or_default();
                app.panel.rename(Named::Group(id), &name, false);
            }
            _ => {
                let name = d.layers[d.active].name.clone();
                app.panel.rename(Named::Layer(d.active), &name, false);
            }
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui, free: Rect) {
    let area = app.panel.area(free);
    ui.painter().rect_filled(area, 0.0, skin().panel);
    ui.painter().vline(area.left(), area.y_range(), Stroke::new(1.0, skin().edge));
    // Takes the clicks that fall between its buttons.
    ui.interact(area, ui.scope_id().with("layers"), Sense::click_and_drag());
    let mut wish = None;
    let place = |r: Rect| UiBuilder::new().max_rect(r);
    let row = Layout::left_to_right(Align::Center);

    // A handle between the layers and the effects.
    let least = HEAD + FOOT + ROW;
    let share = (area.height() * app.panel.share).max(least).min(area.height() - 80.0);
    let border = area.top() + share.round();
    let grip = Rect::from_x_y_ranges(area.x_range(), border - 3.0..=border + 4.0);
    let all = area;
    let area = area.with_max_y(border);

    let head = Rect::from_min_size(area.min, vec2(WIDTH, 30.0)).shrink2(vec2(10.0, 0.0));
    let mut head = ui.new_child(place(head).layout(row).id_salt("head"));
    for (name, history, hint) in [
        ("Layers", false, "Layers and effects (Cmd/Ctrl L)"),
        ("History", true, "Steps and versions (Cmd/Ctrl Shift H)"),
    ] {
        let on = app.panel.history == history;
        let ink = if on { skin().text } else { skin().faint };
        let text = RichText::new(name).size(14.0).color(ink);
        let tab = eframe::egui::Label::new(text).selectable(false).sense(Sense::click());
        let tab = head.add(tab).on_hover_text(hint);
        if on {
            let y = area.top() + 28.0;
            head.painter().hline(tab.rect.x_range(), y, Stroke::new(2.0, PRESSED));
        }
        if tab.clicked() {
            app.panel.history = history;
            app.panel.renaming = None;
            app.try_on(None);
        }
        head.add_space(6.0);
    }
    head.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if tool(ui, icons::clear, true).on_hover_text("Close (Cmd/Ctrl L)").clicked() {
            app.panel.open = false;
        }
    });

    if app.panel.history {
        history::show(app, ui, all.with_min_y(all.top() + 32.0));
        return;
    }

    let look = Rect::from_min_size(area.min + vec2(0.0, 30.0), vec2(WIDTH, 28.0));
    let mut look = ui.new_child(place(look.shrink2(vec2(10.0, 0.0))).layout(row).id_salt("look"));
    show_look(app, &mut look, &mut wish);

    let foot = area.with_min_y(area.bottom() - FOOT);
    ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, skin().edge));
    let mut foot = ui.new_child(place(foot.shrink2(vec2(10.0, 0.0))).layout(row).id_salt("foot"));
    let subject = app.panel.subject(&app.drawing);
    let merges = subject == Subject::Layer && can_merge(&app.drawing);
    let several = app.panel.chosen(&app.drawing).len() < app.drawing.layers.len();
    for (icon, hint, on, make) in [
        (icons::plus as Icon, "New layer (Cmd/Ctrl Shift N)", true, Wish::Add),
        (icons::folder, GATHER, subject != Subject::Sheet, Wish::Gather),
        (icons::copy, "Copy the layer or the group", subject != Subject::Sheet, Wish::Copy),
        (icons::merge, MERGE, merges, Wish::Merge),
        (
            icons::bin,
            "Remove what is chosen. Cmd/Ctrl Z brings it back.",
            several && subject != Subject::Sheet,
            Wish::Remove,
        ),
    ] {
        if tool(&mut foot, icon, on).on_hover_text(hint).clicked() && on {
            wish = Some(make);
        }
        foot.add_space(12.0);
    }

    let list = Rect::from_min_max(
        area.min + vec2(1.0, HEAD),
        pos2(area.right(), area.bottom() - FOOT - 1.0),
    );
    let mut list = ui.new_child(place(list).id_salt("list"));
    ScrollArea::vertical().auto_shrink(false).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        rows(app, ui, &mut wish);
        sheet_row(app, ui, &mut wish);
    });
    if let Some(wish) = wish {
        grant(app, wish);
    }

    effects::show(app, ui, all.with_min_y(border));
    let hit = ui.interact(grip, ui.scope_id().with("layers and effects"), Sense::drag());
    if hit.hovered() || hit.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        ui.painter().hline(grip.x_range(), border, Stroke::new(2.0, PRESSED));
    }
    if let Some(at) = hit.interact_pointer_pos().filter(|_| hit.dragged()) {
        app.panel.share = ((at.y - all.top()) / all.height()).clamp(0.15, 0.9);
    }
}

/// How the layer or the group lies on what is under it.
fn show_look(app: &mut App, ui: &mut Ui, wish: &mut Option<Wish>) {
    let subject = app.panel.subject(&app.drawing);
    let d = &app.drawing;
    let (blend, mut opacity) = match subject {
        Subject::Layer => (d.layers[d.active].blend, d.layers[d.active].opacity),
        Subject::Group(id) => d.group(id).map_or((Blend::Normal, 1.0), |g| (g.blend, g.opacity)),
        Subject::Sheet => {
            ui.label(
                RichText::new("The sheet, with all its layers").size(11.5).color(skin().faint),
            );
            return;
        }
    };
    let text = RichText::new(format!("{} \u{23f7}", blend.name())).size(11.5).color(skin().text);
    let button = ui.add_sized(
        vec2(76.0, 20.0),
        eframe::egui::Label::new(text).selectable(false).sense(Sense::click()),
    );
    let hint = "How it mixes with what is under it";
    Popup::menu(&button.on_hover_text(hint)).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for b in Blend::ALL {
            if item(ui, icons::layers, b.name(), "", Some(b == blend)).clicked() {
                *wish = Some(Wish::Blend(b));
            }
        }
    });
    let before = opacity;
    slider(ui, 100.0, &mut opacity, 0.0..=1.0);
    label(ui, &format!("{:.0} %", opacity * 100.0));
    if opacity != before {
        app.hold(icons::layers, "Opacity", &subject.name(&app.drawing));
        let d = &mut app.drawing;
        match subject {
            Subject::Group(id) => {
                d.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.opacity = opacity);
            }
            _ => d.layers[d.active].opacity = opacity,
        }
        app.redraw_layers();
    }
}

const MERGE: &str = "Merge with the layer under it. Both have to be Normal, at 100 %, \
                     without effects, in the same group, and the upper one without erasing.";
const GATHER: &str = "Group the chosen layers (Cmd/Ctrl G). \
                      Shift or Cmd/Ctrl click chooses several.";

/// A small picture of a layer, if it is ready.
pub fn thumb(app: &mut App, ctx: &Context, i: usize) -> Option<eframe::egui::TextureId> {
    let place = app.place();
    let thumbs = app.panel.thumbs.get_or_insert_with(|| Thumbs::new(ctx.clone()));
    thumbs.receive(ctx);
    let found = thumbs.of(&app.drawing, &app.drawing.layers[i], place).map(TextureHandle::id);
    let live: Vec<&[Placed]> = app.drawing.layers.iter().map(|l| &l.marks[..]).collect();
    thumbs.tidy(&live);
    found
}

/// Whether merging with the layer under it changes nothing to the drawing.
fn can_merge(d: &Drawing) -> bool {
    let Some(under) = d.active.checked_sub(1) else {
        return false;
    };
    let (low, high) = (&d.layers[under], &d.layers[d.active]);
    low.clips == high.clips
        && low.group == high.group
        && low.lanes.is_empty()
        && high.lanes.is_empty()
        && low.is_plain()
        && high.is_plain()
        && !high.erases()
        && low.visible
        && high.visible
}

/// Where a name is typed, if it is this one. Returns whether it is.
pub fn name_field(app: &mut App, ui: &mut Ui, what: Named, away: bool, r: Rect) -> bool {
    let Some(naming) = &mut app.panel.renaming else {
        return false;
    };
    if naming.what != what || naming.away != away {
        return false;
    }
    let edit = TextEdit::singleline(&mut naming.text).font(FontId::proportional(13.0));
    // Apart, for the rows around it to stay where they are.
    let mut own = ui.new_child(UiBuilder::new().max_rect(r).id_salt("name"));
    let edit = own.put(r, edit.desired_width(r.width()).margin(vec2(3.0, 1.0)));
    if std::mem::take(&mut naming.fresh) {
        edit.request_focus();
        // All of it, for the new name to take its place.
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), edit.id) {
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(naming.text.chars().count()));
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), edit.id);
        }
        return true;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        app.panel.renaming = None;
    } else if edit.lost_focus() || !edit.has_focus() {
        let name = naming.text.trim().to_owned();
        app.panel.renaming = None;
        let d = &app.drawing;
        let old = match what {
            Named::Layer(i) => d.layers.get(i).map(|l| &l.name),
            Named::Group(id) => d.group(id).map(|g| &g.name),
            Named::Version(k) => app.files.versions().get(k).map(|v| &v.name),
            Named::Scene(i) => d.scenes.get(i).map(|s| &s.name),
        };
        if let Named::Version(k) = what {
            if !name.is_empty() {
                app.files.rename_version(k, name);
            }
        } else if !name.is_empty()
            && let Some(old) = old.filter(|old| **old != name).cloned()
        {
            app.remember_on(icons::rename, "Rename", &old);
            let d = &mut app.drawing;
            match what {
                Named::Version(_) => {}
                Named::Scene(i) => d.scenes[i].name = name,
                Named::Layer(i) => d.layers[i].name = name,
                Named::Group(id) => {
                    d.groups
                        .iter_mut()
                        .filter(|g| g.id == id)
                        .for_each(|g| g.name.clone_from(&name));
                }
            }
        }
    }
    true
}

/// Under all the layers, what is done to all of them together.
fn sheet_row(app: &App, ui: &mut Ui, wish: &mut Option<Wish>) {
    let (r, hit) = ui.allocate_exact_size(vec2(WIDTH - 1.0, 32.0), Sense::click());
    if app.panel.subject(&app.drawing) == Subject::Sheet {
        ui.painter().rect_filled(r, 0.0, skin().picked);
    } else if hit.hovered() {
        ui.painter().rect_filled(r, 0.0, skin().hover);
    }
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, skin().line));
    let middle = r.center().y;
    let icon = Rect::from_center_size(pos2(r.left() + 17.0, middle), vec2(18.0, 18.0));
    icons::sheet(ui.painter(), icon, skin().text);
    let at = pos2(r.left() + 34.0, middle);
    let font = FontId::proportional(13.0);
    ui.painter().text(at, Align2::LEFT_CENTER, "Whole sheet", font, skin().text);
    badge(ui, r, &app.drawing.effects);
    if hit.on_hover_text("Its effects are done last, on all the layers and the paper").clicked() {
        *wish = Some(Wish::Pick(Subject::Sheet, app.drawing.active));
    }
}

/// How many effects there are, at the right of a row.
fn badge(ui: &Ui, r: Rect, list: &[Effect]) {
    let on = list.iter().filter(|e| !e.off).count();
    if on == 0 {
        return;
    }
    let p = ui.painter();
    let middle = r.center().y;
    let icon = Rect::from_center_size(pos2(r.right() - 38.0, middle), vec2(14.0, 14.0));
    icons::effects(p, icon, skin().faint);
    let font = FontId::proportional(10.5);
    let at = pos2(r.right() - 48.0, middle);
    p.text(at, Align2::RIGHT_CENTER, on.to_string(), font, skin().faint);
}

pub fn fold_mark(ui: &Ui, c: eframe::egui::Pos2, folded: bool, ink: Color32) {
    let tip = if folded {
        [vec2(-2.5, -4.0), vec2(3.5, 0.0), vec2(-2.5, 4.0)]
    } else {
        [vec2(-4.0, -2.5), vec2(4.0, -2.5), vec2(0.0, 3.5)]
    };
    let shape = Shape::convex_polygon(tip.map(|v| c + v).to_vec(), ink, Stroke::NONE);
    ui.painter().add(shape);
}

fn eye(ui: &mut Ui, r: Rect, hit: &Response, open: bool, ink: Color32) -> bool {
    let eye = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(26.0, r.height()));
    let eye_hit = ui.interact(eye, hit.id.with("eye"), Sense::click());
    let picture = if open { icons::eye } else { icons::shut };
    picture(ui.painter(), Rect::from_center_size(eye.center(), vec2(18.0, 18.0)), ink);
    eye_hit.on_hover_text("Show or hide. Alt: only this layer").clicked()
}

/// The S that shows something alone. Says whether it was clicked, and whether it joins
/// what is seen alone already.
pub fn solo(ui: &Ui, c: eframe::egui::Pos2, id: Id, on: bool, seen: bool) -> Option<bool> {
    let r = Rect::from_center_size(c, vec2(16.0, 16.0));
    let hit = ui.interact(r.expand(2.0), id, Sense::click());
    if seen || on || hit.hovered() {
        let (fill, ink) = match (on, hit.hovered()) {
            (true, _) => (skin().gold, Color32::from_gray(24)),
            (_, true) => (skin().lifted, skin().lit),
            _ => (skin().key, skin().dim),
        };
        ui.painter().rect_filled(r, 3.0, fill);
        ui.painter().text(c, Align2::CENTER_CENTER, "S", FontId::proportional(11.0), ink);
    }
    let hint = "Solo: only this one is seen. Shift: with those that are already";
    let clicked = hit.on_hover_text(hint).clicked();
    clicked.then(|| ui.input(|i| i.modifiers.shift || i.modifiers.command))
}

fn rows(app: &mut App, ui: &mut Ui, wish: &mut Option<Wish>) {
    let list = rows_of(&app.drawing);
    let mut places = Vec::with_capacity(list.len());
    let mut let_go = false;
    for row in &list {
        let (r, hit) = match *row {
            Row::Group(id) => group_row(app, ui, id, wish),
            Row::Layer(i) => layer_row(app, ui, i, wish),
        };
        if hit.drag_started() && app.panel.renaming.is_none() {
            app.panel.carried = Some(*row);
        }
        let_go |= app.panel.carried == Some(*row) && hit.drag_stopped();
        places.push((*row, r));
    }
    if let Some(row) = app.panel.carried {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let at = ui.input(|i| i.pointer.latest_pos());
        if let Some((under, group, mark)) = at.and_then(|at| gap(&app.drawing, &places, row, at.y))
        {
            let line = Stroke::new(3.0, PRESSED);
            let p = ui.ctx().debug_painter().with_clip_rect(ui.clip_rect());
            match mark {
                Mark::Line(x, y) => {
                    p.hline(x, y, line);
                }
                Mark::Into(r) => {
                    p.rect_stroke(r, 0.0, line, StrokeKind::Inside);
                }
            }
            if let_go {
                *wish = Some(Wish::Carry(row, under, group));
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            app.panel.carried = None;
        }
    }
    let thumbs = app.panel.thumbs.get_or_insert_with(|| Thumbs::new(ui.ctx().clone()));
    let live: Vec<&[Placed]> = app.drawing.layers.iter().map(|l| &l.marks[..]).collect();
    thumbs.tidy(&live);
}

/// Shows where something would fall.
enum Mark {
    Line(Rangef, f32),
    Into(Rect),
}

/// Where a row that is let go at this height falls: over how many layers, and in
/// which group.
fn gap(
    d: &Drawing,
    places: &[(Row, Rect)],
    row: Row,
    y: f32,
) -> Option<(usize, Option<u32>, Mark)> {
    let (first, last) = (places.first()?, places.last()?);
    let wide = first.1.x_range();
    if y > last.1.bottom() {
        return Some((0, None, Mark::Line(wide, last.1.bottom())));
    }
    let (over, r) = places.iter().find(|(_, r)| y < r.bottom())?;
    let high = y < r.center().y;
    let ends = |id: u32| {
        let all = d.members(id);
        Some((*all.first()?, *all.last()?))
    };
    let whole = |id: u32| {
        // A group goes over or under another one, never in it.
        let mut all = places.iter().filter(|(row, _)| match row {
            Row::Group(g) => *g == id,
            Row::Layer(i) => d.layers[*i].group == Some(id),
        });
        let (first, last) = (all.next()?.1, all.next_back().map(|p| p.1));
        let span = Rect::from_min_max(first.min, last.unwrap_or(first).max);
        let (low, top) = ends(id)?;
        Some(if y < span.center().y {
            (top + 1, None, Mark::Line(wide, span.top()))
        } else {
            (low, None, Mark::Line(wide, span.bottom()))
        })
    };
    match (*over, row) {
        (Row::Group(id), Row::Group(_)) => whole(id),
        (Row::Layer(i), Row::Group(_)) if d.layers[i].group.is_some() => whole(d.layers[i].group?),
        (Row::Group(id), Row::Layer(_)) => {
            let (_, top) = ends(id)?;
            Some(if y < r.top() + r.height() * 0.3 {
                (top + 1, None, Mark::Line(wide, r.top()))
            } else {
                (top + 1, Some(id), Mark::Into(*r))
            })
        }
        (Row::Layer(i), _) => {
            let group = d.layers[i].group;
            let inset = if group.is_some() { INSET } else { 0.0 };
            let x = Rangef::new(wide.min + inset, wide.max);
            let (under, y) = if high { (i + 1, r.top()) } else { (i, r.bottom()) };
            Some((under, group, Mark::Line(x, y)))
        }
    }
}

fn group_row(app: &mut App, ui: &mut Ui, id: u32, wish: &mut Option<Wish>) -> (Rect, Response) {
    let (r, hit) = ui.allocate_exact_size(vec2(WIDTH - 1.0, GROUP), Sense::click_and_drag());
    let active = app.panel.subject(&app.drawing) == Subject::Group(id);
    let Some(group) = app.drawing.group(id).cloned() else {
        return (r, hit);
    };
    let members = app.drawing.members(id);
    let ink = if group.visible { skin().text } else { skin().faint };
    if active || app.panel.carried == Some(Row::Group(id)) {
        ui.painter().rect_filled(r, 0.0, skin().picked);
    } else {
        ui.painter().rect_filled(r, 0.0, skin().strip);
    }
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, skin().line));
    if eye(ui, r, &hit, group.visible, ink) {
        *wish = Some(Wish::Show(Row::Group(id)));
    }
    let fold = Rect::from_center_size(pos2(r.left() + 41.0, r.center().y), vec2(18.0, GROUP));
    let turn = ui.interact(fold, hit.id.with("fold"), Sense::click());
    fold_mark(ui, fold.center(), group.folded, if turn.hovered() { skin().lit } else { ink });
    if turn.clicked() {
        *wish = Some(Wish::Fold(id));
    }
    let words = Rect::from_min_max(
        pos2(r.left() + 54.0, r.top() + 4.0),
        pos2(r.right() - 62.0, r.bottom() - 4.0),
    );
    if !name_field(app, ui, Named::Group(id), false, words) {
        let p = ui.painter().with_clip_rect(words.expand2(vec2(0.0, 4.0)));
        let font = FontId::proportional(13.0);
        let name = p.text(words.left_center(), Align2::LEFT_CENTER, &group.name, font, ink);
        let count = FontId::proportional(10.5);
        let at = name.right_center() + vec2(7.0, 0.5);
        p.text(at, Align2::LEFT_CENTER, members.len().to_string(), count, skin().faint);
    }
    badge(ui, r, &group.effects);
    let on = app.drawing.solo.contains(&Pad::Group(id));
    let c = pos2(r.right() - 15.0, r.center().y);
    if let Some(more) = solo(ui, c, hit.id.with("solo"), on, hit.contains_pointer()) {
        *wish = Some(Wish::Solo(Pad::Group(id), more));
    }
    if hit.double_clicked() {
        app.panel.rename(Named::Group(id), &group.name, false);
    } else if hit.clicked() || hit.secondary_clicked() {
        // Drawing goes on in it, on the layer that was active or on the top one.
        let top = members.last().copied().unwrap_or(app.drawing.active);
        let i = if members.contains(&app.drawing.active) { app.drawing.active } else { top };
        *wish = Some(Wish::Pick(Subject::Group(id), i));
    }
    let all = members.len() == app.drawing.layers.len();
    Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if item(ui, icons::rename, "Rename", "F2", None).clicked() {
            app.panel.rename(Named::Group(id), &group.name, false);
        }
        if item(ui, icons::folder, "Ungroup", "", None).clicked() {
            *wish = Some(Wish::Scatter(id));
        }
        if item(ui, icons::copy, "Copy the group", "", None).clicked() {
            *wish = Some(Wish::Copy);
        }
        effects::menu(app, ui);
        if !all && item(ui, icons::bin, "Remove the group and its layers", "", None).clicked() {
            *wish = Some(Wish::Remove);
        }
    });
    (r, hit)
}

fn layer_row(app: &mut App, ui: &mut Ui, i: usize, wish: &mut Option<Wish>) -> (Rect, Response) {
    let place = app.place();
    let (r, hit) = ui.allocate_exact_size(vec2(WIDTH - 1.0, ROW), Sense::click_and_drag());
    let layer = &app.drawing.layers[i];
    let subject = app.panel.subject(&app.drawing);
    let active = i == app.drawing.active;
    let inset = if layer.group.is_some() { INSET } else { 0.0 };
    let ink = if app.drawing.shows(layer) { skin().text } else { skin().faint };
    let chosen = subject == Subject::Layer && (active || app.panel.others.contains(&i));
    if chosen || app.panel.carried == Some(Row::Layer(i)) {
        ui.painter().rect_filled(r, 0.0, skin().picked);
    }
    if active {
        // Where the hand draws, whatever the effects are those of.
        ui.painter().rect_filled(r.with_max_x(r.left() + 3.0), 0.0, PRESSED);
    }
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, skin().line));
    let (visible, locked, name) = (layer.visible, layer.locked, layer.name.clone());
    if eye(ui, r, &hit, visible, ink) {
        let alone = ui.input(|i| i.modifiers.alt);
        *wish = Some(if alone { Wish::Alone(i) } else { Wish::Show(Row::Layer(i)) });
    }

    let left = r.left() + inset;
    let shape = crate::sheet::size(place);
    let frame = Rect::from_min_size(pos2(left + 34.0, r.top() + 4.0), vec2(THUMB, THUMB));
    let small = crate::sheet::fit(shape, frame);
    let [red, green, blue] = app.drawing.paper;
    ui.painter().rect_filled(small, 0.0, Color32::from_rgb(red, green, blue));
    let thumbs = app.panel.thumbs.get_or_insert_with(|| Thumbs::new(ui.ctx().clone()));
    thumbs.receive(ui.ctx());
    if let Some(texture) = thumbs.of(&app.drawing, layer, place) {
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), small, whole, Color32::WHITE);
    }
    ui.painter().rect_stroke(small, 0.0, Stroke::new(1.0, skin().edge), StrokeKind::Outside);

    let words = Rect::from_min_max(
        pos2(left + 82.0, r.top() + 6.0),
        pos2(r.right() - 28.0, r.bottom() - 5.0),
    );
    let field = words.with_max_y(words.top() + 20.0);
    if !name_field(app, ui, Named::Layer(i), false, field) {
        let layer = &app.drawing.layers[i];
        let p = ui.painter().with_clip_rect(words.expand2(vec2(0.0, 6.0)));
        p.text(words.left_top(), Align2::LEFT_TOP, &name, FontId::proportional(13.0), ink);
        let mut about = match layer.marks.len() {
            1 => "1 mark".to_owned(),
            n => format!("{n} marks"),
        };
        if layer.blend != Blend::Normal {
            about += &format!(", {}", layer.blend.name().to_lowercase());
        }
        if layer.opacity < 1.0 {
            about += &format!(", {:.0} %", layer.opacity * 100.0);
        }
        let font = FontId::proportional(10.5);
        p.text(words.left_bottom(), Align2::LEFT_BOTTOM, about, font, skin().faint);
        badge(ui, r, &layer.effects);
    }

    let half = vec2(24.0, ROW / 2.0);
    let lock = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y + ROW / 4.0), half);
    let lock_hit = ui.interact(lock, hit.id.with("lock"), Sense::click());
    let pad = Pad::Layer(app.drawing.layers[i].id);
    let c = pos2(lock.center().x, r.center().y - ROW / 4.0 + 2.0);
    let on = app.drawing.solo.contains(&pad);
    if let Some(more) = solo(ui, c, hit.id.with("solo"), on, hit.contains_pointer()) {
        *wish = Some(Wish::Solo(pad, more));
    }
    if locked || lock_hit.hovered() || hit.hovered() {
        let picture = if locked { icons::locked } else { icons::unlocked };
        let ink = if locked { skin().text } else { skin().faint };
        picture(ui.painter(), Rect::from_center_size(lock.center(), vec2(16.0, 16.0)), ink);
    }
    if lock_hit.on_hover_text("Lock: nothing can be drawn on it").clicked() {
        *wish = Some(Wish::Lock(i));
    }

    let keys = ui.input(|i| i.modifiers);
    if hit.double_clicked() {
        app.panel.rename(Named::Layer(i), &name, false);
    } else if hit.clicked() {
        *wish = Some(if keys.shift {
            Wish::Until(i)
        } else if keys.command {
            Wish::Also(i)
        } else {
            Wish::Pick(Subject::Layer, i)
        });
    } else if hit.secondary_clicked() && !chosen {
        *wish = Some(Wish::Pick(Subject::Layer, i));
    }
    Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let key = |k: &str| format!("{COMMAND} {k}");
        if item(ui, icons::rename, "Rename", "F2", None).clicked() {
            app.panel.rename(Named::Layer(i), &name, false);
        }
        if item(ui, icons::folder, "Group", &key("G"), None).clicked() {
            *wish = Some(Wish::Gather);
        }
        if inset > 0.0 && item(ui, icons::folder, "Out of the group", "", None).clicked() {
            *wish = Some(Wish::Out(i));
        }
        if item(ui, icons::copy, "Copy the layer", "", None).clicked() {
            *wish = Some(Wish::Copy);
        }
        if let Some(film) = app.imported(i) {
            if item(ui, icons::picture, "Fit in the sheet", "", None).clicked() {
                app.fit_imports(i, false);
            }
            if item(ui, icons::picture, "Fill the sheet", "", None).clicked() {
                app.fit_imports(i, true);
            }
            if let Some(fits) = film {
                let hint = "a whole number of times";
                if item(ui, icons::note, "Video in time with the loop", hint, Some(fits)).clicked()
                {
                    app.time_imports(i, !fits);
                }
            }
        }
        effects::menu(app, ui);
        if app.drawing.layers.len() > 1 && item(ui, icons::bin, "Remove", "", None).clicked() {
            *wish = Some(Wish::Remove);
        }
    });
    (r, hit)
}

fn grant(app: &mut App, wish: Wish) {
    let active = app.drawing.active;
    // What only concerns the panel is no step for undo.
    match wish {
        Wish::Pick(subject, i) => {
            app.panel.on = subject;
            app.panel.others.clear();
            app.choose_layer(i);
            return;
        }
        Wish::Also(i) => {
            app.panel.on = Subject::Layer;
            let others = &mut app.panel.others;
            if i == active {
                if let Some(next) = others.pop() {
                    app.choose_layer(next);
                }
            } else if others.contains(&i) {
                others.retain(|o| *o != i);
            } else {
                others.push(i);
            }
            return;
        }
        Wish::Until(i) => {
            app.panel.on = Subject::Layer;
            app.panel.others = (i.min(active)..=i.max(active)).filter(|o| *o != active).collect();
            return;
        }
        Wish::Solo(pad, more) => {
            app.toggle_solo(pad, more);
            return;
        }
        Wish::Fold(id) => {
            let mut groups = app.drawing.groups.iter_mut();
            if let Some(g) = groups.find(|g| g.id == id) {
                g.folded ^= true;
            }
            return;
        }
        _ => {}
    }
    let mut chosen = app.panel.chosen(&app.drawing);
    let subject = app.panel.subject(&app.drawing);
    let (icon, text): (Icon, String) = match &wish {
        Wish::Show(_) | Wish::Alone(_) => (icons::eye, "Show or hide".into()),
        Wish::Lock(_) => (icons::locked, "Lock or unlock".into()),
        Wish::Blend(b) => (icons::layers, format!("Mode {}", b.name())),
        Wish::Carry(..) | Wish::Out(_) => (icons::layers, "Move".into()),
        Wish::Add => (icons::plus, "New layer".into()),
        Wish::Gather => (icons::folder, "Group".into()),
        Wish::Scatter(_) => (icons::folder, "Ungroup".into()),
        Wish::Copy => (icons::copy, "Copy".into()),
        Wish::Merge => (icons::merge, "Merge down".into()),
        Wish::Remove => (icons::bin, "Remove".into()),
        // They left already.
        Wish::Pick(..) | Wish::Also(_) | Wish::Until(_) | Wish::Fold(_) | Wish::Solo(..) => return,
    };
    let row = |row: &Row| match *row {
        Row::Layer(i) => app.drawing.layers[i].name.clone(),
        Row::Group(id) => Subject::Group(id).name(&app.drawing),
    };
    let on = match &wish {
        Wish::Show(r) | Wish::Carry(r, ..) => row(r),
        Wish::Alone(i) | Wish::Lock(i) | Wish::Out(i) => row(&Row::Layer(*i)),
        Wish::Scatter(id) => row(&Row::Group(*id)),
        Wish::Add => String::new(),
        _ if subject == Subject::Layer && chosen.len() > 1 => format!("{} layers", chosen.len()),
        _ => subject.name(&app.drawing),
    };
    app.remember_on(icon, text, &on);
    app.settle();
    let d = &mut app.drawing;
    match wish {
        Wish::Pick(..) | Wish::Also(_) | Wish::Until(_) | Wish::Fold(_) | Wish::Solo(..) => {}
        Wish::Show(Row::Layer(i)) => d.layers[i].visible ^= true,
        Wish::Show(Row::Group(id)) => {
            d.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.visible ^= true);
        }
        Wish::Alone(i) => alone(d, i),
        Wish::Lock(i) => d.layers[i].locked ^= true,
        Wish::Blend(blend) => match subject {
            Subject::Group(id) => {
                d.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.blend = blend);
            }
            _ => chosen.iter().for_each(|i| d.layers[*i].blend = blend),
        },
        Wish::Carry(row, under, group) => {
            app.panel.carried = None;
            app.panel.others.clear();
            match row {
                Row::Group(id) => d.carry(&d.members(id), under, None),
                Row::Layer(i) => {
                    if !chosen.contains(&i) || subject != Subject::Layer {
                        chosen = vec![i];
                        app.panel.on = Subject::Layer;
                        d.active = i;
                    }
                    d.carry(&chosen, under, Some(group));
                }
            }
        }
        Wish::Add => {
            app.panel.on = Subject::Layer;
            app.panel.others.clear();
            app.add_layer();
            return;
        }
        Wish::Gather => {
            let id = d.gather(&chosen);
            let name = d.group(id).map(|g| g.name.clone()).unwrap_or_default();
            app.panel.on = Subject::Group(id);
            app.panel.others.clear();
            app.panel.rename(Named::Group(id), &name, false);
        }
        Wish::Scatter(id) => {
            d.layers.iter_mut().filter(|l| l.group == Some(id)).for_each(|l| l.group = None);
            d.tidy_groups();
            app.panel.on = Subject::Layer;
        }
        Wish::Out(i) => {
            if let Some(top) = d.layers[i].group.and_then(|g| d.members(g).pop()) {
                d.carry(&[i], top + 1, Some(None));
            }
        }
        Wish::Copy => {
            let above = chosen.last().map_or(d.layers.len(), |i| i + 1);
            let mut copies: Vec<Layer> = chosen.iter().map(|i| d.layers[*i].clone()).collect();
            copies.iter_mut().for_each(|l| l.locked = false);
            if let Subject::Group(id) = subject
                && let Some(group) = d.group(id).cloned()
            {
                let free = d.groups.iter().map(|g| g.id + 1).max().unwrap_or(1);
                let name = format!("{} copy", group.name);
                d.groups.push(Group { id: free, name, ..group });
                copies.iter_mut().for_each(|l| l.group = Some(free));
                app.panel.on = Subject::Group(free);
            } else {
                copies.iter_mut().for_each(|l| l.name += " copy");
            }
            d.active = above + copies.len() - 1;
            d.layers.splice(above..above, copies);
            d.tidy_groups();
            app.panel.others.clear();
        }
        Wish::Merge => {
            let above = d.layers.remove(active);
            d.active -= 1;
            d.layers[active - 1].marks.extend(above.marks);
        }
        Wish::Remove => {
            let mut i = 0;
            d.layers.retain(|_| {
                i += 1;
                !chosen.contains(&(i - 1))
            });
            let under = chosen.iter().filter(|i| **i < active).count();
            d.active = (active - under).min(d.layers.len() - 1);
            d.tidy_groups();
            app.panel.on = Subject::Layer;
            app.panel.others.clear();
        }
    }
    app.redraw_layers();
}

/// Hides all the other layers, or shows them again.
pub fn alone(d: &mut Drawing, i: usize) {
    let alone = d.layers.iter().enumerate().all(|(k, l)| l.visible == (k == i));
    d.layers.iter_mut().enumerate().for_each(|(k, l)| l.visible = alone || k == i);
    let mine = d.layers[i].group;
    d.groups.iter_mut().filter(|g| Some(g.id) == mine).for_each(|g| g.visible = true);
}

/// A small button with an icon.
fn tool(ui: &mut Ui, icon: Icon, on: bool) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if on && hit.hovered() {
        ui.painter().rect_filled(r, 3.0, skin().hover);
    }
    icon(ui.painter(), r.shrink(3.0), if on { skin().text } else { skin().off });
    hit
}

struct Job {
    marks: Vec<Placed>,
    drawing: Drawing,
    view: View,
    size: [u32; 2],
    of: (u64, Colour, Bounds),
}

struct Thumb {
    marks: Vec<Placed>,
    of: (u64, Colour, Bounds),
    texture: TextureHandle,
}

/// Small pictures of the layers, drawn on another thread.
struct Thumbs {
    jobs: Sender<Job>,
    done: Receiver<(Job, ColorImage)>,
    busy: bool,
    list: Vec<Thumb>,
}

impl Thumbs {
    fn new(ctx: Context) -> Self {
        let (jobs, todo) = channel::<Job>();
        let (ready, done) = channel();
        // Ends when the panel is dropped, which closes the channel.
        std::thread::spawn(move || {
            while let Ok(job) = todo.recv() {
                let [w, h] = job.size;
                let image = match Stage::still(&job.drawing, &job.view, w, h) {
                    Some(p) => {
                        ColorImage::from_rgba_premultiplied([w as usize, h as usize], p.data())
                    }
                    None => ColorImage::filled([1, 1], Color32::TRANSPARENT),
                };
                if ready.send((job, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { jobs, done, busy: false, list: Vec::new() }
    }

    fn receive(&mut self, ctx: &Context) {
        for (job, image) in self.done.try_iter() {
            self.busy = false;
            let texture = ctx.load_texture("layer", image, TextureOptions::LINEAR);
            self.list.push(Thumb { marks: job.marks, of: job.of, texture });
        }
    }

    /// The picture of a layer, or the last one it had while it is being drawn.
    fn of(&mut self, drawing: &Drawing, layer: &Layer, place: Bounds) -> Option<&TextureHandle> {
        if layer.marks.is_empty() {
            return None;
        }
        let of = (drawing.seed, drawing.paper, place);
        let found = self.list.iter().position(|t| t.of == of && same(&t.marks, &layer.marks));
        if found.is_none() && !self.busy {
            let shown = Layer {
                visible: true,
                opacity: 1.0,
                effects: Vec::new(),
                group: None,
                ..layer.clone()
            };
            let only = Drawing {
                solo: Vec::new(),
                layers: vec![Layer { blend: Blend::Normal, ..shown }],
                active: 0,
                groups: Vec::new(),
                effects: Vec::new(),
                // As it is at rest, whatever the film shows now.
                plays: false,
                ..drawing.clone()
            };
            // Twice as fine as the row, for sharp screens.
            let sides = crate::sheet::size(place);
            let scale = THUMB * 2.0 / sides.max_elem();
            let size = [sides.x, sides.y].map(|v| ((v * scale).round() as u32).max(1));
            let view = View { origin: pt(place.x0, place.y0), scale, paper: None };
            let marks = layer.marks.clone();
            self.busy = self.jobs.send(Job { marks, drawing: only, view, size, of }).is_ok();
        }
        // Until then, a picture of most of the same marks.
        let near = || self.list.iter().rposition(|t| t.marks[0].id == layer.marks[0].id);
        found.or_else(near).map(|i| &self.list[i].texture)
    }

    /// Forgets the pictures of layers that are gone, but the latest.
    fn tidy(&mut self, live: &[&[Placed]]) {
        if self.list.len() > live.len() + 8 {
            let latest = self.list.len() - 2;
            let mut i = 0;
            self.list.retain(|t| {
                i += 1;
                i > latest || live.iter().any(|m| same(&t.marks, m))
            });
        }
    }
}
