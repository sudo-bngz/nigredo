//! What was done, step after step, and the versions that are kept on purpose.
//! A step is seen on the sheet while the pointer is over its name.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    Align, Align2, FontId, Layout, Popup, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, pos2, vec2,
};
use nigredo::Drawing;

use crate::app::{App, Trial};
use crate::effects::push;
use crate::files;
use crate::icons::{self, Icon};
use crate::layers::{Named, fold_mark, name_field};
use crate::theme::{PRESSED, skin};
use crate::toolbar::{item, menu_frame, slider};

/// What the drawing was, to come back to it. It shares its marks with the drawing,
/// so it costs little.
#[derive(Clone)]
pub struct Moment {
    pub drawing: Arc<Drawing>,
    /// Which drawing of the session it was.
    which: usize,
}

impl Moment {
    pub fn of(d: &Drawing, which: usize) -> Self {
        Self { drawing: Arc::new(Drawing { excerpt: None, ..d.clone() }), which }
    }

    /// Returns which drawing it was.
    pub fn put(&self, d: &mut Drawing) -> usize {
        *d = self.over(d);
        self.which
    }

    /// The drawing as it was, with the music and the time of now.
    pub fn over(&self, now: &Drawing) -> Drawing {
        Drawing {
            clock: now.clock,
            excerpt: now.excerpt.clone(),
            plays: now.plays,
            solo: now.solo.clone(),
            ..(*self.drawing).clone()
        }
    }
}

/// What a step did.
pub struct Done {
    pub icon: Icon,
    pub text: String,
    /// The layer or the group it was done to.
    pub on: String,
}

struct Step {
    done: Done,
    id: u64,
    when: Instant,
    /// The drawing after it. The current step has none: it is the drawing itself.
    moment: Option<Moment>,
}

/// Undo and redo.
pub struct History {
    /// From the oldest. The first one is only where it all began.
    steps: Vec<Step>,
    at: usize,
    /// How many there have been.
    count: u64,
}

const STEPS: usize = 500;
/// How many undone steps are worth being set aside when others take their place.
const WORTH: usize = 3;

impl Default for History {
    fn default() -> Self {
        Self::from("Start")
    }
}

impl History {
    pub fn from(text: &str) -> Self {
        let done = Done { icon: icons::sheet, text: text.into(), on: String::new() };
        let first = Step { done, id: 0, when: Instant::now(), moment: None };
        Self { steps: vec![first], at: 0, count: 0 }
    }

    /// Before a change: `now` is the drawing without it. When the change takes the
    /// place of several steps that were undone, returns how many, and the last.
    pub fn keep(&mut self, now: Moment, done: Done) -> Option<(usize, Moment)> {
        self.steps[self.at].moment = Some(now);
        let mut lost = self.steps.split_off(self.at + 1);
        self.count += 1;
        self.steps.push(Step { done, id: self.count, when: Instant::now(), moment: None });
        if self.steps.len() > STEPS {
            self.steps.remove(0);
        }
        self.at = self.steps.len() - 1;
        let count = lost.len();
        let last = lost.pop().and_then(|s| s.moment);
        last.filter(|_| count >= WORTH).map(|last| (count, last))
    }

    /// Goes to a step, `now` being the drawing at the one it leaves.
    pub fn go(&mut self, to: usize, now: Moment) -> Option<Moment> {
        if to == self.at || to >= self.steps.len() {
            return None;
        }
        self.steps[self.at].moment = Some(now);
        self.at = to;
        self.steps[to].moment.take()
    }

    /// The step before or after.
    pub fn beside(&self, back: bool) -> Option<usize> {
        if back {
            self.at.checked_sub(1)
        } else {
            Some(self.at + 1).filter(|i| *i < self.steps.len())
        }
    }
}

/// What the tab remembers.
#[derive(Default)]
pub struct Tab {
    /// Runs of the same step that show all of them, by the number of the first.
    open: HashSet<u64>,
    /// Where the slider is while it is held.
    held: Option<usize>,
}

