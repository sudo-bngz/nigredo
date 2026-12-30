//! The formats that the sheet can take, and the guides drawn over it.

use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Stroke, Vec2, pos2, vec2};
use nigredo::Drawing;
use nigredo::geometry::{Bounds, Point, pt};
use nigredo::project::Paper;

/// A picture of a known size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub name: &'static str,
    /// In pixels.
    pub width: u32,
    pub height: u32,
    /// Pixels per inch.
    pub density: u32,
}

const fn sheet(name: &'static str, width: u32, height: u32, density: u32) -> Sheet {
    Sheet { name, width, height, density }
}

pub const SHEETS: [Sheet; 11] = [
    sheet("Reel or story, 9:16", 1080, 1920, 72),
    sheet("Instagram post, 4:5", 1080, 1350, 72),
    sheet("Instagram square", 1080, 1080, 72),
    sheet("Full HD", 1920, 1080, 72),
    sheet("4K", 3840, 2160, 72),
    sheet("A4 portrait, 300 ppi", 2480, 3508, 300),
    sheet("A4 landscape, 300 ppi", 3508, 2480, 300),
    sheet("A3 portrait, 300 ppi", 3508, 4961, 300),
    sheet("A3 landscape, 300 ppi", 4961, 3508, 300),
    sheet("12\" record sleeve, 300 ppi", 3720, 3720, 300),
    sheet("Record label, 300 ppi", 1181, 1181, 300),
];

/// The points of a sheet, whatever its shape: about as many as in the window,
/// so that a tool of a given size weighs the same on all of them.
const POINTS: f32 = 1200.0 * 740.0;

impl From<Paper> for Sheet {
    fn from(p: Paper) -> Self {
        let own = Self { name: "Custom", width: p.width, height: p.height, density: p.density };
        // Under its name again, if it still has one.
        let same = |s: &&Self| Self { name: own.name, ..**s } == own;
        SHEETS.iter().find(same).copied().unwrap_or(own)
    }
}

impl Sheet {
    pub fn custom(width: u32, height: u32) -> Self {
        sheet("Custom", width, height, 72)
    }

    /// The part of the plane it takes around this centre. It is larger than
    /// usual when that is needed to hold all that was already drawn.
    pub fn around(&self, centre: Point, drawing: &Drawing) -> Bounds {
        let ratio = self.width as f32 / self.height as f32;
        let mut half = (POINTS / ratio).sqrt() / 2.0;
        for at in drawing.placed().flat_map(|p| &p.mark.samples).map(|s| s.at) {
            let (x, y) = ((at.x - centre.x).abs(), (at.y - centre.y).abs());
            half = half.max(y * 1.06).max(x * 1.06 / ratio);
        }
        Bounds {
            x0: centre.x - half * ratio,
            y0: centre.y - half,
            x1: centre.x + half * ratio,
            y1: centre.y + half,
        }
    }

    /// Whether an application lays its own buttons and text over it.
    pub fn is_covered(&self) -> bool {
        self.width * 16 == self.height * 9
    }
}

pub fn size(b: Bounds) -> Vec2 {
    vec2(b.x1 - b.x0, b.y1 - b.y0)
}

pub fn centre(b: Bounds) -> Point {
    pt((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

/// The largest rectangle with these proportions, in the middle of another.
pub fn fit(size: Vec2, into: Rect) -> Rect {
    let zoom = (into.width() / size.x).min(into.height() / size.y).max(0.01);
    Rect::from_center_size(into.center(), size * zoom)
}

/// The centre, where mirrors and kaleidoscopes turn, the thirds, and the zones
/// that Instagram covers. Seen here only: none of it is exported.
pub fn guides(p: &Painter, r: Rect, sheet: Option<Sheet>) {
    let line = |a, b, strong: bool| {
        // Two tones, to be seen on any paper.
        let ink = if strong { 210 } else { 110 };
        p.line_segment([a, b], Stroke::new(1.0, Color32::from_black_alpha(ink / 2)));
        let light = Stroke::new(1.0, Color32::from_white_alpha(ink / 2));
        p.line_segment([a + vec2(1.0, 1.0), b + vec2(1.0, 1.0)], light);
    };
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        line(at(third, 0.0), at(third, 1.0), false);
        line(at(0.0, third), at(1.0, third), false);
    }
    let c = r.center();
    line(c - vec2(12.0, 0.0), c + vec2(12.0, 0.0), true);
    line(c - vec2(0.0, 12.0), c + vec2(0.0, 12.0), true);
    if !sheet.is_some_and(|s| s.is_covered()) {
        return;
    }
    // What Meta asks to keep clear on a Reel.
    let (top, bottom, side) = (0.14, 0.65, 0.06);
    let veil = Color32::from_rgba_unmultiplied(222, 170, 48, 46);
    for (a, b) in [
        (at(0.0, 0.0), at(1.0, top)),
        (at(0.0, bottom), at(1.0, 1.0)),
        (at(0.0, top), at(side, bottom)),
        (at(1.0 - side, top), at(1.0, bottom)),
    ] {
        p.rect_filled(Rect::from_min_max(a, b), 0.0, veil);
    }
    if r.width() > 150.0 {
        let font = FontId::proportional(11.0);
        let ink = Color32::from_rgb(222, 170, 48);
        let texts = [(top / 2.0, "Name and buttons"), (0.83, "Caption and sound")];
        for (y, text) in texts {
            p.text(at(0.5, y), Align2::CENTER_CENTER, text, font.clone(), ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use nigredo::{Mark, Sample, Settings};

    use super::*;

    #[test]
    fn a_format_holds_the_drawing_and_gives_exact_pixels() {
        let centre_was = pt(600.0, 400.0);
        let mut drawing = Drawing::with_seed(1);
        for wide in [false, true] {
            if wide {
                let at = |x| Sample { at: pt(x, 700.0), time: 0.0, pressure: None, sound: 0.0 };
                let samples = vec![at(20.0), at(1100.0)];
                let settings = Settings::default();
                drawing.draw(Mark {
                    settings,
                    patch: None,
                    samples,
                    centre: centre_was,
                    again: None,
                    place: None,
                    twin: None,
                    import: None,
                });
            }
            for sheet in SHEETS {
                let place = sheet.around(centre_was, &drawing);
                let middle = centre(place);
                assert!((middle.x - 600.0).abs() < 0.01 && (middle.y - 400.0).abs() < 0.01);
                // One scale gives both sides, to the pixel.
                let unit = sheet.width as f32 / (place.x1 - place.x0);
                let pixels = size(place) * unit;
                assert_eq!(pixels.x.round() as u32, sheet.width, "{sheet:?}");
                assert_eq!(pixels.y.round() as u32, sheet.height, "{sheet:?}");
                for at in drawing.placed().flat_map(|p| &p.mark.samples).map(|s| s.at) {
                    assert!(at.x > place.x0 && at.x < place.x1, "{sheet:?} cuts the drawing");
                    assert!(at.y > place.y0 && at.y < place.y1, "{sheet:?} cuts the drawing");
                }
            }
        }
    }
}
