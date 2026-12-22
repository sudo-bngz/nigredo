//! The panel of the layers.

use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    Align, Align2, Color32, ColorImage, Context, CursorIcon, FontId, Key, Layout, Popup, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle,
    TextureOptions, Ui, UiBuilder, pos2, vec2,
};
use nigredo::film::Stage;
use nigredo::geometry::{Bounds, pt};
use nigredo::render::View;
use nigredo::{Blend, Colour, Drawing, Layer, Placed};

use crate::app::App;
use crate::icons::{self, Icon};
use crate::surface::same;
use crate::toolbar::{FAINT, PRESSED, TEXT, item, label, menu_frame, slider};

pub const WIDTH: f32 = 218.0;
const ROW: f32 = 46.0;
const THUMB: f32 = 38.0;
const BACK: Color32 = Color32::from_rgb(232, 232, 232);
const EDGE: Color32 = Color32::from_rgb(150, 150, 150);
const PICKED: Color32 = Color32::from_rgb(196, 207, 222);

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    /// The layer whose name is being typed, and that name.
    renaming: Option<(usize, String)>,
    /// The layer being carried.
    carried: Option<usize>,
    thumbs: Option<Thumbs>,
}

impl Panel {
    /// Whether the keyboard belongs to it.
    pub fn types(&self) -> bool {
        self.renaming.is_some()
    }

    pub fn area(&self, free: Rect) -> Rect {
        free.with_min_x(free.right() - WIDTH)
    }
}

/// What a click asks for. Nothing changes while the panel is being drawn.
enum Wish {
    Pick(usize),
    Show(usize),
    /// Hides all the others, or shows them again.
    Alone(usize),
    Lock(usize),
    Name(usize, String),
    Blend(Blend),
    Carry(usize, usize),
    Add,
    Copy,
    Merge,
    Remove,
}

pub fn show(app: &mut App, ui: &mut Ui, free: Rect) {
    let area = app.panel.area(free);
    ui.painter().rect_filled(area, 0.0, BACK);
    ui.painter().vline(area.left(), area.y_range(), Stroke::new(1.0, EDGE));
    // Takes the clicks that fall between its buttons.
    ui.interact(area, ui.scope_id().with("layers"), Sense::click_and_drag());
    let mut wish = None;
    let place = |r: Rect| UiBuilder::new().max_rect(r);
    let active = app.drawing.active;

    let head = Rect::from_min_size(area.min, vec2(WIDTH, 30.0)).shrink2(vec2(10.0, 0.0));
    let row = Layout::left_to_right(Align::Center);
    let mut head = ui.new_child(place(head).layout(row).id_salt("head"));
    head.label(RichText::new("Layers").size(14.0).color(TEXT));
    head.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if tool(ui, icons::clear, true).on_hover_text("Close (Cmd/Ctrl L)").clicked() {
            app.panel.open = false;
        }
    });

    let look = Rect::from_min_size(area.min + vec2(0.0, 30.0), vec2(WIDTH, 28.0));
    let mut look = ui.new_child(place(look.shrink2(vec2(10.0, 0.0))).layout(row).id_salt("look"));
    let blend = app.drawing.layers[active].blend;
    let text = RichText::new(format!("{} \u{23f7}", blend.name())).size(11.5).color(TEXT);
    let button = look.add_sized(
        vec2(72.0, 20.0),
        eframe::egui::Label::new(text).selectable(false).sense(Sense::click()),
    );
    let hint = "How it mixes with what is under it";
    Popup::menu(&button.on_hover_text(hint)).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for b in Blend::ALL {
            if item(ui, icons::layers, b.name(), "", Some(b == blend)).clicked() {
                wish = Some(Wish::Blend(b));
            }
        }
    });
    let mut opacity = app.drawing.layers[active].opacity;
    slider(&mut look, 74.0, &mut opacity, 0.0..=1.0);
    label(&mut look, &format!("{:.0} %", opacity * 100.0));
    app.fade_layer(ui, opacity);

    let foot = area.with_min_y(area.bottom() - 34.0);
    ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, EDGE));
    let mut foot = ui.new_child(place(foot.shrink2(vec2(10.0, 0.0))).layout(row).id_salt("foot"));
    let merges = can_merge(&app.drawing);
    let several = app.drawing.layers.len() > 1;
    for (icon, hint, on, make) in [
        (icons::plus as Icon, "New layer (Cmd/Ctrl Shift N)", true, Wish::Add),
        (icons::copy, "Copy this layer", true, Wish::Copy),
        (icons::merge, MERGE, merges, Wish::Merge),
        (icons::bin, "Remove this layer. Cmd/Ctrl Z brings it back.", several, Wish::Remove),
    ] {
        if tool(&mut foot, icon, on).on_hover_text(hint).clicked() && on {
            wish = Some(make);
        }
        foot.add_space(12.0);
    }

    let list =
        Rect::from_min_max(area.min + vec2(1.0, 60.0), pos2(area.right(), area.bottom() - 35.0));
    let mut list = ui.new_child(place(list).id_salt("list"));
    ScrollArea::vertical().auto_shrink(false).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        rows(app, ui, &mut wish);
    });
    if let Some(wish) = wish {
        grant(app, wish);
    }
}

