//! The tools. Each turns a trail into bodies, and each body is a list of
//! contours painted together.
//!
//! Chance is read in order along the trail. The part already drawn therefore
//! keeps its shape while the hand moves on.

use std::f32::consts::{PI, TAU};

use crate::chance::Chance;
use crate::geometry::{Contour, Point, Station, capsule, pt, simplify, space_evenly};
use crate::mark::{Sample, Settings};
use crate::pen;

/// Contours painted together.
pub struct Body {
    pub contours: Vec<Contour>,
    /// Stroke width, or `None` to fill.
    pub line: Option<f32>,
    /// Share of the chosen opacity.
    pub tone: f32,
}

impl Body {
    /// A body that follows the chosen style.
    fn styled(contours: Vec<Contour>, s: &Settings) -> Self {
        Self { contours, line: s.line, tone: 1.0 }
    }

    fn filled(contours: Vec<Contour>) -> Self {
        Self { contours, line: None, tone: 1.0 }
    }
}

fn hard(points: Vec<Point>) -> Contour {
    Contour { points, smooth: false, closed: true }
}

pub fn ink(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let stray = s.chaos * s.size * 0.25;
    let (mut dx, mut dy, mut swell) = (0.0, 0.0, 0.0);
    let mut line = space_evenly(trail, 3.0);
    for st in &mut line {
        // Drifts rather than jumps: each value is pulled a little to a new one.
        dx += (chance.signed() * stray * 2.0 - dx) * 0.2;
        dy += (chance.signed() * stray * 2.0 - dy) * 0.2;
        swell += (chance.signed() * s.chaos * 1.6 - swell) * 0.2;
        st.at.x += dx;
        st.at.y += dy;
        st.weight = (st.weight * (1.0 + swell)).max(0.0);
    }
    let radius = |weight: f32| (weight * s.size * 0.5).max(0.35);
    let line = simplify(&line, s.size * 0.5, 0.15);
    let body = if let [only] = line[..] {
        vec![hard(capsule(only.at, radius(only.weight), only.at, radius(only.weight)))]
    } else {
        line.windows(2)
            .map(|w| hard(capsule(w[0].at, radius(w[0].weight), w[1].at, radius(w[1].weight))))
            .collect()
    };
    vec![Body::filled(body)]
}

pub fn shape(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let points = space_evenly(trail, 6.0)
        .iter()
        .map(|st| {
            // Rare large spikes read as character, constant small ones as noise.
            let swell = if s.sound > 0.0 { st.weight * 3.0 } else { 1.0 };
            let spike = chance.unit().powi(4) * s.size * 2.5 * s.chaos * swell;
            st.at.polar(chance.unit() * TAU, spike)
        })
        .collect();
    freehand(points, s)
}

pub fn speed(samples: &[Sample], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let (mut vx, mut vy) = (0.0, 0.0);
    let mut points = Vec::with_capacity(samples.len());
    let mut previous: Option<&Sample> = None;
    for now in samples {
        if let Some(before) = previous {
            if before.at.distance(now.at) < 0.75 {
                continue;
            }
            let dt = (now.time - before.time).max(1e-3);
            vx += ((now.at.x - before.at.x) / dt - vx) * 0.35;
            vy += ((now.at.y - before.at.y) / dt - vy) * 0.35;
        }
        previous = Some(now);
        let throw = vx.hypot(vy) * s.size / 400.0 * pen::hearing(now, s.sound);
        let heading = vy.atan2(vx) + chance.signed() * s.chaos * 1.2;
        points.push(now.at.polar(heading, throw));
    }
    freehand(points, s)
}

/// A filled shape is closed. A line is left open, as the hand left it.
fn freehand(points: Vec<Point>, s: &Settings) -> Vec<Body> {
    let closed = s.line.is_none();
    if points.len() < if closed { 3 } else { 2 } {
        return Vec::new();
    }
    vec![Body::styled(vec![Contour { points, smooth: s.curved, closed }], s)]
}

pub fn blot(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    space_evenly(trail, (s.size * 0.6).max(4.0))
        .iter()
        .map(|st| {
            let scale = 0.35 + st.weight;
            let throw = chance.unit().powi(2) * s.size * 3.0 * s.chaos;
            let centre = st.at.polar(chance.unit() * TAU, throw);
            // What lands further away is smaller, as with real splashes.
            let reach = s.size * scale / (1.0 + throw / s.size);
            let radius = reach * chance.range(0.5, 1.0) * chance.range(1.0 - s.chaos * 0.6, 1.0);
            let sides = 7 + chance.below(6);
            let turn = chance.unit() * TAU;
            let points = (0..sides)
                .map(|i| {
                    let angle = turn + TAU * i as f32 / sides as f32;
                    centre.polar(angle, radius * (1.0 + chance.signed() * s.chaos * 0.7))
                })
                .collect();
            Body::styled(vec![Contour { points, smooth: true, closed: true }], s)
        })
        .collect()
}

