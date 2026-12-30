//! The arrangement: the layers in time, and the lines that their knobs follow.
//!
//! It lies on the same dark table as the rack. A clip is a strip of the paper with
//! the drawing on it, whose ends are cut the way the layer comes and goes. A line
//! is a cable, held by jacks.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Color32, CursorIcon, DragValue, FontId, Id, Key, Layout, Mesh, Modifiers,
    Painter, Popup, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};
use nigredo::chance::hash;
use nigredo::live::Pad;
use nigredo::patch::Kind;
use nigredo::timeline::SHORTEST;
use nigredo::track::Track;
use nigredo::{Clip, Drawing, Filter, Lane, Target, Transition, Way};

use crate::app::App;
use crate::icons::{self, Icon};
use crate::layers::{self, Named};
use crate::rack;
use crate::theme::{self, PRESSED, SCREEN, skin};
use crate::toolbar::{COMMAND, item, label, menu_frame};

const HEAD: f32 = 32.0;
const NUMBERS: f32 = 18.0;
const SCRUB: f32 = 15.0;
/// The width of the headers, on the left.
const SIDE: f32 = 206.0;
/// The top of a clip, where its name is.
const TITLE: f32 = 17.0;
const OPEN: f32 = 84.0;
const FOLDED: f32 = 24.0;
const SOUND: f32 = 38.0;

/// The colour of a cable that carries a control.
const CABLE: Color32 = Color32::from_rgb(62, 142, 204);

pub struct Arrange {
    pub open: bool,
    height: f32,
    /// Points for a second, or nothing until the film was fitted in the window.
    zoom: Option<f32>,
    /// The film has grown out of sight.
    pub fit: bool,
    /// The second at the left edge.
    left: f32,
    /// Shows the lines rather than the pictures.
    lines: bool,
    folded: HashSet<usize>,
    /// The module and the knob whose line each layer shows.
    shown: HashMap<usize, Target>,
    /// The layer and the place of the clip that is worked on.
    clip: Option<(usize, usize)>,
    hold: Option<Hold>,
    /// The picture of the music, twenty parts for a second.
    outline: Option<(Arc<Track>, Vec<f32>)>,
}

impl Arrange {
    /// Shows the line of a knob.
    pub fn follow(&mut self, layer: usize, target: Target) {
        self.lines = true;
        self.folded.remove(&layer);
        self.shown.insert(layer, target);
    }
}

impl Default for Arrange {
    fn default() -> Self {
        Self {
            open: false,
            height: 330.0,
            zoom: None,
            fit: false,
            left: 0.0,
            lines: false,
            folded: HashSet::new(),
            shown: HashMap::new(),
            clip: None,
            hold: None,
            outline: None,
        }
    }
}

/// What the hand holds.
#[derive(Clone)]
struct Hold {
    layer: usize,
    what: Grip,
    /// What was there when it was taken.
    clips: Vec<Clip>,
    clip: Clip,
    /// The second under the hand then.
    at: f32,
    /// Something has already changed, so that undo knows about it.
    moved: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    Clip,
    Start,
    End,
    Enter,
    Leave,
    /// A point of the line.
    Point(Target, usize),
}

/// Seconds to points and back.
#[derive(Clone, Copy)]
struct Scale {
    x: f32,
    zoom: f32,
    left: f32,
    /// The length of a bar.
    bar: f32,
}

impl Scale {
    fn x(&self, second: f32) -> f32 {
        self.x + (second - self.left) * self.zoom
    }

    fn second(&self, x: f32) -> f32 {
        (x - self.x) / self.zoom + self.left
    }

    /// How far apart the lines of the grid are, in bars.
    fn step(&self, room: f32) -> f32 {
        let wide = |bars: &f32| bars * self.bar * self.zoom >= room;
        let steps = [0.0625, 0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
        steps.into_iter().find(wide).unwrap_or(128.0)
    }

    fn snap(&self, second: f32) -> f32 {
        let step = self.step(13.0) * self.bar;
        ((second / step).round() * step).max(0.0)
    }
}

impl Arrange {
    pub fn area(&self, table: Rect) -> Rect {
        let height = self.height.min(table.height() - 120.0);
        table.with_min_y(table.bottom() - height)
    }
}

/// The keys that belong to it while it is seen.
pub fn keys(app: &mut App, ui: &Ui) {
    let hit = |m, key| ui.input_mut(|i| i.consume_key(m, key));
    if hit(Modifiers::NONE, Key::Space) {
        app.toggle_film(ui);
    }
    if hit(Modifiers::COMMAND, Key::D) {
        duplicate(app);
    }
    if hit(Modifiers::COMMAND, Key::E) {
        split(app);
    }
    if hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
        remove(app);
    }
    if hit(Modifiers::NONE, Key::Home) {
        app.seek(0.0);
    }
}

pub fn show(app: &mut App, ui: &mut Ui, table: Rect) {
    let area = app.arrange.area(table);
    ui.painter().rect_filled(area, 0.0, skin().table);
    // Nothing under it may be reached through it.
    ui.interact(area, Id::unique("arrange ground"), Sense::click_and_drag());
    let edge = Rect::from_x_y_ranges(area.x_range(), area.top() - 3.0..=area.top() + 4.0);
    let edge = ui.interact(edge, Id::unique("arrange edge"), Sense::drag());
    if edge.hovered() || edge.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    app.arrange.height = (app.arrange.height - edge.drag_delta().y).clamp(150.0, 2000.0);
    // Undo and the panel of the layers change them too.
    let layers = app.drawing.layers.len();
    let gone = |&(l, c): &(usize, usize)| {
        app.drawing.layers.get(l).is_none_or(|l| c >= l.clips.as_ref().map_or(1, Vec::len))
    };
    if app.arrange.clip.as_ref().is_some_and(gone) {
        app.arrange.clip = None;
    }
    if app.arrange.hold.as_ref().is_some_and(|h| h.layer >= layers && h.layer != SHEET) {
        app.arrange.hold = None;
    }

    let (head, rest) = area.split_top_bottom_at_y(area.top() + HEAD);
    let time = rest.with_min_x(rest.left() + SIDE);
    let zoom = *app.arrange.zoom.get_or_insert(time.width() * 0.94 / app.length);
    let mut scale = Scale { x: time.left(), zoom, left: app.arrange.left, bar: app.music.bar() };
    follow(app, &mut scale, time);
    let (ruler, below) = rest.split_top_bottom_at_y(rest.top() + NUMBERS + SCRUB);
    wheel(app, ui, &mut scale, time);
    show_ruler(app, ui, ruler, time, &mut scale);
    let sound = if app.drawing.excerpt.is_some() { SOUND } else { 0.0 };
    let (tracks, music) = below.split_top_bottom_at_y(below.bottom() - sound);
    let mut list = ui.new_child(UiBuilder::new().max_rect(tracks).id_salt("tracks"));
    list.set_clip_rect(tracks);
    ScrollArea::vertical().auto_shrink(false).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // The layer on top comes first, as in the panel.
        for i in (0..layers).rev() {
            track(app, ui, i, &scale);
        }
        let d = &app.drawing;
        if app.arrange.lines && !(d.lanes.is_empty() && d.effects.is_empty()) {
            sheet(app, ui, &scale);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let add = Rect::from_min_size(r.min + vec2(10.0, 6.0), vec2(88.0, 20.0));
        let hint = format!("A track above the chosen one ({COMMAND} Shift N)");
        if button(ui, add, "+ New layer").on_hover_text(hint).clicked() {
            app.remember_on(icons::plus, "New layer", "");
            app.settle();
            app.add_layer();
        }
    });
    if sound > 0.0 {
        show_sound(app, ui, music, time, &scale);
    }
    // The head comes last: it may change the clips.
    show_head(app, ui, head, &scale);
    let now = app.drawing.clock.now;
    let x = scale.x(now);
    if time.x_range().contains(x) {
        let p = ui.painter();
        p.vline(x, ruler.top() + NUMBERS..=area.bottom(), Stroke::new(1.5, skin().gold));
        // A drop of ink that runs along the ruler.
        let c = pos2(x, ruler.top() + NUMBERS + 4.0);
        let tip = [vec2(-4.4, 1.6), vec2(4.4, 1.6), vec2(0.0, 9.5)].map(|v| c + v);
        p.add(Shape::convex_polygon(tip.to_vec(), skin().gold, Stroke::NONE));
        p.circle_filled(c, 4.7, skin().gold);
    }
    if !ui.input(|i| i.pointer.any_down()) {
        app.arrange.hold = None;
    }
    app.arrange.zoom = Some(scale.zoom);
    app.arrange.left = scale.left;
    if std::mem::take(&mut app.arrange.fit) {
        (app.arrange.zoom, app.arrange.left) = (None, 0.0);
    }
}