const MERGE: &str = "Merge with the layer under it. Both have to be Normal, at 100 %, \
                     and the upper one without erasing.";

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
        && low.lanes.is_empty()
        && high.lanes.is_empty()
        && low.is_plain()
        && high.is_plain()
        && !high.erases()
        && low.visible
        && high.visible
}

fn rows(app: &mut App, ui: &mut Ui, wish: &mut Option<Wish>) {
    let count = app.drawing.layers.len();
    let top = ui.cursor().top();
    let place = app.place();
    let thumbs = app.panel.thumbs.get_or_insert_with(|| Thumbs::new(ui.ctx().clone()));
    thumbs.receive(ui.ctx());
    // The layer on top comes first.
    for i in (0..count).rev() {
        let layer = &app.drawing.layers[i];
        let (r, hit) = ui.allocate_exact_size(vec2(WIDTH - 1.0, ROW), Sense::click_and_drag());
        let active = i == app.drawing.active;
        let ink = if layer.visible { TEXT } else { FAINT };
        if active || app.panel.carried == Some(i) {
            ui.painter().rect_filled(r, 0.0, PICKED);
        }
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, Color32::from_gray(205)));

        let eye = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(26.0, ROW));
        let eye_hit = ui.interact(eye, hit.id.with("eye"), Sense::click());
        let picture = if layer.visible { icons::eye } else { icons::shut };
        picture(ui.painter(), Rect::from_center_size(eye.center(), vec2(18.0, 18.0)), ink);
        let eye_hit = eye_hit.on_hover_text("Show or hide. Alt: only this one");
        if eye_hit.clicked() {
            let alone = ui.input(|i| i.modifiers.alt);
            *wish = Some(if alone { Wish::Alone(i) } else { Wish::Show(i) });
        }

        let shape = crate::sheet::size(place);
        let frame = Rect::from_min_size(pos2(r.left() + 34.0, r.top() + 4.0), vec2(THUMB, THUMB));
        let small = crate::sheet::fit(shape, frame);
        let [red, green, blue] = app.drawing.paper;
        ui.painter().rect_filled(small, 0.0, Color32::from_rgb(red, green, blue));
        if let Some(texture) = thumbs.of(&app.drawing, layer, place) {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), small, whole, Color32::WHITE);
        }
        ui.painter().rect_stroke(small, 0.0, Stroke::new(1.0, EDGE), StrokeKind::Outside);

        let words = Rect::from_min_max(
            pos2(r.left() + 82.0, r.top() + 6.0),
            pos2(r.right() - 28.0, r.bottom() - 5.0),
        );
        match &mut app.panel.renaming {
            Some((which, name)) if *which == i => {
                let field = words.with_max_y(words.top() + 20.0);
                let edit = TextEdit::singleline(name).font(FontId::proportional(13.0));
                let edit = ui.put(field, edit.desired_width(field.width()));
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    app.panel.renaming = None;
                } else if edit.lost_focus() {
                    *wish = Some(Wish::Name(i, name.clone()));
                } else {
                    edit.request_focus();
                }
            }
            _ => {
                let p = ui.painter().with_clip_rect(words.expand2(vec2(0.0, 6.0)));
                p.text(
                    words.left_top(),
                    Align2::LEFT_TOP,
                    &layer.name,
                    FontId::proportional(13.0),
                    ink,
                );
                let marks = match layer.marks.len() {
                    1 => "1 mark".to_owned(),
                    n => format!("{n} marks"),
                };
                let mut about = marks;
                if layer.blend != Blend::Normal {
                    about += &format!(", {}", layer.blend.name().to_lowercase());
                }
                if layer.opacity < 1.0 {
                    about += &format!(", {:.0} %", layer.opacity * 100.0);
                }
                p.text(
                    words.left_bottom(),
                    Align2::LEFT_BOTTOM,
                    about,
                    FontId::proportional(10.5),
                    FAINT,
                );
            }
        }

        let lock = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), vec2(24.0, ROW));
        let lock_hit = ui.interact(lock, hit.id.with("lock"), Sense::click());
        if layer.locked || lock_hit.hovered() || hit.hovered() {
            let picture = if layer.locked { icons::locked } else { icons::unlocked };
            let ink = if layer.locked { TEXT } else { FAINT };
            picture(ui.painter(), Rect::from_center_size(lock.center(), vec2(16.0, 16.0)), ink);
        }
        if lock_hit.on_hover_text("Lock: nothing can be drawn on it").clicked() {
            *wish = Some(Wish::Lock(i));
        }

        if hit.double_clicked() {
            app.panel.renaming = Some((i, layer.name.clone()));
        } else if hit.clicked() {
            *wish = Some(Wish::Pick(i));
        }
        if hit.drag_started() && app.panel.renaming.is_none() {
            app.panel.carried = Some(i);
        }
        if app.panel.carried == Some(i) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
                // The gap between two rows, counted from the top.
                let gap = ((at.y - top) / ROW).round().clamp(0.0, count as f32) as usize;
                let y = top + gap as f32 * ROW;
                let line = Stroke::new(3.0, PRESSED);
                ui.ctx().debug_painter().hline(r.x_range(), y, line);
                if hit.drag_stopped() {
                    let from = count - 1 - i;
                    let to = if gap > from { gap - 1 } else { gap };
                    *wish = Some(Wish::Carry(i, count - 1 - to));
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                app.panel.carried = None;
            }
        }
    }
    let live: Vec<&[Placed]> = app.drawing.layers.iter().map(|l| &l.marks[..]).collect();
    thumbs.tidy(&live);
}

