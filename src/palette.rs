//! The plain tools, always at hand on the left of the sheet.

use eframe::egui::{Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use nigredo::film::Stage;
use nigredo::flood;
use nigredo::geometry::{Point, pt};
use nigredo::render::View;
use nigredo::{Ink, Mark, Sample, Settings, Tool};

use crate::app::App;
use crate::icons::{self, Icon};
use crate::sheet;
use crate::stage;
use crate::theme::{PRESSED, skin};

/// What one of its buttons does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plain {
    Select,
    Draw(Tool),
    /// A brush with the colour of the paper.
    Eraser,
}

const ALL: [(Plain, Icon, &str, Key); 7] = [
    (Plain::Select, icons::arrow, "Select: move, turn, resize, copy", Key::V),
    (Plain::Draw(Tool::Brush), icons::brush, "Brush", Key::B),
    (Plain::Eraser, icons::eraser, "Eraser", Key::X),
    (Plain::Draw(Tool::Line), icons::straight, "Line. Hold shift for 45\u{b0}", Key::L),
    (Plain::Draw(Tool::Rectangle), icons::rectangle, "Rectangle. Hold shift for a square", Key::R),
    (Plain::Draw(Tool::Ellipse), icons::ellipse, "Ellipse. Hold shift for a circle", Key::E),
    (Plain::Draw(Tool::Fill), icons::bucket, "Fill what is around a point", Key::F),
];

const WIDE: f32 = 42.0;
/// What it leaves of the sheet when that has a format.
pub const ROOM: f32 = WIDE + 14.0;

/// Where it is, or `None` when there is no room.
pub fn area(free: Rect) -> Option<Rect> {
    let each = ((free.height() - 24.0) / ALL.len() as f32).min(38.0);
    let size = vec2(WIDE, each * ALL.len() as f32 + 6.0);
    (each >= 22.0).then(|| Rect::from_min_size(free.min + vec2(10.0, 10.0), size))
}

pub fn show(app: &mut App, ui: &mut Ui, free: Rect) {
    let Some(area) = area(free) else {
        return;
    };
    ui.interact(area, ui.scope_id().with("palette"), Sense::click_and_drag());
    ui.painter().rect(area, 5.0, skin().panel, Stroke::new(1.0, skin().edge), StrokeKind::Inside);
    let each = (area.height() - 6.0) / ALL.len() as f32;
    for (i, (plain, icon, name, key)) in ALL.into_iter().enumerate() {
        let corner = area.min + vec2(4.0, 3.0 + i as f32 * each);
        let r = Rect::from_min_size(corner, vec2(WIDE - 8.0, each)).shrink2(vec2(0.0, 1.0));
        let hit = ui.interact(r, ui.scope_id().with(("palette", i)), Sense::click());
        let on = app.is_plain(plain);
        if on {
            ui.painter().rect_filled(r, 4.0, PRESSED);
        } else if hit.hovered() {
            ui.painter().rect_filled(r, 4.0, (skin().veil)(18));
        }
        let ink = if on { eframe::egui::Color32::WHITE } else { skin().text };
        let side = 20.0_f32.min(each - 4.0);
        icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(side)), ink);
        if i == 0 {
            let y = r.bottom() + 1.0;
            ui.painter().hline(r.left() + 4.0..=r.right() - 4.0, y, Stroke::new(1.0, skin().edge));
        }
        if hit.on_hover_text(format!("{name} (Shift {})", key.name())).clicked() {
            app.choose_plain(plain);
        }
    }
}

pub fn keys(app: &mut App, ui: &Ui) {
    for (plain, _, _, key) in ALL {
        if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, key)) {
            app.choose_plain(plain);
        }
    }
}

/// How wide a plain tool is until it is told.
pub fn first_width(tool: Tool) -> f32 {
    if tool == Tool::Line { 4.0 } else { 12.0 }
}

/// Where the second end of a line or of a frame goes while shift is held.
pub fn straighten(tool: Tool, from: Point, to: Point) -> Point {
    let (x, y) = (to.x - from.x, to.y - from.y);
    if tool == Tool::Line {
        const STEP: f32 = std::f32::consts::FRAC_PI_4;
        let angle = (y.atan2(x) / STEP).round() * STEP;
        // The point of that line that is the nearest to the hand.
        return from.polar(angle, x * angle.cos() + y * angle.sin());
    }
    let side = x.abs().max(y.abs());
    pt(from.x + side.copysign(x), from.y + side.copysign(y))
}