enum Wish {
    Go(usize),
    Fold(u64),
    /// Goes back to a version.
    Take(usize),
    Keep,
    Rename(usize),
    Remove(usize),
}

const ROW: f32 = 24.0;
/// From how many steps of the same kind they share a row.
const RUN: usize = 4;

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let mut wish = None;
    let mut seen = None;
    let row = Layout::left_to_right(Align::Center);
    let child = |r: Rect, id: &str| {
        UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))).layout(row).id_salt(id)
    };

    let last = app.history.steps.len() - 1;
    let at = app.panel.past.held.unwrap_or(app.history.at).min(last);
    let head = Rect::from_min_size(area.min, vec2(area.width(), 28.0));
    let mut head = ui.new_child(child(head, "travel"));
    let mut share = at as f32 / last.max(1) as f32;
    let hit = slider(&mut head, 158.0, &mut share, 0.0..=1.0);
    let to = (share * last as f32).round() as usize;
    let count = format!("{at} of {last}");
    head.label(RichText::new(count).size(11.5).color(skin().faint));
    if hit.is_pointer_button_down_on() || hit.dragged() {
        app.panel.past.held = Some(to);
        seen = app.history.steps[to].moment.clone();
    } else if app.panel.past.held.take().is_some() {
        wish = Some(Wish::Go(to));
    }
    hit.on_hover_text("Drag to travel through the steps");

    let list = area.with_min_y(area.top() + 30.0).shrink2(vec2(1.0, 0.0));
    ui.painter().hline(area.x_range(), list.top(), Stroke::new(1.0, skin().line));
    let mut list = ui.new_child(UiBuilder::new().max_rect(list).id_salt("steps"));
    ScrollArea::vertical().auto_shrink(false).id_salt("history").show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        versions(app, ui, &mut wish, &mut seen);
        title(ui, "Steps", None);
        steps(app, ui, &mut wish, &mut seen);
        ui.add_space(8.0);
    });
    app.try_on(seen.map(Trial::Moment));
    if let Some(wish) = wish {
        grant(app, wish);
    }
}

fn title(ui: &mut Ui, text: &str, button: Option<&str>) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let font = FontId::proportional(12.5);
    let at = pos2(r.left() + 9.0, r.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, text, font, skin().text);
    let Some(button) = button else {
        return false;
    };
    let layout = Layout::right_to_left(Align::Center);
    let place = UiBuilder::new().max_rect(r.shrink2(vec2(9.0, 0.0))).layout(layout);
    push(&mut ui.new_child(place), button).on_hover_text(KEEP).clicked()
}

const KEEP: &str = "Keeps the drawing as it is now under a name (Cmd/Ctrl K). \
                    Versions are saved in the file.";

fn versions(app: &mut App, ui: &mut Ui, wish: &mut Option<Wish>, seen: &mut Option<Moment>) {
    if title(ui, "Versions", Some("Keep this version")) {
        *wish = Some(Wish::Keep);
    }
    let all = app.files.versions().to_vec();
    if all.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let text = "Keep one before a big change. It is saved in the file, unlike the steps.";
        let font = FontId::proportional(11.0);
        let words = ui.painter().layout(text.into(), font, skin().faint, r.width() - 20.0);
        ui.painter().galley(r.min + vec2(9.0, 0.0), words, skin().faint);
    }
    // The latest first, as for the steps.
    for (k, v) in all.iter().enumerate().rev() {
        let (r, hit) = line(ui, ROW + 2.0, false);
        let ink = if v.kept { skin().text } else { skin().faint };
        let icon = if v.kept { icons::bookmark } else { icons::back as Icon };
        icon(ui.painter(), spot(r), ink);
        let words = Rect::from_min_max(
            pos2(r.left() + 32.0, r.top() + 3.0),
            pos2(r.right() - 58.0, r.bottom() - 3.0),
        );
        if !name_field(app, ui, Named::Version(k), false, words) {
            let p = ui.painter().with_clip_rect(words.expand2(vec2(0.0, 4.0)));
            let font = FontId::proportional(12.5);
            p.text(words.left_center(), Align2::LEFT_CENTER, &v.name, font, ink);
        }
        age(ui, r, files::seconds().saturating_sub(v.time));
        if hit.hovered() {
            let which = app.files.which();
            *seen = Some(Moment { drawing: v.drawing.clone(), which });
        }
        if hit.double_clicked() {
            *wish = Some(Wish::Rename(k));
        } else if hit.clicked() {
            *wish = Some(Wish::Take(k));
        }
        Popup::context_menu(&hit).frame(menu_frame()).show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if item(ui, icons::back, "Go back to it", "", None).clicked() {
                *wish = Some(Wish::Take(k));
            }
            let name = if v.kept { "Rename" } else { "Keep it under a name" };
            if item(ui, icons::rename, name, "", None).clicked() {
                *wish = Some(Wish::Rename(k));
            }
            if item(ui, icons::bin, "Remove", "", None).clicked() {
                *wish = Some(Wish::Remove(k));
            }
        });
        if !v.kept {
            hit.on_hover_text("Undone steps that others took the place of. Not saved in the file.");
        }
    }
}