fn grant(app: &mut App, wish: Wish) {
    if let Wish::Pick(i) = wish {
        app.choose_layer(i);
        return;
    }
    app.remember();
    app.settle();
    let d = &mut app.drawing;
    let active = d.active;
    match wish {
        Wish::Pick(_) => {}
        Wish::Show(i) => d.layers[i].visible ^= true,
        Wish::Alone(i) => alone(d, i),
        Wish::Lock(i) => d.layers[i].locked ^= true,
        Wish::Name(i, name) => {
            if !name.trim().is_empty() {
                name.trim().clone_into(&mut d.layers[i].name);
            }
            app.panel.renaming = None;
        }
        Wish::Blend(blend) => d.layers[active].blend = blend,
        Wish::Carry(from, to) => {
            let layer = d.layers.remove(from);
            d.layers.insert(to, layer);
            d.active = to;
            app.panel.carried = None;
        }
        Wish::Add => {
            app.add_layer();
            return;
        }
        Wish::Copy => {
            let mut copy = d.layers[active].clone();
            copy.name += " copy";
            copy.locked = false;
            d.layers.insert(active + 1, copy);
            d.active += 1;
        }
        Wish::Merge => {
            let above = d.layers.remove(active);
            d.active -= 1;
            d.layers[active - 1].marks.extend(above.marks);
        }
        Wish::Remove => {
            d.layers.remove(active);
            d.active = active.min(d.layers.len() - 1);
        }
    }
    app.redraw_layers();
}

/// Hides all the other layers, or shows them again.
pub fn alone(d: &mut Drawing, i: usize) {
    let alone = d.layers.iter().enumerate().all(|(k, l)| l.visible == (k == i));
    d.layers.iter_mut().enumerate().for_each(|(k, l)| l.visible = alone || k == i);
}

/// A small button with an icon.
fn tool(ui: &mut Ui, icon: Icon, on: bool) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if on && hit.hovered() {
        ui.painter().rect_filled(r, 3.0, Color32::from_gray(210));
    }
    icon(ui.painter(), r.shrink(3.0), if on { TEXT } else { Color32::from_gray(180) });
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
            let shown = Layer { visible: true, opacity: 1.0, ..layer.clone() };
            let only = Drawing {
                layers: vec![Layer { blend: Blend::Normal, ..shown }],
                active: 0,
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

/// What the drawing was, to come back to it.
#[derive(Clone)]
pub struct Moment {
    layers: Vec<Layer>,
    active: usize,
    seed: u64,
    /// Which drawing of the session it was.
    which: usize,
}

impl Moment {
    pub fn of(d: &Drawing, which: usize) -> Self {
        Self { layers: d.layers.clone(), active: d.active, seed: d.seed, which }
    }

    /// Returns which drawing it was.
    pub fn put(self, d: &mut Drawing) -> usize {
        (d.layers, d.active, d.seed) = (self.layers, self.active, self.seed);
        self.which
    }
}

/// Undo and redo. A moment shares its marks with the drawing, so it costs little.
#[derive(Default)]
pub struct History {
    past: Vec<Moment>,
    future: Vec<Moment>,
}

const MOMENTS: usize = 200;

impl History {
    pub fn keep(&mut self, now: Moment) {
        self.future.clear();
        self.past.push(now);
        if self.past.len() > MOMENTS {
            self.past.remove(0);
        }
    }

    pub fn step(&mut self, back: bool, now: Moment) -> Option<Moment> {
        let (from, to) = if back {
            (&mut self.past, &mut self.future)
        } else {
            (&mut self.future, &mut self.past)
        };
        let then = from.pop()?;
        to.push(now);
        Some(then)
    }
}
