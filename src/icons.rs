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

pub fn letters(p: &Painter, r: Rect, c: Color32) {
    p.text(at(r, 8.5, 13.0), Align2::CENTER_CENTER, "A", FontId::proportional(20.0), c);
    p.text(at(r, 18.0, 6.0), Align2::CENTER_CENTER, "g", FontId::proportional(12.0), c);
    p.text(at(r, 19.0, 18.5), Align2::CENTER_CENTER, "7", FontId::proportional(10.0), c);
}

pub fn web(p: &Painter, r: Rect, c: Color32) {
    // Straight threads whose envelope is a curve.
    for i in 0..=6 {
        let t = i as f32 * 3.0;
        line(p, r, 1.0, c, &[(3.0, 3.0 + t), (3.0 + t, 21.0)]);
        line(p, r, 0.8, c, &[(21.0, 21.0 - t), (21.0 - t, 3.0)]);
    }
}

pub fn roots(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 2.4, c, &[(12.0, 2.0), (11.0, 8.0), (13.0, 13.0)]);
    line(p, r, 1.5, c, &[(13.0, 13.0), (11.0, 17.0), (12.0, 22.0)]);
    line(p, r, 1.5, c, &[(11.0, 8.0), (6.0, 11.0), (4.0, 17.0), (2.0, 19.0)]);
    line(p, r, 1.5, c, &[(13.0, 13.0), (17.0, 15.0), (19.0, 20.0)]);
    line(p, r, 1.0, c, &[(6.0, 11.0), (8.0, 15.0), (7.0, 20.0)]);
    line(p, r, 1.0, c, &[(17.0, 15.0), (22.0, 15.0)]);
}

pub fn bristle(p: &Painter, r: Rect, c: Color32) {
    for (i, (from, to)) in
        [(2.0, 19.0), (4.0, 22.0), (1.0, 14.0), (3.0, 23.0), (6.0, 20.0), (2.0, 17.0)]
            .into_iter()
            .enumerate()
    {
        let y = 4.0 + i as f32 * 3.2;
        let width = if i % 2 == 0 { 1.8 } else { 1.0 };
        line(p, r, width, c, &[(from, y + 1.5), ((from + to) / 2.0, y - 0.5), (to, y)]);
    }
}

/// The arrow that chooses.
pub fn arrow(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(6.0, 2.5), (18.5, 14.0), (6.0, 19.5)]);
    line(p, r, 2.6, c, &[(11.0, 13.0), (14.5, 21.0)]);
}

pub fn brush(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 2.6, c, &[(21.0, 3.0), (12.5, 11.5)]);
    fill(p, r, c, &[(9.5, 11.0), (13.5, 15.0), (10.0, 19.0), (3.0, 21.0), (5.5, 14.0)]);
}

pub fn eraser(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(14.0, 3.0), (21.0, 10.0), (15.0, 16.0), (8.0, 9.0)]);
    let rest = [(8.0, 9.0), (3.0, 14.0), (8.5, 19.5), (11.5, 19.5), (15.0, 16.0)];
    line(p, r, 1.5, c, &rest);
    line(p, r, 1.5, c, &[(8.5, 20.5), (21.0, 20.5)]);
}

pub fn straight(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 2.0, c, &[(4.0, 20.0), (20.0, 4.0)]);
}

pub fn rectangle(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.8, c, &[(3.0, 5.5), (21.0, 5.5), (21.0, 18.5), (3.0, 18.5), (3.0, 4.6)]);
}

pub fn ellipse(p: &Painter, r: Rect, c: Color32) {
    let size = Vec2::new(9.0, 7.5) * (r.width() / 24.0);
    let stroke = Stroke::new(1.8, c);
    p.add(eframe::egui::epaint::EllipseShape::stroke(at(r, 12.0, 12.0), size, stroke));
}