pub fn shard(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let stations = space_evenly(trail, (s.size * 0.8).max(5.0));
    // How far back along the trail a splinter may reach.
    let memory = 2 + (s.chaos * 10.0) as usize;
    (0..stations.len())
        .map(|i| {
            let here = stations[i];
            let corners = 3 + chance.below(3);
            let mut points: Vec<Point> = (0..corners)
                .map(|_| {
                    let from = stations[i.saturating_sub(chance.below(memory))];
                    let reach = s.size * (0.3 + here.weight) * chance.range(0.4, 1.0 + s.chaos);
                    from.at.polar(chance.unit() * TAU, reach)
                })
                .collect();
            // Sorted around their middle, the corners never cross.
            let n = points.len() as f32;
            let middle = Point {
                x: points.iter().map(|p| p.x).sum::<f32>() / n,
                y: points.iter().map(|p| p.y).sum::<f32>() / n,
            };
            let around = |p: &Point| (p.y - middle.y).atan2(p.x - middle.x);
            points.sort_by(|a, b| around(a).total_cmp(&around(b)));
            Body::styled(vec![hard(points)], s)
        })
        .collect()
}

pub fn letters(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZabdefghkmnqrstwyz&?@#23456789";
    let Ok(font) = ttf_parser::Face::parse(epaint_default_fonts::HACK_REGULAR, 0) else {
        return Vec::new();
    };
    let em = f32::from(font.units_per_em());
    space_evenly(trail, (s.size * 0.9).max(5.0))
        .iter()
        .map(|st| {
            let letter = char::from(LETTERS[chance.below(LETTERS.len())]);
            // Sizes vary by octaves, which sets type better than small steps.
            let octave = (chance.signed() * 2.5 * s.chaos).exp2();
            let scale = s.size * (0.6 + st.weight * 1.6) * octave / em;
            let throw = chance.unit().powi(2) * s.size * 2.0 * s.chaos;
            let at = st.at.polar(chance.unit() * TAU, throw);
            let (sin, cos) = (chance.signed() * PI * s.chaos).sin_cos();
            let mut glyph = Glyph::default();
            let bounds = font.glyph_index(letter).and_then(|g| font.outline_glyph(g, &mut glyph));
            let middle = bounds.map_or(pt(0.0, 0.0), |b| {
                pt(f32::from(b.x_min + b.x_max) / 2.0, f32::from(b.y_min + b.y_max) / 2.0)
            });
            let place = |p: &Point| {
                // Fonts point up, the canvas points down.
                let (x, y) = ((p.x - middle.x) * scale, (middle.y - p.y) * scale);
                pt(at.x + x * cos - y * sin, at.y + x * sin + y * cos)
            };
            let contours = glyph.0.iter().map(|c| hard(c.iter().map(place).collect())).collect();
            Body::styled(contours, s)
        })
        .collect()
}

/// Collects the outlines of a letter, with its curves cut into short sides.
#[derive(Default)]
struct Glyph(Vec<Vec<Point>>);

impl Glyph {
    fn curve(&mut self, at: impl Fn(Point, f32) -> Point) {
        const SIDES: u32 = 6;
        if let Some(outline) = self.0.last_mut()
            && let Some(&from) = outline.last()
        {
            outline.extend((1..=SIDES).map(|i| at(from, i as f32 / SIDES as f32)));
        }
    }
}

impl ttf_parser::OutlineBuilder for Glyph {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(vec![pt(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if let Some(outline) = self.0.last_mut() {
            outline.push(pt(x, y));
        }
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, to) = (pt(x1, y1), pt(x, y));
        self.curve(|from, t| from.lerp(c, t).lerp(c.lerp(to, t), t));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c, d, to) = (pt(x1, y1), pt(x2, y2), pt(x, y));
        self.curve(|from, t| {
            let (a, b, e) = (from.lerp(c, t), c.lerp(d, t), d.lerp(to, t));
            a.lerp(b, t).lerp(b.lerp(e, t), t)
        });
    }

    fn close(&mut self) {}
}

pub fn web(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    /// Stations sharing one body. Threads darken where bodies overlap.
    const KNOT: usize = 8;
    /// How many stations back a thread may reach.
    const MEMORY: usize = 500;
    let stations = space_evenly(trail, 5.0);
    let line = Some(s.line.unwrap_or(1.0) * 0.6);
    let mut bodies: Vec<Body> = Vec::new();
    for (i, here) in stations.iter().enumerate() {
        if i % KNOT == 0 {
            bodies.push(Body { contours: Vec::new(), line, tone: 0.6 });
        }
        let Some(body) = bodies.last_mut() else { continue };
        let mut tie = |to: Point| {
            body.contours.push(Contour { points: vec![here.at, to], smooth: false, closed: false });
        };
        if i > 0 {
            tie(stations[i - 1].at);
        }
        let reach = s.size * (1.0 + here.weight * 3.0);
        for before in &stations[i.saturating_sub(MEMORY)..i.saturating_sub(1)] {
            if before.at.distance(here.at) < reach && chance.unit() < 0.05 + s.chaos * 0.35 {
                tie(before.at);
            }
        }
    }
    bodies.retain(|b| !b.contours.is_empty());
    bodies
}