/// Turns the page when the film leaves it.
fn follow(app: &App, scale: &mut Scale, time: Rect) {
    let Some(film) = app.film.as_ref().filter(|f| f.runs) else {
        return;
    };
    let x = scale.x(film.now);
    if app.arrange.hold.is_none() && !time.x_range().contains(x) {
        let shown = time.width() / scale.zoom;
        scale.left = if app.length <= shown { 0.0 } else { film.now };
    }
}

/// Scrolls sideways, and zooms around the pointer with a pinch or with Cmd.
fn wheel(app: &App, ui: &Ui, scale: &mut Scale, time: Rect) {
    let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| time.contains(*p)) else {
        return;
    };
    let (turn, by) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
    if by != 1.0 {
        zoom(app, scale, time, at.x, by);
    } else if turn.x != 0.0 {
        scale.left -= turn.x / scale.zoom;
        settle(app, scale, time);
    }
}

fn zoom(app: &App, scale: &mut Scale, time: Rect, x: f32, by: f32) {
    let under = scale.second(x);
    let least = time.width() * 0.4 / app.length.max(1.0);
    scale.zoom = (scale.zoom * by).clamp(least.min(400.0), 800.0);
    scale.left = under - (x - scale.x) / scale.zoom;
    settle(app, scale, time);
}

fn settle(app: &App, scale: &mut Scale, time: Rect) {
    let last = app.length - time.width() * 0.5 / scale.zoom;
    scale.left = scale.left.clamp(0.0, last.max(0.0));
}

fn show_head(app: &mut App, ui: &mut Ui, area: Rect, scale: &Scale) {
    ui.painter().rect_filled(area, 0.0, skin().head);
    let place =
        |r: Rect, layout| UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))).layout(layout);
    let mut row = ui.new_child(place(area, Layout::left_to_right(Align::Center)).id_salt("a head"));
    row.spacing_mut().item_spacing.x = 5.0;
    let look = &mut row.visuals_mut().widgets;
    for w in [&mut look.inactive, &mut look.hovered, &mut look.active] {
        (w.bg_fill, w.weak_bg_fill) = (skin().field, skin().field);
        w.fg_stroke.color = skin().words;
        w.bg_stroke = Stroke::new(1.0, skin().key);
    }
    let ui = &mut row;
    let lines = app.arrange.lines;
    if push(ui, "Automation", lines).on_hover_text("Lines that turn the knobs").clicked() {
        app.arrange.lines = !lines;
    }
    ui.add_space(6.0);
    let Some((layer, clip)) = app.arrange.clip else {
        let hint = if lines {
            "Choose a knob on the left, then click on the track to bend its line"
        } else {
            "Double click on a track adds a clip. Drag its edges to trim it, its beads for a transition"
        };
        words(ui, hint);
        close(app, ui);
        return;
    };
    let Some(mut now) = app.drawing.layers[layer].spans(app.length).get(clip).copied() else {
        return;
    };
    let before = now;
    let mut dragged = false;
    let bar = scale.bar;
    dragged |= transition(ui, "In", &mut now.enter, bar);
    ui.add_space(4.0);
    dragged |= transition(ui, "Out", &mut now.leave, bar);
    ui.add_space(4.0);
    let crosses = push(ui, "Cross into the next clip", false);
    let hint = "Overlaps this clip and the next one, on any track, with the transition of Out";
    let crosses = crosses.on_hover_text(hint).clicked();
    if push(ui, "Split", false).on_hover_text(format!("At the playhead ({COMMAND} E)")).clicked() {
        split(app);
    } else if push(ui, "Copy", false).on_hover_text(format!("{COMMAND} D")).clicked() {
        duplicate(app);
    } else if push(ui, "Remove", false).on_hover_text("Backspace").clicked() {
        remove(app);
    } else if crosses {
        cross(app);
    } else if now != before {
        // A drag of the seconds is one step for undo.
        let id = Id::unique("arrange seconds");
        let going = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if !(dragged && going) {
            let on = app.drawing.layers[layer].name.clone();
            app.remember_on(icons::tracks, "Transition", &on);
        }
        ui.data_mut(|d| d.insert_temp(id, dragged));
        clips_of(app, layer)[clip] = now;
        app.retimed();
    }
    if !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(Id::unique("arrange seconds"), false));
    }
    close(app, ui);
}

fn close(app: &mut App, ui: &mut Ui) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let (r, hit) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
        icons::clear(
            ui.painter(),
            r.shrink(5.0),
            if hit.hovered() { skin().lit } else { skin().words },
        );
        if hit.on_hover_text(format!("Close ({COMMAND} T)")).clicked() {
            app.arrange.open = false;
        }
    });
}

/// Chooses how a clip comes or goes. Returns whether its length is being dragged.
fn transition(ui: &mut Ui, name: &str, t: &mut Transition, bar: f32) -> bool {
    words(ui, name);
    let chosen = push(ui, &format!("{} \u{23f7}", t.way.name()), t.way != Way::Cut);
    Popup::menu(&chosen).frame(menu_frame()).show(|ui| ways(ui, t, bar));
    if t.way.has_side() {
        let arrow = push(ui, t.side.arrow(), false);
        if arrow.on_hover_text("Where it goes").clicked() {
            t.side = t.side.next();
        }
    }
    if t.way == Way::Cut {
        return false;
    }
    let dial = DragValue::new(&mut t.seconds).range(0.05..=60.0).speed(0.02).suffix(" s");
    ui.add(dial.max_decimals(2)).dragged()
}

fn ways(ui: &mut Ui, t: &mut Transition, bar: f32) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for way in Way::ALL {
        if item(ui, icons::tracks, way.name(), way.about(), Some(t.way == way)).clicked() {
            t.way = way;
            if t.seconds < SHORTEST {
                t.seconds = bar / 2.0;
            }
        }
    }
}