impl App {
    fn is_plain(&self, plain: Plain) -> bool {
        let draws = !self.select.on && !self.playing;
        match plain {
            Plain::Select => self.select.on,
            Plain::Eraser => draws && self.erasing && self.settings.tool == Tool::Brush,
            Plain::Draw(tool) => draws && !self.erasing && self.settings.tool == tool,
        }
    }

    pub fn choose_plain(&mut self, plain: Plain) {
        if self.wet.is_some() {
            return;
        }
        match plain {
            Plain::Select => {
                self.settle();
                if std::mem::take(&mut self.erasing) {
                    self.settings.ink = Ink::Colour(self.colour);
                }
                self.select.on = !self.select.on;
                self.select.forget();
            }
            Plain::Draw(tool) => self.choose_tool(tool),
            Plain::Eraser => {
                self.choose_tool(Tool::Brush);
                self.erasing = true;
                self.settings.ink = Ink::Paper;
            }
        }
    }

    /// Fills what is around this point with the colour of the hand. It looks at the
    /// drawing as it is without effects: they come over what is drawn.
    pub fn fill(&mut self, at: Point, time: f64) {
        let b = self.place();
        let long = (b.x1 - b.x0).max(b.y1 - b.y0);
        let scale = (1600.0 / long).min(2.0);
        let size = [b.x1 - b.x0, b.y1 - b.y0].map(|v| ((v * scale).round() as u32).max(1));
        let mut seen = match &self.live {
            // On stage a pad is alone: the others may not be there.
            Some(_) => self.drawing.only(stage::under_hand(&self.drawing)),
            None => self.drawing.clone(),
        };
        seen.effects.clear();
        seen.layers.iter_mut().for_each(|l| l.effects.clear());
        seen.groups.iter_mut().for_each(|g| g.effects.clear());
        seen.plays = false;
        let view = View { origin: pt(b.x0, b.y0), scale, paper: Some(seen.paper) };
        let Some(picture) = Stage::still(&seen, &view, size[0], size[1]) else {
            return;
        };
        let (x, y) = ((at.x - b.x0) * scale, (at.y - b.y0) * scale);
        if x < 0.0 || y < 0.0 {
            return;
        }
        let whole = size.map(|v| v as usize);
        let line = flood::outline(picture.data(), whole, [x as usize, y as usize]);
        if line.len() < 3 {
            self.note = "There is nothing to fill there.".into();
            return;
        }
        // It is drawn in a moment, for the films and the loops.
        let step = 0.4 / line.len() as f32;
        let sample = |(i, p): (usize, Point)| Sample {
            at: pt(p.x / scale + b.x0, p.y / scale + b.y0),
            time: time as f32 + i as f32 * step,
            pressure: None,
            sound: 0.0,
        };
        let settings = Settings {
            tool: Tool::Fill,
            ink: self.settings.ink,
            opacity: self.settings.opacity,
            chaos: 0.0,
            ..Settings::default()
        };
        self.wet = Some(Mark {
            settings,
            patch: None,
            samples: line.into_iter().enumerate().map(sample).collect(),
            centre: sheet::centre(b),
            again: stage::again(self),
            place: None,
            twin: None,
            import: None,
        });
        self.lift();
    }
}

/// The corners of a frame on the screen.
pub fn corners(r: Rect) -> [eframe::egui::Pos2; 4] {
    [r.left_top(), pos2(r.right(), r.top()), r.right_bottom(), pos2(r.left(), r.bottom())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_makes_things_straight() {
        let from = pt(10.0, 10.0);
        let near = |a: Point, b: Point| assert!(a.distance(b) < 1e-3, "{a:?} {b:?}");
        near(straighten(Tool::Line, from, pt(110.0, 14.0)), pt(110.0, 10.0));
        near(straighten(Tool::Line, from, pt(8.0, -90.0)), pt(10.0, -90.0));
        near(straighten(Tool::Line, from, pt(100.0, 110.0)), pt(105.0, 105.0));
        near(straighten(Tool::Ellipse, from, pt(-20.0, 60.0)), pt(-40.0, 60.0));
    }
}
