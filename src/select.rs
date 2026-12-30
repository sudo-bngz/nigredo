//! Chooses marks that are drawn already, and moves, turns, resizes, copies or
//! throws them away.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{
    Color32, CursorIcon, Event, Key, Modifiers, Popup, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
};
use nigredo::geometry::{Bounds, Placement, Point, pt};
use nigredo::{Layer, Mark, Placed};

use crate::app::App;
use crate::icons::{self, Icon};
use crate::palette::corners;
use crate::theme::skin;
use crate::toolbar::{item, label, link, menu_frame};

/// How near the hand has to be to a handle, on the screen.
const NEAR: f32 = 9.0;
/// How far over the frame the handle that turns it is.
const STEM: f32 = 24.0;

#[derive(Default)]
pub struct Select {
    pub on: bool,
    /// The numbers of the marks that are chosen, in the layer being drawn on.
    chosen: HashSet<usize>,
    hold: Option<Hold>,
    /// What was copied.
    copied: Vec<Placed>,
    /// The space that the marks take, and for which marks it was measured.
    frame: Option<(Vec<Known>, Option<Bounds>)>,
}

/// The number of a mark and where it is in memory, which changes when it does.
type Known = (usize, usize);

/// What the hand is doing.
enum Hold {
    /// Goes round marks to choose them, with those that were chosen before.
    /// A click chooses what is `under` it.
    Round {
        from: Point,
        to: Point,
        before: HashSet<usize>,
        under: Option<usize>,
    },
    Change {
        way: Way,
        from: Point,
        frame: Bounds,
        before: Vec<(usize, Arc<Mark>)>,
        now: Placement,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Move,
    /// From this corner, the opposite one staying where it is.
    Size(usize),
    Turn,
}

fn still() -> Placement {
    Placement::new(pt(0.0, 0.0), 1.0, 0.0, (false, false))
}

fn middle(b: Bounds) -> Point {
    pt((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

/// In the order of [`corners`].
fn ends(b: Bounds) -> [Point; 4] {
    [pt(b.x0, b.y0), pt(b.x1, b.y0), pt(b.x1, b.y1), pt(b.x0, b.y1)]
}

/// What a hand that went from one point to another does to a frame.
fn changed(way: Way, b: Bounds, from: Point, to: Point, steady: bool) -> Placement {
    match way {
        Way::Move => {
            let (mut x, mut y) = (to.x - from.x, to.y - from.y);
            if steady {
                if x.abs() > y.abs() { y = 0.0 } else { x = 0.0 }
            }
            still().shifted(x, y)
        }
        Way::Size(corner) => {
            let fixed = ends(b)[(corner + 2) % 4];
            let (x, y) = (from.x - fixed.x, from.y - fixed.y);
            // How far it went along the line between the two corners.
            let along = (to.x - fixed.x) * x + (to.y - fixed.y) * y;
            let scale = (along / (x * x + y * y).max(1.0)).clamp(0.02, 50.0);
            Placement::new(fixed, scale, 0.0, (false, false))
        }
        Way::Turn => {
            let c = middle(b);
            let angle = |p: Point| (p.y - c.y).atan2(p.x - c.x);
            let mut turn = angle(to) - angle(from);
            if steady {
                const STEP: f32 = std::f32::consts::PI / 12.0;
                turn = (turn / STEP).round() * STEP;
            }
            Placement::new(c, 1.0, turn, (false, false))
        }
    }
}

/// Whether one is as wide and as high as the other, or nearly.
fn covers(b: Bounds, sheet: Bounds) -> bool {
    const NEARLY: f32 = 6.0;
    b.x1 - b.x0 > sheet.x1 - sheet.x0 - NEARLY && b.y1 - b.y0 > sheet.y1 - sheet.y0 - NEARLY
}

fn moved(mark: &Mark, by: &Placement) -> Mark {
    let place = mark.place.map_or(*by, |p| p.then(by));
    Mark { place: Some(place), ..mark.clone() }
}

impl Select {
    pub fn forget(&mut self) {
        self.chosen.clear();
        self.hold = None;
    }

    /// Takes the hand, with one mark chosen.
    pub fn choose(&mut self, id: usize) {
        self.forget();
        self.on = true;
        self.chosen.insert(id);
    }

    pub fn holds(&self) -> bool {
        self.hold.is_some()
    }
}

/// What can be done to the marks that are chosen.
#[derive(Clone, Copy)]
enum Deed {
    Copy,
    Throw,
    Colour,
    Front,
    Back,
    Flip,
    /// To another layer, or to a new one.
    Layer(Option<usize>),
}

impl App {
    fn mine(&self) -> &Layer {
        &self.drawing.layers[self.drawing.active]
    }

    /// The places of the marks that are chosen, in their layer.
    fn chosen(&self) -> Vec<usize> {
        let marks = self.mine().marks.iter().enumerate();
        marks.filter(|(_, p)| self.select.chosen.contains(&p.id)).map(|(i, _)| i).collect()
    }

    /// The space that the marks that are chosen take.
    fn frame(&mut self) -> Option<Bounds> {
        let layer = &self.drawing.layers[self.drawing.active];
        let marks = || layer.marks.iter().filter(|p| self.select.chosen.contains(&p.id));
        let now: Vec<_> = marks().map(|p| (p.id, Arc::as_ptr(&p.mark) as usize)).collect();
        match &self.select.frame {
            Some((then, frame)) if *then == now => *frame,
            _ => {
                let all = marks().filter_map(|p| self.drawing.bounds(layer, p));
                let frame = all.reduce(Bounds::union);
                self.select.frame = Some((now, frame));
                frame
            }
        }
    }

    fn on_screen(&self, p: Point) -> Pos2 {
        let b = self.place();
        let zoom = self.canvas.width() / (b.x1 - b.x0);
        self.canvas.min + vec2(p.x - b.x0, p.y - b.y0) * zoom
    }

    fn screen_frame(&self, b: Bounds) -> Rect {
        Rect::from_min_max(self.on_screen(pt(b.x0, b.y0)), self.on_screen(pt(b.x1, b.y1)))
    }

    /// Which handle is under the pointer, or what is inside.
    fn way_at(&mut self, pos: Pos2) -> Option<Way> {
        let r = self.frame().map(|b| self.screen_frame(b))?;
        let turn = r.center_top() - vec2(0.0, STEM);
        if turn.distance(pos) < NEAR {
            return Some(Way::Turn);
        }
        let corner = corners(r).iter().position(|c| c.distance(pos) < NEAR);
        corner.map(Way::Size).or_else(|| r.contains(pos).then_some(Way::Move))
    }

    /// The mark that is seen at a point: of this layer first, then of the others.
    fn seen_at(&self, at: Point, here: bool) -> Option<(usize, usize)> {
        let d = &self.drawing;
        let hit = |l: usize| {
            let layer = &d.layers[l];
            if layer.locked || !d.shows(layer) {
                return None;
            }
            layer.marks.iter().rposition(|p| d.touches(layer, p, at)).map(|i| (l, i))
        };
        let others = (0..d.layers.len()).rev().filter(|l| *l != d.active && !here);
        hit(d.active).or_else(|| others.into_iter().find_map(hit))
    }

    pub fn select_press(&mut self, pos: Pos2, at: Point, shift: bool) {
        self.note.clear();
        let way = self.way_at(pos);
        if let Some(way) = way.filter(|w| *w != Way::Move) {
            self.take_hold(way, at);
            return;
        }
        let Some((l, i)) = self.seen_at(at, shift) else {
            if way.is_some() && !shift {
                // Between the marks that are chosen.
                self.take_hold(Way::Move, at);
                return;
            }
            let before = if shift { self.select.chosen.clone() } else { HashSet::new() };
            self.select.chosen.clone_from(&before);
            self.select.hold = Some(Hold::Round { from: at, to: at, before, under: None });
            return;
        };
        if l != self.drawing.active {
            self.select.forget();
            self.choose_layer(l);
        }
        let id = self.mine().marks[i].id;
        if shift {
            if !self.select.chosen.remove(&id) {
                self.select.chosen.insert(id);
            }
            return;
        }
        if !self.select.chosen.contains(&id) {
            if self.is_background(l, i) {
                self.select.chosen.clear();
                let (before, under) = (HashSet::new(), Some(id));
                self.select.hold = Some(Hold::Round { from: at, to: at, before, under });
                return;
            }
            self.select.chosen = HashSet::from([id]);
        }
        self.take_hold(Way::Move, at);
    }

    /// Whether a mark covers the whole sheet: what is drawn on it is what is wanted.
    fn is_background(&self, l: usize, i: usize) -> bool {
        let layer = &self.drawing.layers[l];
        let bounds = self.drawing.bounds(layer, &layer.marks[i]);
        bounds.is_some_and(|b| covers(b, self.place()))
    }

    fn take_hold(&mut self, way: Way, from: Point) {
        let Some(frame) = self.frame() else {
            return;
        };
        if self.mine().locked {
            self.note = format!("{} is locked: its marks stay where they are.", self.mine().name);
            return;
        }
        let marks = &self.mine().marks;
        let before = self.chosen().into_iter().map(|i| (i, marks[i].mark.clone())).collect();
        self.select.hold = Some(Hold::Change { way, from, frame, before, now: still() });
    }

    pub fn select_drag(&mut self, at: Point, steady: bool) {
        let mut hold = self.select.hold.take();
        match &mut hold {
            Some(Hold::Round { to, .. }) => *to = at,
            Some(Hold::Change { way, from, frame, before, now }) => {
                let next = changed(*way, *frame, *from, at, steady);
                let starts = *now == still();
                if next != *now && !(starts && at.distance(*from) < 1.5) {
                    if starts {
                        let (icon, text): (Icon, _) = match way {
                            Way::Move => (icons::shift, "Move marks"),
                            Way::Size(_) => (icons::shift, "Resize marks"),
                            Way::Turn => (icons::shift, "Turn marks"),
                        };
                        self.hold(icon, text, &self.mine().name.clone());
                    }
                    *now = next;
                    let marks = &mut self.drawing.layers[self.drawing.active].marks;
                    for (i, mark) in before {
                        marks[*i].mark = Arc::new(moved(mark, now));
                    }
                    self.changed();
                    if self.film.is_none() && self.live.is_none() {
                        self.tune();
                    }
                }
            }
            None => {}
        }
        self.select.hold = hold;
    }

    pub fn select_lift(&mut self) {
        if let Some(Hold::Round { from, to, before, under }) = self.select.hold.take() {
            let round = Bounds::of([from, to]).filter(|_| from.distance(to) > 2.0);
            let Some(r) = round else {
                self.select.chosen.extend(under);
                return;
            };
            let layer = self.mine();
            if layer.locked || !self.drawing.shows(layer) {
                return;
            }
            let met = |p: &&Placed| {
                let b = self.drawing.bounds(layer, p).filter(|b| !covers(*b, self.place()));
                b.is_some_and(|b| b.x0 < r.x1 && b.x1 > r.x0 && b.y0 < r.y1 && b.y1 > r.y0)
            };
            let met: Vec<usize> = layer.marks.iter().filter(met).map(|p| p.id).collect();
            self.select.chosen = before.into_iter().chain(met).collect();
        }
    }

    pub fn select_keys(&mut self, ui: &Ui) {
        if !self.select.on || self.wet.is_some() || self.select.holds() {
            return;
        }
        let hit = |m, key| ui.input_mut(|i| i.consume_key(m, key));
        if hit(Modifiers::COMMAND, Key::A) {
            self.select.chosen = self.mine().marks.iter().map(|p| p.id).collect();
        }
        let asks = |wanted: fn(&Event) -> bool| {
            ui.input_mut(|i| {
                let found = i.events.iter().position(wanted);
                found.map(|at| i.events.remove(at)).is_some()
            })
        };
        if asks(|e| matches!(e, Event::Paste(_))) && !self.select.copied.is_empty() {
            self.remember(icons::copy, "Paste marks");
            let copied = self.select.copied.clone();
            self.add_copies(&copied);
        }
        if self.chosen().is_empty() {
            if hit(Modifiers::NONE, Key::Escape) {
                self.select.on = false;
            }
            return;
        }
        let cut = asks(|e| matches!(e, Event::Cut));
        if cut || asks(|e| matches!(e, Event::Copy)) {
            let marks = &self.mine().marks;
            self.select.copied = self.chosen().into_iter().map(|i| marks[i].clone()).collect();
            // Without something there, the system does not say that it is pasted.
            ui.ctx().copy_text("Marks of nigredo".into());
        }
        let arranges = self.arrange.open;
        if hit(Modifiers::NONE, Key::Escape) {
            self.select.forget();
        } else if cut || hit(Modifiers::NONE, Key::Delete) || hit(Modifiers::NONE, Key::Backspace) {
            self.do_to_marks(Deed::Throw);
        } else if !arranges && hit(Modifiers::COMMAND, Key::D) {
            self.do_to_marks(Deed::Copy);
        }
        for (key, x, y) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            let far = if hit(Modifiers::SHIFT, key) {
                10.0
            } else if hit(Modifiers::NONE, key) {
                1.0
            } else {
                continue;
            };
            self.place_marks("Move marks", &still().shifted(x * far, y * far));
        }
    }

    fn place_marks(&mut self, text: &str, by: &Placement) {
        if self.mine().locked {
            return;
        }
        self.remember(icons::shift, text);
        for i in self.chosen() {
            let mark = &mut self.drawing.layers[self.drawing.active].marks[i].mark;
            *mark = Arc::new(moved(mark, by));
        }
        self.redraw_layers();
    }

    /// Puts copies a little lower, and chooses them.
    fn add_copies(&mut self, marks: &[Placed]) {
        let aside = still().shifted(14.0, 14.0);
        self.select.chosen.clear();
        for (id, p) in (self.drawing.next_id()..).zip(marks) {
            let twin = Some(p.mark.twin.unwrap_or(p.id));
            let mark = Arc::new(Mark { twin, ..moved(&p.mark, &aside) });
            self.drawing.layers[self.drawing.active].marks.push(Placed { id, mark, ..p.clone() });
            self.select.chosen.insert(id);
        }
        self.redraw_layers();
    }

    fn do_to_marks(&mut self, deed: Deed) {
        let which = self.chosen();
        if which.is_empty() {
            return;
        }
        if self.mine().locked {
            self.note = format!("{} is locked.", self.mine().name);
            return;
        }
        let active = self.drawing.active;
        let (icon, text): (Icon, _) = match deed {
            Deed::Copy => (icons::copy, "Duplicate marks"),
            Deed::Throw => (icons::bin, "Delete marks"),
            Deed::Colour => (icons::colour, "Recolor marks"),
            Deed::Front | Deed::Back => (icons::layers, "Reorder marks"),
            Deed::Flip => {
                if let Some(b) = self.frame() {
                    let flip = Placement::new(middle(b), 1.0, 0.0, (true, false));
                    self.place_marks("Flip marks", &flip);
                }
                return;
            }
            Deed::Layer(_) => (icons::layers, "Move marks to a layer"),
        };
        self.remember(icon, text);
        let chosen = self.select.chosen.clone();
        let layer = &mut self.drawing.layers[active];
        match deed {
            Deed::Copy => {
                let marks: Vec<Placed> = which.iter().map(|i| layer.marks[*i].clone()).collect();
                self.add_copies(&marks);
                return;
            }
            Deed::Throw => layer.marks.retain(|p| !chosen.contains(&p.id)),
            Deed::Colour => {
                for i in which {
                    let mark = Arc::make_mut(&mut layer.marks[i].mark);
                    (mark.settings.ink, mark.settings.opacity) =
                        (self.settings.ink, self.settings.opacity);
                }
            }
            Deed::Front => layer.marks.sort_by_key(|p| chosen.contains(&p.id)),
            Deed::Back => layer.marks.sort_by_key(|p| !chosen.contains(&p.id)),
            Deed::Flip => {}
            Deed::Layer(to) => {
                let (mine, rest) = layer.marks.drain(..).partition(|p| chosen.contains(&p.id));
                layer.marks = rest;
                match to {
                    Some(to) => self.drawing.active = to,
                    None => self.add_layer(),
                }
                let mine: Vec<Placed> = mine;
                self.drawing.layers[self.drawing.active].marks.extend(mine);
            }
        }
        self.redraw_layers();
    }

    /// The frame around the marks that are chosen, over the sheet.
    pub fn show_selection(&mut self, ui: &Ui) {
        if !self.select.on {
            return;
        }
        let p = ui.painter().with_clip_rect(self.table);
        let (dark, light) = (Color32::from_black_alpha(150), Color32::WHITE);
        let ring = |points: Vec<Pos2>| {
            // Seen on any colour.
            for (width, ink) in [(3.0, dark), (1.2, light)] {
                p.add(eframe::egui::Shape::closed_line(points.clone(), Stroke::new(width, ink)));
            }
        };
        let (frame, now, way) = match &self.select.hold {
            Some(Hold::Round { from, to, .. }) => {
                let r = Rect::from_two_pos(self.on_screen(*from), self.on_screen(*to));
                p.rect_filled(r, 0.0, skin().gold.gamma_multiply(0.12));
                p.rect_stroke(r, 0.0, Stroke::new(1.0, skin().gold), StrokeKind::Middle);
                return;
            }
            Some(Hold::Change { frame, now, way, .. }) => (Some(*frame), *now, Some(*way)),
            None => (self.frame(), still(), None),
        };
        let Some(frame) = frame else {
            return;
        };
        let points = ends(frame).map(|c| self.on_screen(now.apply(c)));
        ring(points.to_vec());
        if way.is_some() {
            return;
        }
        let handle = |c: Pos2| {
            let r = Rect::from_center_size(c, Vec2::splat(9.0));
            p.rect(r, 1.5, light, Stroke::new(1.2, dark), StrokeKind::Outside);
        };
        points.into_iter().for_each(handle);
        let top = pos2((points[0].x + points[1].x) / 2.0, points[0].y);
        let knob = top - vec2(0.0, STEM);
        p.line_segment([top, knob], Stroke::new(3.0, dark));
        p.line_segment([top, knob], Stroke::new(1.2, light));
        p.circle(knob, 5.0, skin().gold, Stroke::new(1.2, dark));
    }

    /// What the pointer looks like over a place.
    pub fn select_cursor(&mut self, pos: Pos2) -> CursorIcon {
        let way = if self.select.on { self.way_at(pos) } else { None };
        match (&self.select.hold, way) {
            (Some(Hold::Change { way: Way::Turn, .. }), _) => CursorIcon::Grabbing,
            (_, Some(Way::Turn)) => CursorIcon::Grab,
            (_, Some(Way::Size(0 | 2))) => CursorIcon::ResizeNwSe,
            (_, Some(Way::Size(_))) => CursorIcon::ResizeNeSw,
            (_, Some(Way::Move)) => CursorIcon::Move,
            _ => CursorIcon::Default,
        }
    }

    /// Its part of the strip under the toolbar.
    pub fn select_options(&mut self, ui: &mut Ui) {
        let count = self.chosen().len();
        if count == 0 {
            label(ui, "Click a mark, or drag round several. Shift adds one or takes it away.");
            return;
        }
        label(ui, &if count == 1 { "1 mark".to_owned() } else { format!("{count} marks") });
        let mut deed = None;
        for (name, hint, does) in [
            ("Duplicate", "Cmd/Ctrl D", Deed::Copy),
            ("Delete", "Backspace", Deed::Throw),
            ("Use this color", "The color and the opacity of the toolbar", Deed::Colour),
            ("To front", "Over the others of the layer", Deed::Front),
            ("To back", "Under the others of the layer", Deed::Back),
            ("Flip", "Left and right", Deed::Flip),
        ] {
            if link(ui, name).on_hover_text(hint).clicked() {
                deed = Some(does);
            }
        }
        let to = link(ui, "To a layer \u{23f7}");
        Popup::menu(&to).frame(menu_frame()).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if item(ui, icons::plus, "New layer", "", None).clicked() {
                deed = Some(Deed::Layer(None));
            }
            for (i, layer) in self.drawing.layers.iter().enumerate().rev() {
                if i != self.drawing.active
                    && !layer.locked
                    && item(ui, icons::layers, &layer.name, "", None).clicked()
                {
                    deed = Some(Deed::Layer(Some(i)));
                }
            }
        });
        if let Some(deed) = deed {
            self.do_to_marks(deed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Bounds = Bounds { x0: 0.0, y0: 0.0, x1: 100.0, y1: 50.0 };

    fn near(a: Point, b: Point) {
        assert!(a.distance(b) < 1e-3, "{a:?} {b:?}");
    }

    #[test]
    fn a_corner_resizes_from_the_opposite_one() {
        let by = changed(Way::Size(2), FRAME, pt(100.0, 50.0), pt(200.0, 100.0), false);
        near(by.apply(pt(0.0, 0.0)), pt(0.0, 0.0));
        near(by.apply(pt(50.0, 50.0)), pt(100.0, 100.0));
        // It does not turn inside out.
        let by = changed(Way::Size(2), FRAME, pt(100.0, 50.0), pt(-90.0, -90.0), false);
        assert!(by.is_sane());
    }

    #[test]
    fn shift_keeps_things_steady() {
        let by = changed(Way::Move, FRAME, pt(10.0, 10.0), pt(60.0, 15.0), true);
        near(by.apply(pt(1.0, 1.0)), pt(51.0, 1.0));
        // A bit more than a quarter of a turn, from the top.
        let by = changed(Way::Turn, FRAME, pt(50.0, -20.0), pt(100.0, 28.0), true);
        near(by.apply(pt(50.0, 0.0)), pt(75.0, 25.0));
    }

    #[test]
    fn one_change_after_another_is_the_two_together() {
        let turn = changed(Way::Turn, FRAME, pt(50.0, 0.0), pt(80.0, 60.0), false);
        let shift = still().shifted(7.0, -3.0);
        let p = pt(12.0, 34.0);
        near(turn.then(&shift).apply(p), shift.apply(turn.apply(p)));
        near(turn.undo(turn.apply(p)), p);
    }
}