pub fn bucket(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(4.0, 12.5), (17.0, 11.0), (10.5, 18.5)]);
    line(p, r, 1.6, c, &[(10.0, 4.0), (18.0, 11.5), (10.5, 19.0), (3.0, 12.0), (12.0, 3.0)]);
    p.circle_filled(at(r, 20.5, 18.5), 2.0 * r.width() / 24.0, c);
    fill(p, r, c, &[(20.5, 13.0), (22.2, 17.6), (18.8, 17.6)]);
}

pub fn mic(p: &Painter, r: Rect, c: Color32) {
    p.rect_filled(Rect::from_min_max(at(r, 9.0, 2.0), at(r, 15.0, 14.0)), 3.0, c);
    let cradle: Vec<_> = (0..=10)
        .map(|i| {
            let a = TAU / 2.0 * i as f32 / 10.0;
            (12.0 - a.cos() * 7.0, 10.0 + a.sin() * 7.5)
        })
        .collect();
    line(p, r, 1.5, c, &cradle);
    line(p, r, 1.5, c, &[(12.0, 17.5), (12.0, 22.0)]);
    line(p, r, 1.5, c, &[(8.0, 22.0), (16.0, 22.0)]);
}

pub fn kaleidoscope(p: &Painter, r: Rect, c: Color32) {
    for i in 0..6 {
        let a = TAU * i as f32 / 6.0;
        let on = |turn: f32, radius: f32| {
            (12.0 + (a + turn).cos() * radius, 12.0 + (a + turn).sin() * radius)
        };
        fill(p, r, c, &[on(0.0, 2.5), on(0.35, 7.0), on(0.0, 11.0), on(-0.35, 7.0)]);
    }
}

pub fn echo(p: &Painter, r: Rect, c: Color32) {
    for (i, radius) in [10.5, 7.5, 5.0, 3.0].into_iter().enumerate() {
        let ink = c.gamma_multiply(1.0 - i as f32 * 0.22);
        p.circle_stroke(r.center(), radius * r.width() / 24.0, Stroke::new(1.5, ink));
    }
}

pub fn displace(p: &Painter, r: Rect, c: Color32) {
    for row in 0..4 {
        let wave: Vec<_> = (0..=16)
            .map(|i| {
                let x = 2.0 + i as f32 * 1.25;
                let swell = (-((x - 13.0) / 5.0).powi(2)).exp() * 4.5;
                (x, 7.0 + row as f32 * 4.5 - swell)
            })
            .collect();
        line(p, r, 1.4, c, &wave);
    }
}

pub fn glitch(p: &Painter, r: Rect, c: Color32) {
    for (y, x, h) in [(3.0, 5.0, 4.0), (8.0, 9.0, 3.0), (12.0, 2.0, 2.0), (15.0, 6.0, 6.0)] {
        p.rect_filled(Rect::from_min_max(at(r, x, y), at(r, x + 13.0, y + h)), 0.0, c);
    }
}

pub fn gradient(p: &Painter, r: Rect, c: Color32) {
    for i in 0..10 {
        let x = 2.0 + i as f32 * 2.0;
        let part = Rect::from_min_max(at(r, x, 4.0), at(r, x + 2.0, 20.0));
        p.rect_filled(part, 0.0, c.gamma_multiply(1.0 - i as f32 / 10.0));
    }
}

pub fn sound(p: &Painter, r: Rect, c: Color32) {
    for (i, h) in [3.0, 7.0, 10.0, 5.0, 8.0, 2.5].into_iter().enumerate() {
        let x = 3.0 + i as f32 * 3.6;
        line(p, r, 2.0, c, &[(x, 12.0 - h), (x, 12.0 + h)]);
    }
}

