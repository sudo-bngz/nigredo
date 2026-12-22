//! Icons drawn with the painter, on a 24 by 24 grid.

use std::f32::consts::TAU;

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use nigredo::Colour;

pub type Icon = fn(&Painter, Rect, Color32);

fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    r.min + Vec2::new(x, y) * (r.width() / 24.0)
}

fn line(p: &Painter, r: Rect, width: f32, c: Color32, points: &[(f32, f32)]) {
    let points = points.iter().map(|&(x, y)| at(r, x, y)).collect();
    p.add(Shape::line(points, Stroke::new(width, c)));
}

/// Fills a convex polygon.
fn fill(p: &Painter, r: Rect, c: Color32, points: &[(f32, f32)]) {
    let points = points.iter().map(|&(x, y)| at(r, x, y)).collect();
    p.add(Shape::convex_polygon(points, c, Stroke::NONE));
}

fn solid([r, g, b]: Colour) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn style(p: &Painter, r: Rect, c: Color32, line: bool) {
    let faint = c.gamma_multiply(0.3);
    let (ring, disc) = if line { (c, faint) } else { (faint, c) };
    p.circle_stroke(at(r, 6.5, 12.0), 5.5, Stroke::new(1.8, ring));
    p.circle_filled(at(r, 19.0, 12.0), 6.0, disc);
}

pub fn style_line(p: &Painter, r: Rect, c: Color32) {
    style(p, r, c, true);
}

pub fn style_fill(p: &Painter, r: Rect, c: Color32) {
    style(p, r, c, false);
}

pub fn clear(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.8, c, &[(4.0, 4.0), (20.0, 20.0)]);
    line(p, r, 1.8, c, &[(20.0, 4.0), (4.0, 20.0)]);
}

pub fn wheel(p: &Painter, r: Rect, active: Colour) {
    const PARTS: usize = 24;
    for i in 0..PARTS {
        let ends = [i, i + 1].map(|k| {
            let a = TAU * k as f32 / PARTS as f32;
            (12.0 + a.cos() * 11.0, 12.0 + a.sin() * 11.0)
        });
        let hue = i as f32 / PARTS as f32;
        let c = eframe::egui::ecolor::Hsva::new(hue, 0.65, 0.9, 1.0).into();
        fill(p, r, c, &[(12.0, 12.0), ends[0], ends[1]]);
    }
    p.circle(at(r, 12.0, 12.0), 5.5, solid(active), Stroke::new(1.5, Color32::WHITE));
}

pub fn swatches(p: &Painter, r: Rect, front: Colour, back: Colour) {
    for (x, colour) in [(9.0, back), (2.0, front)] {
        let square = Rect::from_min_max(at(r, x, x), at(r, x + 13.0, x + 13.0));
        let edge = Stroke::new(1.0, Color32::from_gray(90));
        p.rect(square, 0.0, solid(colour), edge, StrokeKind::Inside);
    }
}

pub fn shape(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(3.0, 15.0), (6.0, 7.0), (12.0, 11.0), (13.0, 17.0), (8.0, 21.0)]);
    fill(p, r, c, &[(11.0, 10.5), (15.0, 3.0), (21.0, 8.0), (19.0, 15.0), (12.5, 17.3)]);
}

pub fn speed(p: &Painter, r: Rect, c: Color32) {
    for (y, x) in [(7.0, 5.0), (12.0, 1.0), (17.0, 6.0)] {
        line(p, r, 1.5, c, &[(x, y), (12.0, y)]);
    }
    fill(p, r, c, &[(13.0, 4.0), (23.0, 12.0), (13.0, 20.0), (15.5, 12.0)]);
}

pub fn ink(p: &Painter, r: Rect, c: Color32) {
    for i in 0..40 {
        let t = i as f32 / 39.0;
        let y = 12.0 - (t * TAU).sin() * 6.0;
        let radius = 0.6 + 2.6 * (t * TAU / 2.0).sin();
        p.circle_filled(at(r, 3.0 + 18.0 * t, y), radius * r.width() / 24.0, c);
    }
}