fn show_ruler(app: &mut App, ui: &mut Ui, area: Rect, time: Rect, scale: &mut Scale) {
    let numbers = Rect::from_x_y_ranges(time.x_range(), area.top()..=area.top() + NUMBERS);
    let scrub = Rect::from_x_y_ranges(time.x_range(), numbers.bottom()..=area.bottom());
    let hit = ui.interact(numbers, Id::unique("arrange ruler"), Sense::click_and_drag());
    if hit.dragged() {
        // Up and down zooms, sideways scrolls.
        let by = hit.drag_delta();
        let x = hit.interact_pointer_pos().map_or(time.center().x, |p| p.x);
        scale.left -= by.x / scale.zoom;
        zoom(app, scale, time, x, (by.y * 0.012).exp());
    }
    if hit.double_clicked() {
        scale.zoom = time.width() * 0.94 / app.length;
        scale.left = 0.0;
    }
    if hit.hovered() || hit.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
    }
    hit.on_hover_text("Drag down to zoom, sideways to scroll. Double click shows it all.");
    ui.painter().hline(area.x_range(), area.bottom(), Stroke::new(1.0, skin().head));
    let p = ui.painter().with_clip_rect(area.with_min_x(time.left()));
    let step = scale.step(44.0);
    let fine = scale.step(13.0);
    let mut n = (scale.left / (fine * scale.bar)).floor().max(0.0);
    loop {
        let bars = n * fine;
        let x = scale.x(bars * scale.bar);
        if x > time.right() {
            break;
        }
        // Dots for the grid, larger on the bars that have a number.
        let named = (bars / step).fract().abs() < 1e-3;
        let whole = bars.fract() == 0.0;
        p.circle_filled(pos2(x, scrub.center().y), if named { 1.8 } else { 1.0 }, skin().dim);
        if named {
            let beat = (bars.fract() * 4.0).floor() + 1.0;
            let name = if whole { format!("{}", bars + 1.0) } else { format!("\u{b7}{beat}") };
            let ink = if whole { skin().words } else { skin().dim };
            // The first one is not cut by the edge.
            let x = x.max(time.left() + 5.0);
            p.text(pos2(x, numbers.center().y + 2.0), Align2::CENTER_CENTER, name, font(10.5), ink);
        }
        n += 1.0;
    }

    let hit = ui.interact(scrub, Id::unique("arrange scrub"), Sense::click_and_drag());
    if (hit.is_pointer_button_down_on() || hit.clicked())
        && let Some(at) = hit.interact_pointer_pos()
    {
        app.seek(scale.second(at.x));
    }
    hit.on_hover_text("Click to go there");
    // Where the film ends.
    let x = scale.x(app.length);
    if time.x_range().contains(x) {
        let flag = Rect::from_min_max(pos2(x - 27.0, scrub.top() + 1.0), pos2(x, scrub.bottom()));
        let grip =
            ui.interact(flag.expand2(vec2(3.0, 0.0)), Id::unique("arrange end"), Sense::drag());
        let lit = grip.hovered() || grip.dragged();
        p.rect_filled(flag, 3.0, if lit { skin().gold } else { skin().key });
        let ink = if lit { SCREEN } else { skin().words };
        p.text(flag.center(), Align2::CENTER_CENTER, "end", font(10.5), ink);
        if lit {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if grip.dragged()
            && let Some(at) = grip.interact_pointer_pos()
        {
            let end = scale.second(at.x);
            let end = if free(ui) { end } else { scale.snap(end) };
            app.set_end(end.max(scale.bar / 4.0));
            // Room to go further.
            if at.x > time.right() - 30.0 {
                zoom(app, scale, time, time.left(), 0.985);
                ui.ctx().request_repaint();
            }
        }
        grip.on_hover_text(format!("The end of the film: {:.1} s", app.length));
    }
    // Beside it, the time.
    let side = area.with_max_x(time.left());
    ui.painter().rect_filled(side, 0.0, skin().table);
    let now = app.drawing.clock.now;
    let bars = now / scale.bar;
    let beat = (bars.fract() * 4.0).floor() + 1.0;
    let p = ui.painter();
    let at = pos2(side.left() + 12.0, side.center().y);
    let bar = format!("{}\u{b7}{beat}", bars.floor() + 1.0);
    let bar = p.text(at, Align2::LEFT_CENTER, bar, font(17.0), skin().gold);
    let seconds = format!("{now:.1} s of {:.1}", app.length);
    p.text(
        pos2(bar.right() + 10.0, at.y + 1.0),
        Align2::LEFT_CENTER,
        seconds,
        font(11.0),
        skin().dim,
    );
}

fn track(app: &mut App, ui: &mut Ui, i: usize, scale: &Scale) {
    let folded = app.arrange.folded.contains(&i);
    let height = if folded { FOLDED } else { OPEN };
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row = row.with_max_y(row.bottom() - 1.0);
    let (side, lane) = row.split_left_right_at_x(row.left() + SIDE);
    let active = i == app.drawing.active;
    let visible = app.drawing.shows(&app.drawing.layers[i]);
    let p = ui.painter().with_clip_rect(lane.intersect(ui.clip_rect()));
    let table = if active { skin().chosen } else { skin().lane };
    p.rect_filled(lane, 0.0, table);
    grid(&p, lane, scale);

    let hit = ui.interact(lane, Id::unique("lane").with(i), Sense::click_and_drag());
    if hit.clicked() {
        app.choose_layer(i);
        app.arrange.clip = None;
        if let Some(at) = hit.interact_pointer_pos().filter(|_| !runs(app)) {
            let at = scale.second(at.x);
            app.seek(if free(ui) { at } else { scale.snap(at) });
        }
    }
    let lines = app.arrange.lines && !folded;
    if hit.double_clicked()
        && let Some(at) = hit.interact_pointer_pos()
    {
        add_clip(app, i, scale, scale.second(at.x));
    }
    let picture = if folded { None } else { layers::thumb(app, ui.ctx(), i) };
    for (c, clip) in app.drawing.layers[i].spans(app.length).into_iter().enumerate() {
        let r = Rect::from_x_y_ranges(scale.x(clip.from)..=scale.x(clip.to), lane.y_range());
        if r.right() < lane.left() || r.left() > lane.right() {
            continue;
        }
        let chosen = app.arrange.clip == Some((i, c));
        show_clip(app, &p, i, &clip, r, &Look { table, visible, chosen, lines, picture });
        hold_clip(app, ui, (i, c), &clip, r.intersect(lane), scale, lines);
    }
    drag(app, ui, i, scale);
    if lines {
        let body = lane.with_min_y(lane.top() + TITLE);
        line(app, ui, i, body, scale);
    }
    let after = scale.x(app.length);
    if after < lane.right() {
        let beyond = lane.with_min_x(after.max(lane.left()));
        p.rect_filled(
            beyond,
            0.0,
            Color32::from_black_alpha(if theme::is_light() { 34 } else { 90 }),
        );
    }
    header(app, ui, i, side, folded);
}

fn grid(p: &Painter, r: Rect, scale: &Scale) {
    let step = scale.step(13.0);
    let mut n = (scale.left / (step * scale.bar)).floor().max(0.0);
    loop {
        let bars = n * step;
        let x = scale.x(bars * scale.bar);
        if x > r.right() {
            return;
        }
        // Every fourth one stands out.
        let strong = (n as i64) % 4 == 0;
        let ink = (skin().veil)(if strong { 22 } else { 8 });
        p.vline(x, r.y_range(), Stroke::new(1.0, ink));
        n += 1.0;
    }
}

/// How a clip is shown.
struct Look {
    /// What it lies on.
    table: Color32,
    visible: bool,
    chosen: bool,
    lines: bool,
    picture: Option<eframe::egui::TextureId>,
}

fn show_clip(app: &App, p: &Painter, layer: usize, clip: &Clip, r: Rect, look: &Look) {
    let r = r.shrink2(vec2(0.5, 3.0));
    let strip = p.with_clip_rect(r.intersect(p.clip_rect()));
    let [red, green, blue] = app.drawing.paper;
    let paper = Color32::from_rgb(red, green, blue);
    let bright =
        |c: Color32| f32::from(c.r()) * 0.3 + f32::from(c.g()) * 0.59 + f32::from(c.b()) * 0.11;
    let ink = if bright(paper) > 125.0 { SCREEN } else { Color32::from_gray(225) };
    p.rect_filled(r, 3.0, paper);
    if let Some(picture) = look.picture.filter(|_| r.height() > 40.0) {
        // The drawing all along the strip. Behind a line it is only a trace.
        let shape = crate::sheet::size(app.place());
        let wide = r.height() * (shape.x / shape.y).clamp(0.3, 3.0);
        let from = ((p.clip_rect().left() - r.left()) / wide).floor().max(0.0);
        let mut x = r.left() + from * wide;
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let tint = Color32::from_white_alpha(if look.lines { 60 } else { 255 });
        while x < r.right().min(p.clip_rect().right()) {
            let one = Rect::from_min_size(pos2(x, r.top()), vec2(wide, r.height()));
            strip.image(picture, one, whole, tint);
            x += wide;
        }
    }
    let (enter, leave) = clip.spans();
    let wide = r.width() / clip.length().max(1e-3);
    for (span, t, comes) in [(enter, clip.enter, true), (leave, clip.leave, false)] {
        if span > 0.0 {
            cut(&strip, r, (t.way, span * wide, comes), look.table);
        }
    }
    // Its name stays in sight when the clip begins before the window.
    // It comes after the cut, if there is room.
    let after = r.left() + enter * wide;
    let after = if after + 40.0 < r.right() { after } else { r.left() };
    let x = after.max(p.clip_rect().left()) + 8.0;
    let name = p.layout_no_wrap(app.drawing.layers[layer].name.clone(), font(10.5), ink);
    let at = pos2(x, r.top() + 8.0 - name.size().y / 2.0);
    let plate = Rect::from_min_size(at, name.size()).expand2(vec2(4.0, 0.0));
    strip.rect_filled(plate, 2.0, paper.gamma_multiply(0.8));
    strip.galley(at, name, ink);
    if !look.visible {
        p.rect_filled(r, 3.0, look.table.gamma_multiply(0.72));
    }
    let edge = if look.chosen {
        Stroke::new(2.0, skin().gold)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(110))
    };
    p.rect_stroke(r, 3.0, edge, StrokeKind::Inside);
}