pub fn cables(p: &Painter, r: Rect, c: Color32) {
    let sag: Vec<_> = (0..=14)
        .map(|i| {
            let t = i as f32 / 14.0;
            (4.0 + 16.0 * t, 6.0 + 4.0 * t + 40.0 * t * (1.0 - t))
        })
        .collect();
    line(p, r, 1.8, c, &sag);
    for (x, y) in [(4.0, 6.0), (20.0, 10.0)] {
        p.circle_stroke(at(r, x, y), 3.0 * r.width() / 24.0, Stroke::new(1.6, c));
    }
}

pub fn hand(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(3.0, 21.0), (5.0, 15.0), (9.0, 19.0)]);
    fill(p, r, c, &[(6.0, 14.0), (17.0, 3.0), (21.0, 7.0), (10.0, 18.0)]);
}

pub fn sheet(p: &Painter, r: Rect, c: Color32) {
    let page = [(5.0, 2.0), (15.0, 2.0), (20.0, 7.0), (20.0, 22.0), (5.0, 22.0), (5.0, 2.0)];
    line(p, r, 1.6, c, &page);
    line(p, r, 1.4, c, &[(15.0, 2.0), (15.0, 7.0), (20.0, 7.0)]);
}

pub fn colour(p: &Painter, r: Rect, _: Color32) {
    for i in 0..6 {
        let a = TAU * i as f32 / 6.0;
        let c = eframe::egui::ecolor::Hsva::new(i as f32 / 6.0, 0.65, 0.9, 1.0);
        p.circle_filled(
            at(r, 12.0 + a.cos() * 7.0, 12.0 + a.sin() * 7.0),
            3.4 * r.width() / 24.0,
            c,
        );
    }
}

pub fn shift(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.6, c, &[(12.0, 4.0), (12.0, 20.0)]);
    line(p, r, 1.6, c, &[(4.0, 12.0), (20.0, 12.0)]);
    for (tip, a, b) in [
        ((12.0, 1.0), (9.0, 5.5), (15.0, 5.5)),
        ((12.0, 23.0), (15.0, 18.5), (9.0, 18.5)),
        ((1.0, 12.0), (5.5, 15.0), (5.5, 9.0)),
        ((23.0, 12.0), (18.5, 9.0), (18.5, 15.0)),
    ] {
        fill(p, r, c, &[tip, a, b]);
    }
}

pub fn vca(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.6, c, &[(6.0, 4.0), (19.0, 12.0), (6.0, 20.0), (6.0, 4.0)]);
    line(p, r, 1.6, c, &[(1.0, 12.0), (6.0, 12.0)]);
    line(p, r, 1.6, c, &[(19.0, 12.0), (23.0, 12.0)]);
}

pub fn mixer(p: &Painter, r: Rect, c: Color32) {
    for (x, y) in [(5.0, 8.0), (12.0, 15.0), (19.0, 6.0)] {
        line(p, r, 1.4, c, &[(x, 3.0), (x, 21.0)]);
        fill(
            p,
            r,
            c,
            &[(x - 3.0, y - 2.0), (x + 3.0, y - 2.0), (x + 3.0, y + 2.0), (x - 3.0, y + 2.0)],
        );
    }
}

pub fn steps(p: &Painter, r: Rect, c: Color32) {
    for (i, h) in [6.0, 12.0, 8.0, 18.0, 10.0].into_iter().enumerate() {
        let x = 3.0 + i as f32 * 4.0;
        p.rect_filled(Rect::from_min_max(at(r, x, 21.0 - h), at(r, x + 3.0, 21.0)), 0.0, c);
    }
}

pub fn terrain(p: &Painter, r: Rect, c: Color32) {
    line(
        p,
        r,
        1.6,
        c,
        &[(2.0, 20.0), (8.0, 8.0), (12.0, 15.0), (16.0, 5.0), (22.0, 20.0), (2.0, 20.0)],
    );
}

pub fn envelope(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.7, c, &[(2.0, 20.0), (8.0, 4.0), (13.0, 12.0), (22.0, 20.0)]);
}