fn line(ui: &mut Ui, height: f32, on: bool) -> (Rect, Response) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if on {
        ui.painter().rect_filled(r, 0.0, skin().picked);
        ui.painter().rect_filled(r.with_max_x(r.left() + 3.0), 0.0, PRESSED);
    } else if hit.hovered() {
        ui.painter().rect_filled(r, 0.0, skin().hover);
    }
    (r, hit)
}

fn spot(r: Rect) -> Rect {
    Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(15.0, 15.0))
}

fn age(ui: &Ui, r: Rect, seconds: u64) {
    let text = match seconds {
        0..60 => "now".to_owned(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        86_400..172_800 => "1 day".to_owned(),
        _ => format!("{} days", seconds / 86_400),
    };
    let at = pos2(r.right() - 10.0, r.center().y);
    ui.painter().text(at, Align2::RIGHT_CENTER, text, FontId::proportional(10.5), skin().faint);
}

fn steps(app: &App, ui: &mut Ui, wish: &mut Option<Wish>, seen: &mut Option<Moment>) {
    let h = &app.history;
    let now = app.panel.past.held.unwrap_or(h.at);
    let mut end = h.steps.len();
    let runs = h.steps.chunk_by(|a, b| a.done.text == b.done.text && a.done.on == b.done.on);
    let runs: Vec<&[Step]> = runs.collect();
    for run in runs.into_iter().rev() {
        let (from, last) = (end - run.len(), end - 1);
        end = from;
        let many = run.len() >= RUN;
        // One of its middle cannot be shown by a single row.
        let inside = (from..last).contains(&now);
        let open = many && (inside || app.panel.past.open.contains(&run[0].id));
        if many {
            let (r, hit) = line(ui, ROW, last == now && !open);
            let text = format!("{} \u{d7} {}", run[0].done.text, run.len());
            words(ui, r, &run[run.len() - 1], &text, 0.0, last > now && !inside);
            let fold =
                Rect::from_center_size(pos2(r.right() - 12.0, r.center().y), vec2(24.0, ROW));
            let turn = ui.interact(fold, hit.id.with("fold"), Sense::click());
            let ink = if turn.hovered() { skin().lit } else { skin().faint };
            fold_mark(ui, fold.center(), !open, ink);
            if turn.clicked() && !inside {
                *wish = Some(Wish::Fold(run[0].id));
            } else if hit.clicked() {
                *wish = Some(Wish::Go(last));
            }
            if hit.hovered() {
                seen.clone_from(&run[run.len() - 1].moment);
            }
            if !open {
                continue;
            }
        }
        for (k, step) in run.iter().enumerate().rev() {
            let i = from + k;
            let (r, hit) = line(ui, ROW, i == now);
            let inset = if many { 14.0 } else { 0.0 };
            words(ui, r, step, &step.done.text, inset, i > now);
            age(ui, r, step.when.elapsed().as_secs());
            if hit.hovered() {
                seen.clone_from(&step.moment);
            }
            if hit.clicked() {
                *wish = Some(Wish::Go(i));
            }
        }
    }
}

/// A step that was undone is fainter.
fn words(ui: &Ui, r: Rect, step: &Step, text: &str, inset: f32, undone: bool) {
    let ink = if undone { skin().faint } else { skin().text };
    (step.done.icon)(ui.painter(), spot(r).translate(vec2(inset, 0.0)), ink);
    let p = ui.painter().with_clip_rect(r.with_max_x(r.right() - 48.0));
    let at = pos2(r.left() + 32.0 + inset, r.center().y);
    let drawn = p.text(at, Align2::LEFT_CENTER, text, FontId::proportional(12.5), ink);
    let at = pos2(drawn.right() + 7.0, r.center().y + 0.5);
    let small = FontId::proportional(10.5);
    p.text(at, Align2::LEFT_CENTER, &step.done.on, small, skin().faint);
}

fn grant(app: &mut App, wish: Wish) {
    app.try_on(None);
    match wish {
        Wish::Go(i) => app.travel(i),
        Wish::Fold(id) => {
            let open = &mut app.panel.past.open;
            if !open.remove(&id) {
                open.insert(id);
            }
        }
        Wish::Take(k) => {
            let Some(v) = app.files.versions().get(k).cloned() else {
                return;
            };
            app.remember_on(icons::bookmark, "Back to a version", &v.name);
            let which = app.files.which();
            app.put(&Moment { drawing: v.drawing, which });
        }
        Wish::Keep => keep(app),
        Wish::Rename(k) => {
            let name = app.files.versions().get(k).map(|v| v.name.clone()).unwrap_or_default();
            app.panel.rename(Named::Version(k), &name, false);
        }
        Wish::Remove(k) => app.files.remove_version(k),
    }
}

/// Keeps the drawing as it is, and lets its name be typed.
pub fn keep(app: &mut App) {
    let drawing = Moment::of(&app.drawing, 0).drawing;
    let k = app.files.keep_version(drawing);
    app.panel.open = true;
    app.panel.history = true;
    let name = app.files.versions()[k].name.clone();
    app.panel.rename(Named::Version(k), &name, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(seed: u64) -> Moment {
        Moment::of(&Drawing::with_seed(seed), 0)
    }

    fn done(text: &str) -> Done {
        Done { icon: icons::sheet, text: text.into(), on: String::new() }
    }

    #[test]
    fn any_step_can_be_reached_and_left() {
        let mut h = History::default();
        // The drawing is 0, then 1, 2, 3.
        for seed in 0..3 {
            assert!(h.keep(moment(seed), done("Step")).is_none());
        }
        let seed = |m: Option<Moment>| m.map(|m| m.drawing.seed);
        assert_eq!(seed(h.go(1, moment(3))), Some(1));
        assert_eq!(seed(h.go(3, moment(1))), Some(3));
        assert_eq!(seed(h.go(0, moment(3))), Some(0));
        assert!(h.go(0, moment(0)).is_none() && h.go(9, moment(0)).is_none());
        assert_eq!((h.beside(true), h.beside(false)), (None, Some(1)));
        // Another way from here: the three undone steps are given back.
        let (count, last) = h.keep(moment(0), done("Other")).unwrap();
        assert_eq!((count, last.drawing.seed), (3, 3));
        assert_eq!((h.steps.len(), h.at), (2, 1));
    }

    #[test]
    fn the_oldest_steps_are_forgotten() {
        let mut h = History::default();
        for seed in 0..STEPS as u64 + 10 {
            h.keep(moment(seed), done("Step"));
        }
        assert_eq!((h.steps.len(), h.at), (STEPS, STEPS - 1));
        assert_eq!(h.steps[0].moment.as_ref().map(|m| m.drawing.seed), Some(11));
    }
}