/// Cuts the end of a strip so that one sees how the layer comes, or goes.
fn cut(p: &Painter, r: Rect, (way, long, comes): (Way, f32, bool), table: Color32) {
    if way == Way::Fade {
        let (out, full) =
            if comes { (r.left(), r.left() + long) } else { (r.right(), r.right() - long) };
        let mut wash = Mesh::default();
        for (x, ink) in [(out, table), (full, Color32::TRANSPARENT)] {
            wash.colored_vertex(pos2(x, r.top()), ink);
            wash.colored_vertex(pos2(x, r.bottom()), ink);
        }
        wash.add_triangle(0, 1, 2);
        wash.add_triangle(1, 2, 3);
        p.add(wash);
        return;
    }
    // Grain is coarse, a cut is clean.
    let (across, down) = match way {
        Way::Dissolve => ((long / 90.0).max(3.5), 4.0),
        Way::Draw => ((long / 150.0).max(2.0), 3.0),
        _ => ((long / 220.0).max(1.0), 1.0),
    };
    let rows = (r.height() / down).ceil().max(1.0) as i64;
    let tall = r.height() / rows as f32;
    let mut x = 0.0;
    let mut column = 0;
    while x < long {
        let share = (x + across / 2.0) / long;
        let hides = |row: i64| {
            let off = ((row as f32 + 0.5) / rows as f32 - 0.5).abs() * 2.0;
            match way {
                Way::Cut | Way::Fade => 0.0,
                // Slats that open.
                Way::Wipe => f32::from((share * 6.0).fract() > share),
                Way::Iris => f32::from(off > (1.0 - (1.0 - share).powi(2)).sqrt()),
                Way::Dissolve => f32::from(hash(column, row, 3) > share),
                // The tail of an arrow.
                Way::Slide => f32::from(off < 1.0 - share),
                Way::Zoom => f32::from(off > share),
                // The hairs of a brush.
                Way::Draw => f32::from(hash(row, 0, 5) * 0.9 > share),
            }
        };
        let left = if comes { r.left() + x } else { r.right() - x - across };
        let mut row = 0;
        while row < rows {
            let hidden = hides(row);
            let mut end = row + 1;
            while end < rows && hides(end) == hidden {
                end += 1;
            }
            if hidden > 0.0 {
                let top = r.top() + row as f32 * tall;
                let size = vec2(across + 0.4, (end - row) as f32 * tall + 0.4);
                let part = Rect::from_min_size(pos2(left, top), size);
                p.rect_filled(part, 0.0, table.gamma_multiply(hidden));
            }
            row = end;
        }
        x += across;
        column += 1;
    }
}

/// Lets the hand take a clip, its edges, and the corners of its transitions.
fn hold_clip(
    app: &mut App,
    ui: &mut Ui,
    (i, c): (usize, usize),
    clip: &Clip,
    r: Rect,
    scale: &Scale,
    lines: bool,
) {
    let id = Id::unique("clip").with((i, c));
    let title = r.with_max_y((r.top() + TITLE).min(r.bottom()));
    // The lines need the body for themselves.
    let whole = if lines { title } else { r };
    let hit = ui.interact(whole, id, Sense::click_and_drag());
    let mut grips = vec![(hit.clone(), Grip::Clip, CursorIcon::Grab)];
    let edges = 5.0f32.min(r.width() / 4.0);
    for (x, grip) in [(scale.x(clip.from), Grip::Start), (scale.x(clip.to), Grip::End)] {
        let side = Rect::from_x_y_ranges(x - 2.0..=x + 2.0, whole.y_range())
            .expand2(vec2(edges - 2.0, 0.0));
        let side = side.intersect(r.expand(3.0));
        if side.width() > 1.0 {
            let key = id.with(grip == Grip::Start);
            grips.push((ui.interact(side, key, Sense::drag()), grip, CursorIcon::ResizeHorizontal));
        }
    }
    let (enter, leave) = clip.spans();
    let near = ui.rect_contains_pointer(r.expand(2.0));
    let held = app.arrange.hold.as_ref().is_some_and(|h| h.layer == i);
    if !lines && r.height() > TITLE + 14.0 && r.width() > 34.0 {
        let y = title.bottom() + 5.0;
        let ends = [
            (scale.x(clip.from + enter) + 5.0, Grip::Enter),
            (scale.x(clip.to - leave) - 5.0, Grip::Leave),
        ];
        for (x, grip) in ends {
            let spot = Rect::from_center_size(pos2(x, y), vec2(9.0, 9.0));
            let key = id.with((grip == Grip::Enter, "corner"));
            let corner = ui.interact(spot.expand(3.0), key, Sense::drag());
            if near || held || app.arrange.clip == Some((i, c)) {
                let lit = corner.hovered() || corner.dragged();
                let p = ui.painter().with_clip_rect(r.expand(5.0).intersect(ui.clip_rect()));
                p.circle(
                    spot.center(),
                    if lit { 5.5 } else { 4.2 },
                    skin().gold,
                    Stroke::new(1.5, SCREEN),
                );
            }
            let corner = corner.on_hover_text("Drag it into the clip for a transition");
            grips.push((corner, grip, CursorIcon::ResizeHorizontal));
        }
    }
    if hit.clicked() || hit.secondary_clicked() {
        app.choose_layer(i);
        app.arrange.clip = Some((i, c));
    }
    if hit.double_clicked()
        && !lines
        && let Some(at) = hit.interact_pointer_pos()
    {
        app.seek(scale.snap(scale.second(at.x)));
    }
    for (hit, what, icon) in &grips {
        if hit.hovered() || hit.dragged() {
            ui.ctx().set_cursor_icon(*icon);
        }
        if hit.drag_started()
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            app.choose_layer(i);
            app.arrange.clip = Some((i, c));
            app.arrange.hold = Some(Hold {
                layer: i,
                what: *what,
                clips: app.drawing.layers[i].spans(app.length),
                clip: *clip,
                at: scale.second(at.x),
                moved: false,
            });
        }
    }
    Popup::context_menu(&hit).frame(menu_frame()).show(|ui| menu(app, ui, (i, c), scale.bar));
}

fn menu(app: &mut App, ui: &mut Ui, (i, c): (usize, usize), bar: f32) {
    let Some(mut clip) = app.drawing.layers[i].spans(app.length).get(c).copied() else {
        return;
    };
    let before = clip;
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        for (name, t) in [("  It comes", &mut clip.enter), ("  It goes", &mut clip.leave)] {
            ui.vertical(|ui| {
                label(ui, name);
                ways(ui, t, bar);
            });
        }
    });
    ui.separator();
    app.arrange.clip = Some((i, c));
    let key = |k: &str| format!("{COMMAND} {k}");
    if item(ui, icons::merge, "Cross into the next clip", "", None).clicked() {
        cross(app);
    } else if item(ui, icons::steps, "Split at the playhead", &key("E"), None).clicked() {
        split(app);
    } else if item(ui, icons::copy, "Copy after it", &key("D"), None).clicked() {
        duplicate(app);
    } else if item(ui, icons::bin, "Remove", "Backspace", None).clicked() {
        remove(app);
    } else if clip != before {
        let on = app.drawing.layers[i].name.clone();
        app.remember_on(icons::tracks, "Transition", &on);
        clips_of(app, i)[c] = clip;
        app.retimed();
        ui.close();
    }
}