pub fn roots(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let thick = |weight: f32| (weight * s.size * 0.14).max(0.5);
    let stations = space_evenly(trail, (s.size * 0.35).max(4.0));
    let trunk = simplify(&stations, s.size * 0.14, 0.2);
    let mut bodies = vec![Body::filled(
        trunk
            .windows(2)
            .map(|w| hard(capsule(w[0].at, thick(w[0].weight), w[1].at, thick(w[1].weight))))
            .collect(),
    )];
    for w in stations.windows(2) {
        let along = (w[1].at.y - w[0].at.y).atan2(w[1].at.x - w[0].at.x);
        let side = if chance.unit() < 0.5 { -1.0 } else { 1.0 };
        let mut contours = Vec::new();
        // Each branch: where it starts, its heading, its thickness, its steps.
        let start = along + side * chance.range(0.4, 1.2);
        let steps = 4 + (chance.unit().powi(2) * 22.0) as usize;
        let mut growing = vec![(w[1].at, start, thick(w[1].weight) * 0.8, steps)];
        let mut buds = 6;
        while let Some((mut at, mut heading, thickness, steps)) = growing.pop() {
            for step in 0..steps {
                heading += chance.signed() * (0.15 + s.chaos * 0.9);
                let next = at.polar(heading, s.size * chance.range(0.12, 0.35));
                let taper = |i: usize| thickness * (1.0 - i as f32 / steps as f32) + 0.25;
                contours.push(hard(capsule(at, taper(step), next, taper(step + 1))));
                at = next;
                if buds > 0 && steps - step > 3 && chance.unit() < 0.14 {
                    buds -= 1;
                    let fork = heading + chance.signed().signum() * chance.range(0.4, 1.0);
                    growing.push((at, fork, taper(step) * 0.7, (steps - step) * 2 / 3));
                }
            }
        }
        bodies.push(Body::filled(contours));
    }
    bodies.retain(|b| !b.contours.is_empty());
    bodies
}

pub fn bristle(trail: &[Station], s: &Settings, chance: &Chance) -> Vec<Body> {
    let stations = space_evenly(trail, 8.0);
    let normals: Vec<(f32, f32)> = (0..stations.len())
        .map(|i| {
            let from = stations[i.saturating_sub(2)].at;
            let to = stations[(i + 2).min(stations.len() - 1)].at;
            let length = from.distance(to).max(1e-3);
            ((from.y - to.y) / length, (to.x - from.x) / length)
        })
        .collect();
    let hairs = (5.0 + s.size * 0.7).min(60.0) as u32;
    let mut bodies = Vec::new();
    for hair in 0..hairs {
        // One source per hair, so that a longer trail leaves the others alone.
        let mut chance = chance.aside(hair);
        let mut offset = chance.signed() * s.size;
        let width = s.line.unwrap_or(1.0) * chance.range(0.4, 1.6);
        let tone = chance.range(0.45, 1.0);
        let mut load = chance.unit();
        let mut strokes: Vec<Vec<Point>> = vec![Vec::new()];
        for (st, normal) in stations.iter().zip(&normals) {
            offset += chance.signed() * s.chaos * 2.0;
            load = (load + chance.signed() * 0.22).clamp(0.0, 1.0);
            // A light hand and a chaotic brush both leave the paper more often.
            if load < s.chaos * 0.55 + (0.35 - st.weight).max(0.0) {
                if strokes.last().is_some_and(|s| !s.is_empty()) {
                    strokes.push(Vec::new());
                }
                continue;
            }
            let spread = offset * (0.35 + st.weight);
            let at = pt(st.at.x + normal.0 * spread, st.at.y + normal.1 * spread);
            if let Some(stroke) = strokes.last_mut() {
                stroke.push(at);
            }
        }
        let contours: Vec<Contour> = strokes
            .into_iter()
            .filter(|p| p.len() > 1)
            .map(|points| Contour { points, smooth: true, closed: false })
            .collect();
        if !contours.is_empty() {
            bodies.push(Body { contours, line: Some(width), tone });
        }
    }
    bodies
}

pub fn mic(samples: &[Sample], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let Some(first) = samples.first() else {
        return Vec::new();
    };
    let mut points = vec![first.at];
    let mut before = first.at;
    let mut loudest = first.sound;
    let mut side = 1.0;
    for now in samples {
        loudest = loudest.max(now.sound);
        let step = before.distance(now.at);
        if step < 2.0 {
            continue;
        }
        let throw = loudest * s.size * 4.0 * chance.range(1.0 - s.chaos * 0.8, 1.0) * side;
        let normal = pt((before.y - now.at.y) / step, (now.at.x - before.x) / step);
        points.push(pt(now.at.x + normal.x * throw, now.at.y + normal.y * throw));
        side = -side;
        before = now.at;
        loudest = 0.0;
    }
    freehand(points, s)
}