pub fn combine(p: &Painter, r: Rect, c: Color32) {
    line(p, r, 1.6, c, &[(2.0, 5.0), (9.0, 12.0), (2.0, 19.0)]);
    line(p, r, 1.6, c, &[(9.0, 12.0), (22.0, 12.0)]);
    p.circle_filled(at(r, 9.0, 12.0), 2.6 * r.width() / 24.0, c);
}

pub fn play(p: &Painter, r: Rect, c: Color32) {
    fill(p, r, c, &[(6.0, 3.0), (21.0, 12.0), (6.0, 21.0)]);
}

pub fn pause(p: &Painter, r: Rect, c: Color32) {
    for x in [6.0, 14.0] {
        p.rect_filled(Rect::from_min_max(at(r, x, 4.0), at(r, x + 4.5, 20.0)), 0.0, c);
    }
}

pub fn note(p: &Painter, r: Rect, c: Color32) {
    let stem = Stroke::new(r.width() / 14.0, c);
    p.line_segment([at(r, 9.0, 18.0), at(r, 9.0, 5.5)], stem);
    p.line_segment([at(r, 19.0, 16.0), at(r, 19.0, 3.5)], stem);
    let beam = vec![at(r, 8.2, 5.0), at(r, 19.8, 2.6), at(r, 19.8, 6.4), at(r, 8.2, 8.8)];
    p.add(Shape::convex_polygon(beam, c, Stroke::NONE));
    p.circle_filled(at(r, 6.6, 18.4), r.width() / 8.0, c);
    p.circle_filled(at(r, 16.6, 16.4), r.width() / 8.0, c);
}

/// A sheet between its corners.
pub fn format(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 16.0, c);
    p.rect_stroke(
        Rect::from_min_max(at(r, 7.0, 4.0), at(r, 17.0, 20.0)),
        0.0,
        line,
        StrokeKind::Middle,
    );
    for (x, y, dx, dy) in [(3.0, 7.0, 0.0, 10.0), (21.0, 7.0, 0.0, 10.0)] {
        p.line_segment([at(r, x, y), at(r, x + dx, y + dy)], line);
    }
}

pub fn guides(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 18.0, c);
    p.rect_stroke(
        Rect::from_min_max(at(r, 4.0, 4.0), at(r, 20.0, 20.0)),
        0.0,
        line,
        StrokeKind::Middle,
    );
    p.line_segment([at(r, 12.0, 8.0), at(r, 12.0, 16.0)], line);
    p.line_segment([at(r, 8.0, 12.0), at(r, 16.0, 12.0)], line);
}

/// Two sheets, one over the other.
pub fn layers(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 16.0, c);
    let sheet = |y: f32| {
        [(12.0, y), (21.0, y + 5.0), (12.0, y + 10.0), (3.0, y + 5.0)].map(|(x, y)| at(r, x, y))
    };
    p.add(Shape::convex_polygon(sheet(3.0).to_vec(), c, Stroke::NONE));
    for y in [7.5, 12.0] {
        let [_, right, low, left] = sheet(y - 1.0);
        p.line(vec![left, low, right], line);
    }
}

/// A landscape in its frame.
pub fn picture(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    let frame = Rect::from_min_max(at(r, 3.0, 5.0), at(r, 21.0, 19.0));
    p.rect_stroke(frame, 2.0, line, StrokeKind::Middle);
    let hills = [(3.0, 17.0), (9.0, 11.0), (13.0, 15.0), (16.0, 12.5), (21.0, 17.0)];
    p.line(hills.map(|(x, y)| at(r, x, y)).to_vec(), line);
    p.circle_filled(at(r, 15.5, 9.0), r.width() / 14.0, c);
}

pub fn eye(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    let lid = |sign: f32| {
        (0..=12)
            .map(|i| {
                let t = i as f32 / 12.0;
                at(r, 2.0 + 20.0 * t, 12.0 + sign * 6.5 * (t * TAU / 2.0).sin())
            })
            .collect::<Vec<_>>()
    };
    p.line(lid(1.0), line);
    p.line(lid(-1.0), line);
    p.circle_filled(at(r, 12.0, 12.0), r.width() / 8.0, c);
}