/// Follows the hand that holds a clip.
fn drag(app: &mut App, ui: &Ui, i: usize, scale: &Scale) {
    let Some(mut hold) = app.arrange.hold.clone().filter(|h| h.layer == i) else {
        return;
    };
    let Some(at) = ui.input(|i| i.pointer.latest_pos()).map(|p| scale.second(p.x)) else {
        return;
    };
    let old = hold.clip;
    let mut clip = old;
    let free = free(ui);
    // To the grid, or to the edge of another clip that is near.
    let edges: Vec<f32> = (app.drawing.layers.iter().enumerate())
        .filter(|(l, _)| *l != i)
        .flat_map(|(_, l)| l.clips.iter().flatten().flat_map(|c| [c.from, c.to]))
        .collect();
    let snap = |s: f32| {
        if free {
            return s.max(0.0);
        }
        let near = edges.iter().copied().filter(|e| (e - s).abs() * scale.zoom < 6.0);
        near.min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs())).unwrap_or_else(|| scale.snap(s))
    };
    let by = at - hold.at;
    match hold.what {
        Grip::Clip => {
            clip = old.moved_to(snap(old.from + by));
        }
        Grip::Start => clip.from = snap(old.from + by).min(old.to - SHORTEST),
        Grip::End => clip.to = snap(old.to + by).max(old.from + SHORTEST),
        Grip::Enter | Grip::Leave => {
            let (enter, leave) = old.spans();
            let comes = hold.what == Grip::Enter;
            let (t, long) =
                if comes { (&mut clip.enter, enter + by) } else { (&mut clip.leave, leave - by) };
            let other = if comes { leave } else { enter };
            t.seconds = long.clamp(0.0, old.length() - other);
            if t.seconds * scale.zoom < 3.0 {
                *t = Transition { way: Way::Cut, seconds: 0.0, side: t.side };
            } else if t.way == Way::Cut {
                t.way = Way::Fade;
            }
        }
        Grip::Point(..) => return,
    }
    if clip == old && !hold.moved {
        return;
    }
    if !hold.moved {
        let on = app.drawing.layers[hold.layer].name.clone();
        app.remember_on(icons::tracks, "Move clip", &on);
        hold.moved = true;
    }
    // Always from what was there: a clip that only passes over others spares them.
    let mut clips = hold.clips.clone();
    if let Some(k) = clips.iter().position(|c| *c == old) {
        clips.remove(k);
    }
    let layer = &mut app.drawing.layers[i];
    layer.clips = Some(clips);
    let place = layer.put_clip(clip, app.length);
    app.arrange.clip = Some((i, place));
    if clip.to > app.length + 0.01 {
        // The film grows with what is put after its end.
        app.set_end(clip.to);
    }
    app.arrange.hold = Some(hold);
    app.retimed();
}

/// Stands for the whole sheet, where the place of a layer is asked.
const SHEET: usize = usize::MAX;

fn lane(d: &Drawing, i: usize, target: Target) -> Option<&Lane> {
    let all = d.layers.get(i).map_or(&d.lanes, |l| &l.lanes);
    all.iter().find(|l| l.target == target)
}

fn lanes(d: &mut Drawing, i: usize) -> &mut Vec<Lane> {
    match d.layers.get_mut(i) {
        Some(layer) => &mut layer.lanes,
        None => &mut d.lanes,
    }
}

fn name(app: &App, i: usize) -> String {
    app.drawing.layers.get(i).map_or("Whole sheet".into(), |l| l.name.clone())
}

fn title(i: usize, target: Target) -> &'static str {
    if (i, target) == (SHEET, Target::Opacity) { "Light" } else { target.knob().name }
}

/// Where a knob is when no line moves it.
fn rest(d: &Drawing, i: usize, target: Target) -> f32 {
    match (d.layers.get(i), target) {
        (Some(layer), _) => layer.rest(target),
        (None, Target::Effect { id, knob, .. }) => {
            let e = d.effects.iter().find(|e| e.id == id);
            e.and_then(|e| e.knobs.get(usize::from(knob)).copied()).unwrap_or(0.0)
        }
        _ => 1.0,
    }
}

/// The light and the effects of the whole sheet, under the layers.
fn sheet(app: &mut App, ui: &mut Ui, scale: &Scale) {
    let size = vec2(ui.available_width(), OPEN - 8.0);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let (side, time) = row.with_max_y(row.bottom() - 1.0).split_left_right_at_x(row.left() + SIDE);
    let p = ui.painter().with_clip_rect(time.intersect(ui.clip_rect()));
    p.rect_filled(time, 0.0, skin().lane);
    grid(&p, time, scale);
    line(app, ui, SHEET, time, scale);

    let p = ui.painter().with_clip_rect(side.intersect(ui.clip_rect()));
    p.rect_filled(side, 0.0, skin().head);
    let middle = side.top() + FOLDED / 2.0;
    let icon = Rect::from_center_size(pos2(side.left() + 29.0, middle), vec2(14.0, 14.0));
    icons::sheet(&p, icon, skin().words);
    let at = pos2(side.left() + 41.0, middle);
    p.text(at, Align2::LEFT_CENTER, "Whole sheet", font(12.5), skin().words);
    let target = chosen(app, SHEET);
    let lined = lane(&app.drawing, SHEET, target).is_some();
    let menu = Rect::from_min_size(side.min + vec2(12.0, FOLDED + 8.0), vec2(SIDE - 24.0, 21.0));
    let clear = menu.with_min_x(menu.right() - 21.0);
    let menu = if lined { menu.with_max_x(clear.left() - 3.0) } else { menu };
    let whole = |t: Target| match t {
        Target::Effect { filter, .. } => format!("{}: {}", filter.spec().name, t.knob().name),
        _ => title(SHEET, t).to_owned(),
    };
    let hit = field(ui, menu, None, &whole(target), lined, Id::unique("sheet knob"));
    let mut all = vec![Target::Opacity];
    all.extend(app.drawing.effects.iter().flat_map(|e| effect_knobs(e.id, e.filter)));
    let mut wish = None;
    Popup::menu(&hit).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for t in all {
                let has = if lane(&app.drawing, SHEET, t).is_some() { "\u{2022}" } else { "" };
                if item(ui, icons::curved, &whole(t), has, Some(t == target)).clicked() {
                    wish = Some(t);
                }
            }
        });
    });
    if let Some(t) = wish {
        app.arrange.shown.insert(SHEET, t);
    }
    if lined {
        let hit = ui.interact(clear, Id::unique("sheet clear"), Sense::click());
        p.rect_filled(clear, 4.0, if hit.hovered() { PRESSED } else { skin().key });
        icons::clear(&p, clear.shrink(6.0), skin().words);
        if hit.on_hover_text("Remove this line").clicked() {
            app.remember_on(icons::curved, "Remove line", "Whole sheet");
            app.drawing.lanes.retain(|l| l.target != target);
            app.retimed();
        }
    }
}