pub fn blot(p: &Painter, r: Rect, c: Color32) {
    for (x, y, radius) in
        [(9.0, 13.0, 6.0), (15.0, 9.0, 4.0), (20.0, 16.0, 2.2), (18.0, 3.5, 1.4), (4.0, 4.5, 1.6)]
    {
        p.circle_filled(at(r, x, y), radius * r.width() / 24.0, c);
    }
}

pub fn shard(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(3.0, 20.0), (8.0, 3.0), (12.0, 15.0)]);
    fill(p, r, c, &[(11.0, 8.0), (21.0, 3.0), (14.0, 14.0)]);
    fill(p, r, c, &[(14.0, 21.0), (20.0, 11.0), (22.0, 19.0)]);
}

pub fn mirror(p: &Painter, r: Rect, c: Color32) {
    for y in [3.0, 9.0, 15.0, 21.0] {
        line(p, r, 1.4, c, &[(12.0, y - 1.5), (12.0, y + 1.5)]);
    }
    fill(p, r, c, &[(9.0, 5.0), (9.0, 19.0), (1.5, 19.0)]);
    let hollow = [(15.0, 5.0), (15.0, 19.0), (22.5, 19.0), (15.0, 5.0)];
    line(p, r, 1.3, c, &hollow);
}

pub fn switcher(p: &Painter, r: Rect, _: Color32) {
    for (x, y, colour) in
        [(9.0, 9.0, [214, 82, 82]), (15.0, 9.0, [235, 190, 70]), (12.0, 15.0, [84, 140, 200])]
    {
        p.circle(at(r, x, y), 5.0, solid(colour), Stroke::new(0.8, Color32::WHITE));
    }
}

pub fn blind(p: &Painter, r: Rect, c: Color32) {
    for side in [-1.0, 1.0] {
        let lid: Vec<_> = (0..=12)
            .map(|i| {
                let t = i as f32 / 12.0;
                (2.0 + 20.0 * t, 12.0 + side * (t * TAU / 2.0).sin() * 6.0)
            })
            .collect();
        line(p, r, 1.4, c, &lid);
    }
    p.circle_filled(at(r, 12.0, 12.0), 3.0, c);
    line(p, r, 1.8, c, &[(4.0, 21.0), (20.0, 3.0)]);
}

pub fn die(p: &Painter, r: Rect, c: Color32) {
    let square = Rect::from_min_max(at(r, 3.0, 3.0), at(r, 21.0, 21.0));
    p.rect_stroke(square, 3.0, Stroke::new(1.6, c), StrokeKind::Inside);
    for (x, y) in [(8.0, 8.0), (16.0, 8.0), (12.0, 12.0), (8.0, 16.0), (16.0, 16.0)] {
        p.circle_filled(at(r, x, y), 1.6, c);
    }
}

pub fn export(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.8, c, &[(12.0, 3.0), (12.0, 14.0)]);
    line(p, r, 1.8, c, &[(7.5, 10.0), (12.0, 14.5), (16.5, 10.0)]);
    line(p, r, 1.8, c, &[(3.0, 14.0), (3.0, 20.0), (21.0, 20.0), (21.0, 14.0)]);
}

pub fn help(p: &Painter, r: Rect, c: Color32) {
    p.circle_stroke(r.center(), 9.5, Stroke::new(1.6, c));
    p.text(r.center(), Align2::CENTER_CENTER, "?", FontId::proportional(15.0), c);
}

pub fn hide(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.8, c, &[(4.0, 4.0), (20.0, 4.0)]);
    line(p, r, 1.8, c, &[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]);
}

pub fn curved(p: &Painter, r: Rect, c: Color32) {
    let wave: Vec<_> =
        (0..=16).map(|i| (3.0 + i as f32 * 1.125, 12.0 - (i as f32 * 0.39).sin() * 6.0)).collect();
    line(p, r, 1.4, c, &wave);
}

pub fn angular(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.4, c, &[(3.0, 15.0), (8.0, 6.0), (14.0, 18.0), (21.0, 8.0)]);
}