/// An eye that is closed.
pub fn shut(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    let lid = (0..=12).map(|i| {
        let t = i as f32 / 12.0;
        at(r, 2.0 + 20.0 * t, 11.0 + 5.0 * (t * TAU / 2.0).sin())
    });
    p.line(lid.collect(), line);
}

fn lock(p: &Painter, r: Rect, c: Color32, x: f32) {
    p.rect_filled(Rect::from_min_max(at(r, 5.0, 11.0), at(r, 19.0, 21.0)), 1.5, c);
    let line = Stroke::new(r.width() / 11.0, c);
    let bow = (0..=10).map(|i| {
        let a = i as f32 / 10.0 * TAU / 2.0;
        at(r, x - 4.5 * a.cos(), 8.0 - 4.5 * a.sin())
    });
    let mut bow: Vec<Pos2> = bow.collect();
    bow.insert(0, at(r, x - 4.5, 11.0));
    if x == 12.0 {
        bow.push(at(r, x + 4.5, 11.0));
    }
    p.line(bow, line);
}

pub fn locked(p: &Painter, r: Rect, c: Color32) {
    lock(p, r, c, 12.0);
}

pub fn unlocked(p: &Painter, r: Rect, c: Color32) {
    lock(p, r, c, 19.5);
}

pub fn sun(p: &Painter, r: Rect, c: Color32) {
    p.circle_filled(at(r, 12.0, 12.0), 4.4 * r.width() / 24.0, c);
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let ray = [7.0, 9.8].map(|d| at(r, 12.0 + cos * d, 12.0 + sin * d));
        p.line_segment(ray, Stroke::new(1.6, c));
    }
}

pub fn moon(p: &Painter, r: Rect, c: Color32) {
    // Level slices of a disc, up to another disc that hides its side.
    for i in 0..68 {
        let y = i as f32 / 4.0 - 8.375;
        let half = (72.0 - y * y).max(0.0).sqrt();
        let hides = 46.0 - (y + 2.6).powi(2);
        let right = if hides > 0.0 { (4.2 - hides.sqrt()).min(half) } else { half };
        if right > -half {
            let ends = [at(r, 12.0 - half, 12.0 + y), at(r, 12.0 + right, 12.0 + y)];
            p.line_segment(ends, Stroke::new(0.36 * r.width() / 24.0, c));
        }
    }
}

/// Clips on three tracks.
pub fn tracks(p: &Painter, r: Rect, c: Color32) {
    let u = r.width() / 24.0;
    for (y, from, to) in
        [(4.0, 2.0, 13.0), (10.0, 9.0, 22.0), (16.0, 5.0, 11.0), (16.0, 14.0, 20.0)]
    {
        let corner = r.min + eframe::egui::vec2(from, y) * u;
        let size = eframe::egui::vec2(to - from, 4.5) * u;
        p.rect_filled(Rect::from_min_size(corner, size), u, c);
    }
}

pub fn plus(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 11.0, c);
    p.line_segment([at(r, 12.0, 4.0), at(r, 12.0, 20.0)], line);
    p.line_segment([at(r, 4.0, 12.0), at(r, 20.0, 12.0)], line);
}

pub fn copy(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    let back = Rect::from_min_max(at(r, 4.0, 3.5), at(r, 15.0, 15.0));
    p.rect_stroke(back, 1.0, line, StrokeKind::Middle);
    p.rect_filled(Rect::from_min_max(at(r, 9.0, 8.5), at(r, 20.5, 20.5)), 1.0, c);
}