/// The line that the chosen knob of a layer follows.
fn line(app: &mut App, ui: &mut Ui, i: usize, body: Rect, scale: &Scale) {
    let target = chosen(app, i);
    let knob = target.knob();
    let inner = body.shrink2(vec2(0.0, 8.0));
    let y = |v: f32| inner.bottom() - inner.height() * v;
    let value = |y: f32| ((inner.bottom() - y) / inner.height()).clamp(0.0, 1.0);
    let hit = ui.interact(body, Id::unique("line").with(i), Sense::click_and_drag());
    let points = lane(&app.drawing, i, target).map(|l| l.points.clone()).unwrap_or_default();
    let dots: Vec<Pos2> = points.iter().map(|p| pos2(scale.x(p.0), y(p.1))).collect();
    let near = |at: Pos2| {
        let close = dots.iter().enumerate().map(|(k, d)| (k, d.distance(at)));
        close.filter(|(_, d)| *d < 9.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k)
    };
    let hover = hit.hover_pos().filter(|_| hit.hovered());
    let shift = |s: f32| if free(ui) { s.max(0.0) } else { scale.snap(s) };

    let removes = hit.double_clicked() || (hit.clicked() && ui.input(|i| i.modifiers.alt));
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && hit.is_pointer_button_down_on();
    let origin = hit.interact_pointer_pos();
    if let Some(at) = origin.filter(|_| removes)
        && let Some(k) = near(at)
    {
        app.remember_on(icons::curved, "Remove point", &name(app, i));
        let lanes = lanes(&mut app.drawing, i);
        if let Some(l) = lanes.iter_mut().find(|l| l.target == target) {
            l.points.remove(k);
        }
        lanes.retain(|l| !l.points.is_empty());
        app.arrange.hold = None;
        app.retimed();
        return;
    }
    if let Some(at) = origin.filter(|_| pressed && !ui.input(|i| i.modifiers.alt)) {
        if i != SHEET {
            app.choose_layer(i);
        }
        let known = near(at);
        // Taking a point changes nothing yet.
        if known.is_none() {
            app.remember_on(icons::curved, "Add point", &name(app, i));
        }
        let k = known.unwrap_or_else(|| {
            let lanes = lanes(&mut app.drawing, i);
            let known = lanes.iter().position(|l| l.target == target).unwrap_or_else(|| {
                lanes.push(Lane { target, points: Vec::new() });
                lanes.len() - 1
            });
            lanes[known].add(shift(scale.second(at.x)), value(at.y))
        });
        app.arrange.hold = Some(Hold {
            layer: i,
            what: Grip::Point(target, k),
            clips: Vec::new(),
            clip: Clip::new(0.0, 0.0),
            at: at.x,
            moved: known.is_none(),
        });
        app.retimed();
    }
    let mut held = None;
    if let Some(hold) = app.arrange.hold.clone()
        && hold.layer == i
        && let Grip::Point(of, k) = hold.what
        && of == target
        && let Some(at) = ui.input(|i| i.pointer.latest_pos())
    {
        held = Some(k);
        // A click that trembles moves nothing.
        let dragging = ui.input(|i| i.pointer.is_decidedly_dragging());
        if dragging && !hold.moved {
            app.remember_on(icons::curved, "Move point", &name(app, i));
        }
        if (dragging || hold.moved)
            && let Some(l) = lanes(&mut app.drawing, i).iter_mut().find(|l| l.target == of)
            && k < l.points.len()
        {
            l.shift(k, shift(scale.second(at.x)), value(at.y));
            app.arrange.hold = Some(Hold { moved: true, ..hold });
            app.retimed();
        }
    }

    let p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    let (from, to) = (body.left(), body.right());
    let Some(lane) = lane(&app.drawing, i, target) else {
        let at = y(rest(&app.drawing, i, target));
        // Nothing is plugged yet: a trace of where the knob rests.
        let mut x = from + 4.0;
        while x < to {
            p.circle(pos2(x, at), 1.5, skin().dim, Stroke::new(0.5, SCREEN));
            x += 9.0;
        }
        if let Some(at) = hover {
            read(&p, at, title(i, target), knob.value(value(at.y)));
        }
        return;
    };
    let dots: Vec<Pos2> = lane.points.iter().map(|p| pos2(scale.x(p.0), y(p.1))).collect();
    let mut path = Vec::with_capacity(dots.len() + 2);
    path.push(pos2(from.min(dots[0].x), dots[0].y));
    path.extend(&dots);
    path.push(pos2(to.max(dots[dots.len() - 1].x), dots[dots.len() - 1].y));
    // A cable, with its shadow.
    let shadow = path.iter().map(|d| *d + vec2(0.0, 1.5)).collect();
    p.add(Shape::line(shadow, Stroke::new(3.6, Color32::from_black_alpha(80))));
    p.add(Shape::line(path, Stroke::new(2.4, CABLE)));
    let over = held.or_else(|| hover.and_then(near));
    // Those of a hand that was written down can be too near each other.
    let mut free = f32::NEG_INFINITY;
    for (k, d) in dots.iter().enumerate() {
        if over != Some(k) && d.x - free < 7.0 {
            continue;
        }
        free = d.x;
        let (size, ring) = if over == Some(k) { (5.6, skin().gold) } else { (4.4, CABLE) };
        p.circle(*d, size, SCREEN, Stroke::new(2.0, ring));
        p.circle_filled(*d, 1.4, skin().words);
    }
    let shown = held.or(over).and_then(|k| Some((dots.get(k)?, lane.points.get(k)?.1)));
    if let Some((at, v)) = shown {
        read(&p, *at, title(i, target), knob.value(v));
    } else if let Some(at) = hover {
        // A point would come here.
        let now = lane.at(scale.second(at.x));
        p.circle(pos2(at.x, y(now)), 3.8, SCREEN, Stroke::new(1.5, CABLE));
        read(&p, at, title(i, target), knob.value(now));
    }
}

fn read(p: &Painter, at: Pos2, name: &str, value: f32) {
    let text = format!("{name}  {}", rack::reading(value));
    let words = p.layout_no_wrap(text, font(10.5), Color32::WHITE);
    let clip = p.clip_rect();
    let size = words.size() + vec2(10.0, 4.0);
    let x = (at.x + 10.0).min(clip.right() - size.x);
    let top = (at.y - 20.0).clamp(clip.top(), (clip.bottom() - size.y).max(clip.top()));
    let plate = Rect::from_min_size(pos2(x, top), size);
    p.rect_filled(plate, 3.0, Color32::from_black_alpha(205));
    p.galley(plate.min + vec2(5.0, 2.0), words, Color32::WHITE);
}

/// What the line of a layer is about: what was chosen, or what it already has.
fn chosen(app: &App, i: usize) -> Target {
    let Some(layer) = app.drawing.layers.get(i) else {
        let d = &app.drawing;
        let has = |t: &Target| match t {
            Target::Effect { id, filter, .. } => {
                d.effects.iter().any(|e| (e.id, e.filter) == (*id, *filter))
            }
            _ => true,
        };
        let known = app.arrange.shown.get(&i).copied().filter(has);
        return known.or(d.lanes.first().map(|l| l.target)).unwrap_or(Target::Opacity);
    };
    let has = |t: &Target| match t {
        Target::Knob { kind, nth, .. } => {
            layer.lane(*t).is_some() || layer.devices().contains(&(*kind, *nth))
        }
        Target::Effect { id, filter, .. } => {
            layer.effects.iter().any(|e| (e.id, e.filter) == (*id, *filter))
        }
        _ => true,
    };
    let known = app.arrange.shown.get(&i).copied().filter(has);
    known.or_else(|| layer.lanes.first().map(|l| l.target)).unwrap_or(Target::Opacity)
}

fn header(app: &mut App, ui: &mut Ui, i: usize, r: Rect, folded: bool) {
    let layer = &app.drawing.layers[i];
    let (visible, open, name) = (app.drawing.shows(layer), layer.visible, layer.name.clone());
    let automated = !layer.lanes.is_empty();
    let ink = layer.marks.last().map(|m| m.mark.settings.ink.on(app.drawing.paper));
    let active = i == app.drawing.active;
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect_filled(r, 0.0, if active { skin().chosen } else { skin().head });
    if active {
        p.rect_filled(r.with_max_x(r.left() + 3.0), 0.0, skin().gold);
    }
    let title = r.with_max_y(r.top() + FOLDED - 1.0);
    let hit = ui.interact(title, Id::unique("track").with(i), Sense::click());
    if hit.double_clicked() {
        app.panel.rename(Named::Layer(i), &name, true);
    } else if hit.clicked() {
        app.choose_layer(i);
    }
    let middle = title.center().y;
    let c = pos2(title.left() + 14.0, middle);
    let fold = Rect::from_center_size(c, vec2(18.0, 20.0));
    let turn = ui.interact(fold, Id::unique("fold").with(i), Sense::click());
    let tip = if folded {
        [vec2(-2.5, -4.0), vec2(3.5, 0.0), vec2(-2.5, 4.0)]
    } else {
        [vec2(-4.0, -2.5), vec2(4.0, -2.5), vec2(0.0, 3.5)]
    };
    let shade = if turn.hovered() { skin().lit } else { skin().dim };
    p.add(Shape::convex_polygon(tip.map(|v| c + v).to_vec(), shade, Stroke::NONE));
    if turn.clicked() && !app.arrange.folded.remove(&i) {
        app.arrange.folded.insert(i);
    }
    // A drop of its ink.
    if let Some([red, green, blue]) = ink {
        let ink = Color32::from_rgb(red, green, blue);
        p.circle(pos2(title.left() + 30.0, middle), 4.5, ink, Stroke::new(1.0, skin().dim));
    }
    let shade = if visible { skin().words } else { skin().dim };
    let words = p.with_clip_rect(title.with_max_x(title.right() - 80.0).intersect(p.clip_rect()));
    let at = pos2(title.left() + 41.0, middle);
    let field = title.with_min_x(at.x - 4.0).with_max_x(title.right() - 80.0);
    if !layers::name_field(app, ui, Named::Layer(i), true, field) {
        words.text(at, Align2::LEFT_CENTER, &name, font(12.5), shade);
    }

    let spot = |x: f32| Rect::from_center_size(pos2(title.right() - x, middle), vec2(22.0, 20.0));
    let eye = ui.interact(spot(15.0), Id::unique("track eye").with(i), Sense::click());
    let picture = if open { icons::eye } else { icons::shut };
    let shade = if eye.hovered() { skin().lit } else { shade };
    picture(&p, Rect::from_center_size(spot(15.0).center(), vec2(16.0, 16.0)), shade);
    if eye.on_hover_text("Show or hide the layer. Alt: only this one").clicked() {
        app.remember_on(icons::eye, "Show or hide", &name);
        if ui.input(|i| i.modifiers.alt) {
            layers::alone(&mut app.drawing, i);
        } else {
            app.drawing.layers[i].visible ^= true;
        }
        app.redraw_layers();
    }
    let patch = ui.interact(spot(39.0), Id::unique("track patch").with(i), Sense::click());
    // Blue as its cables when some knob of it follows a line.
    let shade = match (patch.hovered(), automated) {
        (true, _) => skin().lit,
        (false, true) => CABLE,
        (false, false) => skin().dim,
    };
    icons::cables(&p, Rect::from_center_size(spot(39.0).center(), vec2(17.0, 17.0)), shade);
    if patch.on_hover_text("Open its patch in the rack (Space comes back)").clicked() {
        app.edit_patch_of(i);
    }
    let pad = Pad::Layer(app.drawing.layers[i].id);
    let on = app.drawing.solo.contains(&pad);
    let c = spot(63.0).center();
    if let Some(more) = layers::solo(ui, c, Id::unique("track solo").with(i), on, true) {
        app.toggle_solo(pad, more);
    }
    if folded {
        return;
    }
    let first = Rect::from_min_size(r.min + vec2(12.0, FOLDED + 4.0), vec2(SIDE - 24.0, 21.0));
    let second = first.translate(vec2(0.0, 25.0));
    let target = chosen(app, i);
    let lined = app.drawing.layers[i].lane(target).is_some();
    let clear = second.with_min_x(second.right() - 21.0);
    choosers(app, ui, i, first, if lined { second.with_max_x(clear.left() - 3.0) } else { second });
    if lined {
        let hit = ui.interact(clear, Id::unique("track clear").with(i), Sense::click());
        p.rect_filled(clear, 4.0, if hit.hovered() { PRESSED } else { skin().key });
        icons::clear(&p, clear.shrink(6.0), skin().words);
        let hint = "Remove this line: the knob rests where the patch has it";
        if hit.on_hover_text(hint).clicked() {
            app.remember_on(icons::curved, "Remove line", &name);
            app.drawing.layers[i].lanes.retain(|l| l.target != target);
            app.retimed();
        }
    }
}

/// The two menus of a track: whose knob, and which one.
fn choosers(app: &mut App, ui: &mut Ui, i: usize, first: Rect, second: Rect) {
    let target = chosen(app, i);
    let devices = app.drawing.layers[i].devices();
    let effects = app.drawing.layers[i].effects.clone();
    let several = |kind: Kind| devices.iter().filter(|d| d.0 == kind).count() > 1;
    let named = |kind: Kind, nth: u8| {
        let name = kind.spec().name;
        if nth > 0 || several(kind) { format!("{name} {}", nth + 1) } else { name.to_owned() }
    };
    let whose = match target {
        Target::Knob { kind, nth, .. } => named(kind, nth),
        Target::Effect { filter, .. } => filter.spec().name.to_owned(),
        _ => "Layer".to_owned(),
    };
    let lanes: Vec<Target> = app.drawing.layers[i].lanes.iter().map(|l| l.target).collect();
    let mut wish = None;
    // A line that exists is worth more than the first knob.
    let open = |all: Vec<Target>| all.iter().find(|t| lanes.contains(t)).or(all.first()).copied();
    let dot = |some: bool| if some { "\u{2022}" } else { "" };
    let sign = match target {
        Target::Knob { kind, .. } => rack::icon(kind),
        Target::Effect { .. } => icons::effects,
        _ => icons::layers,
    };
    let menu = field(ui, first, Some(sign), &whose, false, Id::unique("device").with(i));
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let own = Target::OWN.to_vec();
        let has = own.iter().any(|t| lanes.contains(t));
        let on = Some(!matches!(target, Target::Knob { .. } | Target::Effect { .. }));
        if item(ui, icons::layers, "Layer", dot(has), on).clicked() {
            wish = open(own);
        }
        for (kind, nth) in &devices {
            let all = knobs(*kind, *nth);
            let has = all.iter().any(|t| lanes.contains(t));
            let on =
                matches!(target, Target::Knob { kind: k, nth: n, .. } if (k, n) == (*kind, *nth));
            if item(ui, rack::icon(*kind), &named(*kind, *nth), dot(has), Some(on)).clicked() {
                wish = open(all);
            }
        }
        for e in &effects {
            let all = effect_knobs(e.id, e.filter);
            let has = all.iter().any(|t| lanes.contains(t));
            let on = matches!(target, Target::Effect { id, .. } if id == e.id);
            if item(ui, icons::effects, e.filter.spec().name, dot(has), Some(on)).clicked() {
                wish = open(all);
            }
        }
    });
    let lined = lanes.contains(&target);
    let menu = field(ui, second, None, target.knob().name, lined, Id::unique("knob of").with(i));
    Popup::menu(&menu).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let all = match target {
            Target::Knob { kind, nth, .. } => knobs(kind, nth),
            Target::Effect { id, filter, .. } => effect_knobs(id, filter),
            _ => Target::OWN.to_vec(),
        };
        for t in all {
            let has = dot(lanes.contains(&t));
            if item(ui, icons::curved, t.knob().name, has, Some(t == target)).clicked() {
                wish = Some(t);
            }
        }
    });
    if let Some(target) = wish {
        app.arrange.shown.insert(i, target);
        // Choosing a knob is asking for its line.
        app.arrange.lines = true;
    }
}

/// The knobs of a module that a line can turn: those that a cable can.
fn knobs(kind: Kind, nth: u8) -> Vec<Target> {
    let all = kind.spec().knobs.iter().enumerate().filter(|(_, k)| k.jack);
    all.map(|(k, _)| Target::Knob { kind, nth, knob: k as u8 }).collect()
}

fn effect_knobs(id: u32, filter: Filter) -> Vec<Target> {
    let all = 0..=filter.spec().knobs.len();
    all.map(|k| Target::Effect { id, filter, knob: k as u8 }).collect()
}

fn show_sound(app: &mut App, ui: &Ui, area: Rect, time: Rect, scale: &Scale) {
    let Some(excerpt) = app.drawing.excerpt.clone() else {
        return;
    };
    let known = app.arrange.outline.as_ref().is_some_and(|(t, _)| Arc::ptr_eq(t, &excerpt.track));
    if !known {
        let count = ((excerpt.track.seconds() * 20.0) as usize).clamp(1, 40_000);
        app.arrange.outline = Some((excerpt.track.clone(), excerpt.track.outline(count)));
    }
    let Some((track, outline)) = &app.arrange.outline else {
        return;
    };
    let lane = Rect::from_x_y_ranges(time.x_range(), area.top() + 1.0..=area.bottom());
    let p = ui.painter().with_clip_rect(area);
    p.rect_filled(area.with_min_y(area.top() + 1.0), 0.0, skin().tabs);
    let end = scale.x(app.length).min(lane.right());
    let part = outline.len() as f32 / track.seconds();
    let (mut x, middle) = (lane.left() + 0.5, lane.center().y);
    while x < end {
        let at = excerpt.at(scale.second(x));
        let v = outline.get((at * part) as usize).copied().unwrap_or(0.0);
        let half = 0.5 + v * (lane.height() / 2.0 - 3.0);
        p.vline(x, middle - half..=middle + half, Stroke::new(1.0, skin().dim));
        x += 1.0;
    }
    let at = pos2(area.left() + 41.0, area.center().y);
    let note = Rect::from_center_size(pos2(area.left() + 24.0, at.y), vec2(17.0, 17.0));
    icons::note(&p, note, skin().words);
    let name: String = track.name.chars().take(24).collect();
    p.text(at, Align2::LEFT_CENTER, name, font(11.5), skin().words);
}