/// One going down into another.
pub fn merge(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 12.0, c);
    p.line_segment([at(r, 12.0, 3.0), at(r, 12.0, 14.0)], line);
    p.line(vec![at(r, 7.0, 9.5), at(r, 12.0, 14.5), at(r, 17.0, 9.5)], line);
    p.line_segment([at(r, 3.5, 20.0), at(r, 20.5, 20.0)], line);
}

pub fn bin(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    p.line_segment([at(r, 4.0, 6.5), at(r, 20.0, 6.5)], line);
    p.line_segment([at(r, 9.5, 3.5), at(r, 14.5, 3.5)], line);
    p.line(vec![at(r, 6.0, 6.5), at(r, 7.2, 20.5), at(r, 16.8, 20.5), at(r, 18.0, 6.5)], line);
    for x in [10.2, 13.8] {
        p.line_segment([at(r, x, 10.0), at(r, x, 17.0)], line);
    }
}

/// A sheet with a folded corner.
pub fn file(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 16.0, c);
    let edge = [(5.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (5.0, 21.0), (5.0, 3.0)];
    p.line(edge.map(|(x, y)| at(r, x, y)).to_vec(), line);
    p.line(vec![at(r, 14.0, 3.0), at(r, 14.0, 8.0), at(r, 19.0, 8.0)], line);
}

pub fn folder(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 16.0, c);
    let edge =
        [(3.0, 5.0), (9.0, 5.0), (11.5, 8.0), (21.0, 8.0), (21.0, 19.5), (3.0, 19.5), (3.0, 5.0)];
    p.line(edge.map(|(x, y)| at(r, x, y)).to_vec(), line);
}

/// Three knobs that slide.
pub fn effects(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    for (y, x) in [(6.0, 15.5), (12.0, 8.0), (18.0, 13.0)] {
        p.line_segment([at(r, 3.5, y), at(r, 20.5, y)], line);
        p.circle_filled(at(r, x, y), r.width() / 9.0, c);
    }
}

/// A pencil.
pub fn rename(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 15.0, c);
    let edge = [(4.0, 20.0), (5.0, 15.5), (16.0, 4.5), (19.5, 8.0), (8.5, 19.0), (4.0, 20.0)];
    p.line(edge.map(|(x, y)| at(r, x, y)).to_vec(), line);
    p.line_segment([at(r, 13.5, 7.0), at(r, 17.0, 10.5)], line);
}

/// Four pads, one of them lit.
pub fn live(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 14.0, c);
    for (x, y) in [(4.0, 4.0), (13.5, 4.0), (4.0, 13.5), (13.5, 13.5)] {
        let pad = Rect::from_min_max(at(r, x, y), at(r, x + 6.5, y + 6.5));
        if x > 5.0 && y < 5.0 {
            p.rect_filled(pad.expand(r.width() / 28.0), 1.5, c);
        } else {
            p.rect_stroke(pad, 1.5, line, eframe::egui::StrokeKind::Middle);
        }
    }
}

/// A ribbon between the pages.
pub fn bookmark(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 12.0, c);
    let edge = [(6.0, 3.5), (18.0, 3.5), (18.0, 20.5), (12.0, 15.0), (6.0, 20.5), (6.0, 3.5)];
    p.line(edge.map(|(x, y)| at(r, x, y)).to_vec(), line);
}

/// An arrow that turns back.
pub fn back(p: &Painter, r: Rect, c: Color32) {
    let line = Stroke::new(r.width() / 12.0, c);
    let turn = (0..=16).map(|i| {
        let a = (-0.5 + i as f32 / 16.0) * std::f32::consts::PI;
        at(r, 14.0 + a.cos() * 6.0, 13.0 + a.sin() * 6.0)
    });
    let edge = std::iter::once(at(r, 4.0, 7.0)).chain(turn).chain([at(r, 7.0, 19.0)]);
    p.line(edge.collect(), line);
    p.line([(8.0, 3.0), (4.0, 7.0), (8.0, 11.0)].map(|(x, y)| at(r, x, y)).to_vec(), line);
}