/// The clips of a layer, which has some of its own from now on.
fn clips_of(app: &mut App, layer: usize) -> &mut Vec<Clip> {
    let length = app.length;
    let layer = &mut app.drawing.layers[layer];
    let spans = layer.spans(length);
    layer.clips.get_or_insert(spans)
}

fn add_clip(app: &mut App, i: usize, scale: &Scale, at: f32) {
    let spans = app.drawing.layers[i].spans(app.length);
    let next = spans.iter().map(|c| c.from).filter(|f| *f > at).fold(app.length, f32::min);
    let last = spans.iter().map(|c| c.to).filter(|t| *t <= at).fold(0.0, f32::max);
    // From the line of the grid before the click, for four bars if they fit.
    let step = scale.step(13.0).max(1.0) * scale.bar;
    let from = ((at / step).floor() * step).max(last);
    let to = (from + scale.bar * 4.0).min(next);
    if to - from < SHORTEST || spans.iter().any(|c| c.holds(at)) {
        return;
    }
    let on = app.drawing.layers[i].name.clone();
    app.remember_on(icons::tracks, "Add clip", &on);
    let length = app.length;
    let fresh = app.drawing.layers[i].fresh_clip(from, to);
    let place = app.drawing.layers[i].put_clip(fresh, length);
    app.arrange.clip = Some((i, place));
    app.retimed();
}

/// The clip that is worked on, or the one of the chosen layer under the playhead.
fn current(app: &App) -> Option<(usize, usize, Clip)> {
    let found = app.arrange.clip.or_else(|| {
        let i = app.drawing.active;
        let spans = app.drawing.layers[i].spans(app.length);
        spans.iter().position(|c| c.holds(app.drawing.clock.now)).map(|c| (i, c))
    });
    let (i, c) = found?;
    Some((i, c, *app.drawing.layers.get(i)?.spans(app.length).get(c)?))
}

fn split(app: &mut App) {
    let now = app.drawing.clock.now;
    let Some((i, c, clip)) = current(app) else {
        return;
    };
    if now - clip.from < SHORTEST || clip.to - now < SHORTEST {
        app.note = "Put the playhead inside the clip to split it there.".into();
        return;
    }
    let on = app.drawing.layers[i].name.clone();
    app.remember_on(icons::steps, "Split clip", &on);
    let clips = clips_of(app, i);
    clips[c] = Clip { to: now, leave: Transition::default(), ..clip };
    clips.insert(c + 1, Clip { from: now, enter: Transition::default(), ..clip });
    app.arrange.clip = Some((i, c + 1));
    app.retimed();
}

fn duplicate(app: &mut App) {
    let Some((i, _, clip)) = current(app) else {
        return;
    };
    let on = app.drawing.layers[i].name.clone();
    app.remember_on(icons::copy, "Copy clip", &on);
    let copy = clip.moved_to(clip.to);
    let length = app.length;
    let place = app.drawing.layers[i].put_clip(copy, length);
    app.arrange.clip = Some((i, place));
    if copy.to > app.length + 0.01 {
        app.set_end(copy.to);
        app.arrange.fit = true;
    }
    app.retimed();
}

fn remove(app: &mut App) {
    let Some((i, c)) = app.arrange.clip.take() else {
        return;
    };
    let on = app.drawing.layers[i].name.clone();
    app.remember_on(icons::bin, "Remove clip", &on);
    let clips = clips_of(app, i);
    if c < clips.len() {
        clips.remove(c);
    }
    app.retimed();
}

/// Overlaps a clip with the one that comes next, on whatever track, and gives
/// both the same transition.
fn cross(app: &mut App) {
    let Some((i, c, clip)) = current(app) else {
        return;
    };
    let after = |k: &Clip| k.to > clip.to + SHORTEST && k.from > clip.from + SHORTEST;
    let next = (app.drawing.layers.iter().enumerate())
        .filter(|(_, l)| l.visible)
        .flat_map(|(l, layer)| {
            layer.spans(app.length).into_iter().enumerate().map(move |(k, o)| (l, k, o))
        })
        .filter(|(l, k, o)| (*l, *k) != (i, c) && after(o))
        .min_by(|a, b| a.2.from.total_cmp(&b.2.from));
    let Some((l, k, other)) = next else {
        app.note = "No clip begins after this one. Give another layer a clip further on.".into();
        return;
    };
    let on = app.drawing.layers[i].name.clone();
    app.remember_on(icons::merge, "Cross clips", &on);
    let way = if clip.leave.way == Way::Cut { Way::Fade } else { clip.leave.way };
    let shared = clip.to - other.from;
    let most = clip.length().min(other.to - clip.to) / 2.0;
    let long = if shared > SHORTEST {
        shared
    } else if clip.leave.way == Way::Cut {
        app.music.bar().min(most)
    } else {
        clip.leave.seconds.min(most)
    };
    let both = Transition { way, seconds: long, side: clip.leave.side };
    // On the same track there is nothing to overlap: one goes, then the other comes.
    if l != i {
        clips_of(app, l)[k].from = clip.to - long;
    }
    clips_of(app, l)[k].enter = both;
    clips_of(app, i)[c].leave = both;
    app.retimed();
}

fn runs(app: &App) -> bool {
    app.film.as_ref().is_some_and(|f| f.runs)
}

/// Cmd or Ctrl leaves the grid for a moment.
fn free(ui: &Ui) -> bool {
    ui.input(|i| i.modifiers.command)
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn words(ui: &mut Ui, text: &str) {
    let text = eframe::egui::RichText::new(text).size(11.5).color(skin().words);
    ui.add(eframe::egui::Label::new(text).selectable(false).truncate());
}

/// A button of the head.
fn push(ui: &mut Ui, text: &str, on: bool) -> Response {
    let words = ui.painter().layout_no_wrap(text.into(), font(11.5), skin().words);
    let (r, hit) = ui.allocate_exact_size(vec2(words.size().x + 16.0, 21.0), Sense::click());
    plate(ui, r, &hit, text, on);
    hit
}

fn button(ui: &Ui, r: Rect, text: &str) -> Response {
    let hit = ui.interact(r, Id::unique("arrange button").with(text), Sense::click());
    plate(ui, r, &hit, text, false);
    hit
}

fn plate(ui: &Ui, r: Rect, hit: &Response, text: &str, on: bool) {
    let fill = if on || hit.hovered() { PRESSED } else { skin().key };
    let ink = if on || hit.hovered() { Color32::WHITE } else { skin().words };
    ui.painter().rect_filled(r, 4.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, font(11.5), ink);
}

/// A field that opens a menu. A jack shows that something is plugged there.
fn field(ui: &Ui, r: Rect, sign: Option<Icon>, text: &str, plugged: bool, id: Id) -> Response {
    let hit = ui.interact(r, id, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if hit.hovered() { PRESSED } else { skin().key });
    let c = pos2(r.left() + 13.0, r.center().y);
    if let Some(sign) = sign {
        sign(p, Rect::from_center_size(c, vec2(15.0, 15.0)), skin().words);
    } else {
        p.circle(c, 4.4, SCREEN, Stroke::new(2.0, if plugged { CABLE } else { skin().dim }));
    }
    let ink = if hit.hovered() { Color32::WHITE } else { skin().words };
    p.text(pos2(r.left() + 27.0, r.center().y), Align2::LEFT_CENTER, text, font(11.5), ink);
    let c = pos2(r.right() - 11.0, r.center().y);
    let tip = [vec2(-3.5, -2.0), vec2(3.5, -2.0), vec2(0.0, 3.0)].map(|v| c + v);
    p.add(Shape::convex_polygon(tip.to_vec(), skin().dim, Stroke::NONE));
    hit
}
