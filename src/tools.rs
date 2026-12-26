//! The tools. Each turns a trail into bodies, and each body is a list of
//! contours painted together.
//!
//! Chance is read in order along the trail. The part already drawn therefore
//! keeps its shape while the hand moves on.

use std::f32::consts::{PI, TAU};

use crate::chance::Chance;
use crate::geometry::{Contour, Point, Station, capsule, pt, simplify, space_evenly};
use crate::mark::ROUND;
use crate::patch::Kind;

/// The knobs of a tool. They are read again at every step of the trail.
pub struct Dials<'a> {
    pub size: &'a dyn Fn(&Station) -> f32,
    /// How far chance may stray from the gesture, from 0 to 1.
    pub chaos: &'a dyn Fn(&Station) -> f32,
    /// Multiplies the weight of the hand.
    pub weight: &'a dyn Fn(&Station) -> f32,
    /// The size that decides how far apart things are.
    pub pace: f32,
    /// Width of the line, or `None` to fill.
    pub line: Option<f32>,
    pub curved: bool,
}

impl Dials<'_> {
    /// Stations at equal distances, with the weight already dialled in.
    fn stations(&self, trail: &[Station], step: f32) -> Vec<Station> {
        let mut out = space_evenly(trail, step);
        for st in &mut out {
            st.weight *= (self.weight)(st);
        }
        out
    }
}

/// Takes the rounded trail, the raw one, the knobs and a source of chance.
pub type Tool = fn(&[Station], &[Station], &Dials, &mut Chance) -> Vec<Body>;

/// The tool of a module, or `None` if it is not one.
pub fn by_kind(kind: Kind) -> Option<Tool> {
    Some(match kind {
        Kind::Shape => |t, _, d, c| shape(t, d, c),
        Kind::Speed => |_, raw, d, c| speed(raw, d, c),
        Kind::Ink => |t, _, d, c| ink(t, d, c),
        Kind::Blot => |t, _, d, c| blot(t, d, c),
        Kind::Shard => |t, _, d, c| shard(t, d, c),
        Kind::Type => |t, _, d, c| letters(t, d, c),
        Kind::Web => |t, _, d, c| web(t, d, c),
        Kind::Roots => |t, _, d, c| roots(t, d, c),
        Kind::Bristle => |t, _, d, c| bristle(t, d, c),
        Kind::Mic => |_, raw, d, c| mic(raw, d, c),
        Kind::Brush => |t, _, d, c| brush(t, d, c),
        Kind::Line => |_, raw, d, c| line(raw, d, c),
        Kind::Rectangle => |_, raw, d, c| rectangle(raw, d, c),
        Kind::Ellipse => |_, raw, d, c| ellipse(raw, d, c),
        Kind::Fill => |_, raw, _, _| fill(raw),
        _ => return None,
    })
}

/// Contours painted together.
pub struct Body {
    pub contours: Vec<Contour>,
    /// Stroke width, or `None` to fill.
    pub line: Option<f32>,
    /// Share of the chosen opacity.
    pub tone: f32,
    /// The moment of the gesture it comes from.
    pub born: Station,
}

impl Body {
    /// A body that follows the chosen style.
    fn styled(contours: Vec<Contour>, d: &Dials, born: Station) -> Self {
        Self { contours, line: d.line, tone: 1.0, born }
    }

    fn filled(contours: Vec<Contour>, born: Station) -> Self {
        Self { contours, line: None, tone: 1.0, born }
    }
}

fn hard(points: Vec<Point>) -> Contour {
    Contour { points, smooth: false, closed: true }
}

fn ink(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    stroke(d.stations(trail, 3.0), d, chance)
}

/// The same width everywhere, unless the hand is asked for its weight.
fn brush(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let mut stations = d.stations(trail, 3.0);
    if d.curved {
        stations.iter_mut().for_each(|st| st.weight = (d.weight)(st));
    }
    stroke(stations, d, chance)
}

fn line(raw: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let (Some(&from), Some(&to)) = (raw.first(), raw.last()) else {
        return Vec::new();
    };
    let steps = (from.at.distance(to.at) / 6.0).ceil().clamp(1.0, 400.0) as usize;
    let along = |i: usize| {
        let t = i as f32 / steps as f32;
        let mut st = Station { at: from.at.lerp(to.at, t), ..to };
        st.weight = (d.weight)(&st);
        st
    };
    stroke((0..=steps).map(along).collect(), d, chance)
}

/// What the hand has opened between two corners: its middle and its two halves.
fn frame(raw: &[Station]) -> Option<(Point, f32, f32, Station)> {
    let (from, to) = (raw.first()?, raw.last()?);
    let (w, h) = ((to.at.x - from.at.x).abs() / 2.0, (to.at.y - from.at.y).abs() / 2.0);
    (w > 0.2 || h > 0.2).then(|| (from.at.lerp(to.at, 0.5), w, h, *to))
}

/// An outline that chance shakes, or does not touch when there is none.
fn shaken(points: Vec<Point>, d: &Dials, born: Station, chance: &mut Chance) -> Vec<Body> {
    let chaos = (d.chaos)(&born);
    let points = if chaos > 0.0 {
        let closed = points.iter().chain(points.first());
        let trail: Vec<Station> = closed.map(|at| Station { at: *at, ..born }).collect();
        let near = |st: &Station| st.at.polar(chance.unit() * TAU, chance.unit() * chaos * 14.0);
        space_evenly(&trail, 9.0).iter().map(near).collect()
    } else {
        points
    };
    vec![Body::styled(vec![hard(points)], d, born)]
}

fn rectangle(raw: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let Some((c, w, h, born)) = frame(raw) else {
        return Vec::new();
    };
    let r = (d.size)(&born).clamp(0.0, 1.0) * w.min(h);
    let points = if r < 0.2 {
        vec![pt(c.x - w, c.y - h), pt(c.x + w, c.y - h), pt(c.x + w, c.y + h), pt(c.x - w, c.y + h)]
    } else {
        const SIDES: usize = 24;
        let corners = [(-1.0, -1.0, 2.0), (1.0, -1.0, 3.0), (1.0, 1.0, 0.0), (-1.0, 1.0, 1.0)];
        let corner = |(x, y, quarter): (f32, f32, f32)| {
            let middle = pt(c.x + x * (w - r), c.y + y * (h - r));
            (0..=SIDES)
                .map(move |i| middle.polar((quarter + i as f32 / SIDES as f32) * PI / 2.0, r))
        };
        corners.into_iter().flat_map(corner).collect()
    };
    shaken(points, d, born, chance)
}

fn ellipse(raw: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let Some((c, w, h, born)) = frame(raw) else {
        return Vec::new();
    };
    let sides = (d.size)(&born).round() as u32;
    let sides = if sides >= ROUND { 120 } else { sides.max(3) };
    // The first corner is at the top.
    let angle = |i: u32| TAU * i as f32 / sides as f32 - PI / 2.0;
    let points = (0..sides).map(|i| pt(c.x + angle(i).cos() * w, c.y + angle(i).sin() * h));
    shaken(points.collect(), d, born, chance)
}

/// It is an outline already, and a line around it would make no sense.
fn fill(raw: &[Station]) -> Vec<Body> {
    match raw {
        [first, _, _, ..] => {
            let points = raw.iter().map(|st| st.at).collect();
            vec![Body::filled(vec![hard(points)], *first)]
        }
        _ => Vec::new(),
    }
}

fn stroke(mut line: Vec<Station>, d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let (mut dx, mut dy, mut swell) = (0.0, 0.0, 0.0);
    let Some(&born) = line.first() else {
        return Vec::new();
    };
    for st in &mut line {
        let (size, chaos) = ((d.size)(st), (d.chaos)(st));
        let stray = chaos * size * 0.25;
        // Drifts rather than jumps: each value is pulled a little to a new one.
        dx += (chance.signed() * stray * 2.0 - dx) * 0.2;
        dy += (chance.signed() * stray * 2.0 - dy) * 0.2;
        swell += (chance.signed() * chaos * 1.6 - swell) * 0.2;
        st.at.x += dx;
        st.at.y += dy;
        // From here on the weight is the radius itself.
        st.weight = (st.weight * (1.0 + swell) * size * 0.5).max(0.35);
    }
    let line = simplify(&line, 1.0, 0.15);
    let body = if let [only] = line[..] {
        vec![hard(capsule(only.at, only.weight, only.at, only.weight))]
    } else {
        line.windows(2).map(|w| hard(capsule(w[0].at, w[0].weight, w[1].at, w[1].weight))).collect()
    };
    vec![Body::filled(body, born)]
}

fn shape(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let points = space_evenly(trail, 6.0)
        .iter()
        .map(|st| {
            // Rare large spikes read as character, constant small ones as noise.
            let reach = (d.size)(st) * 2.5 * (d.chaos)(st) * (d.weight)(st);
            let spike = chance.unit().powi(4) * reach;
            st.at.polar(chance.unit() * TAU, spike)
        })
        .collect();
    freehand(points, d, trail)
}

fn speed(samples: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let (mut vx, mut vy) = (0.0, 0.0);
    let mut points = Vec::with_capacity(samples.len());
    let mut previous: Option<&Station> = None;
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
        let throw = vx.hypot(vy) * (d.size)(now) / 400.0 * (d.weight)(now);
        let heading = vy.atan2(vx) + chance.signed() * (d.chaos)(now) * 1.2;
        points.push(now.at.polar(heading, throw));
    }
    freehand(points, d, samples)
}

/// A filled shape is closed. A line is left open, as the hand left it.
fn freehand(points: Vec<Point>, d: &Dials, trail: &[Station]) -> Vec<Body> {
    let closed = d.line.is_none();
    let Some(&born) = trail.first() else {
        return Vec::new();
    };
    if points.len() < if closed { 3 } else { 2 } {
        return Vec::new();
    }
    vec![Body::styled(vec![Contour { points, smooth: d.curved, closed }], d, born)]
}

fn blot(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    d.stations(trail, (d.pace * 0.6).max(4.0))
        .iter()
        .map(|st| {
            let (size, chaos) = ((d.size)(st), (d.chaos)(st));
            let scale = 0.35 + st.weight;
            let throw = chance.unit().powi(2) * size * 3.0 * chaos;
            let centre = st.at.polar(chance.unit() * TAU, throw);
            // What lands further away is smaller, as with real splashes.
            let reach = size * scale / (1.0 + throw / size);
            let radius = reach * chance.range(0.5, 1.0) * chance.range(1.0 - chaos * 0.6, 1.0);
            let sides = 7 + chance.below(6);
            let turn = chance.unit() * TAU;
            let points = (0..sides)
                .map(|i| {
                    let angle = turn + TAU * i as f32 / sides as f32;
                    centre.polar(angle, radius * (1.0 + chance.signed() * chaos * 0.7))
                })
                .collect();
            Body::styled(vec![Contour { points, smooth: true, closed: true }], d, *st)
        })
        .collect()
}

fn shard(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let stations = d.stations(trail, (d.pace * 0.8).max(5.0));
    (0..stations.len())
        .map(|i| {
            let here = stations[i];
            let (size, chaos) = ((d.size)(&here), (d.chaos)(&here));
            // How far back along the trail a splinter may reach.
            let memory = 2 + (chaos * 10.0) as usize;
            let corners = 3 + chance.below(3);
            let mut points: Vec<Point> = (0..corners)
                .map(|_| {
                    let from = stations[i.saturating_sub(chance.below(memory))];
                    let reach = size * (0.3 + here.weight) * chance.range(0.4, 1.0 + chaos);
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
            Body::styled(vec![hard(points)], d, here)
        })
        .collect()
}

fn letters(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZabdefghkmnqrstwyz&?@#23456789";
    let Ok(font) = ttf_parser::Face::parse(epaint_default_fonts::HACK_REGULAR, 0) else {
        return Vec::new();
    };
    let em = f32::from(font.units_per_em());
    d.stations(trail, (d.pace * 0.9).max(5.0))
        .iter()
        .map(|st| {
            let (size, chaos) = ((d.size)(st), (d.chaos)(st));
            let letter = char::from(LETTERS[chance.below(LETTERS.len())]);
            // Sizes vary by octaves, which sets type better than small steps.
            let octave = (chance.signed() * 2.5 * chaos).exp2();
            let scale = size * (0.6 + st.weight * 1.6) * octave / em;
            let throw = chance.unit().powi(2) * size * 2.0 * chaos;
            let at = st.at.polar(chance.unit() * TAU, throw);
            let (sin, cos) = (chance.signed() * PI * chaos).sin_cos();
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
            Body::styled(contours, d, *st)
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

fn web(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    /// Stations sharing one body. Threads darken where bodies overlap.
    const KNOT: usize = 8;
    /// How many stations back a thread may reach.
    const MEMORY: usize = 500;
    let stations = d.stations(trail, 5.0);
    let line = Some(d.line.unwrap_or(1.0) * 0.6);
    let mut bodies: Vec<Body> = Vec::new();
    for (i, here) in stations.iter().enumerate() {
        if i % KNOT == 0 {
            bodies.push(Body { contours: Vec::new(), line, tone: 0.6, born: *here });
        }
        let Some(body) = bodies.last_mut() else { continue };
        let mut tie = |to: Point| {
            body.contours.push(Contour { points: vec![here.at, to], smooth: false, closed: false });
        };
        if i > 0 {
            tie(stations[i - 1].at);
        }
        let chaos = (d.chaos)(here);
        let reach = (d.size)(here) * (1.0 + here.weight * 3.0);
        for before in &stations[i.saturating_sub(MEMORY)..i.saturating_sub(1)] {
            // Picked in any case: a reach that breathes must not shuffle the rest.
            let picked = chance.unit() < 0.05 + chaos * 0.35;
            if picked && before.at.distance(here.at) < reach {
                tie(before.at);
            }
        }
    }
    bodies.retain(|b| !b.contours.is_empty());
    bodies
}

fn roots(trail: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
    let stations = d.stations(trail, (d.pace * 0.35).max(4.0));
    let Some(&first) = stations.first() else {
        return Vec::new();
    };
    let thick = |st: &Station| (st.weight * (d.size)(st) * 0.14).max(0.5);
    let mut trunk = stations.clone();
    trunk.iter_mut().for_each(|st| st.weight = thick(st));
    let trunk = simplify(&trunk, 1.0, 0.2);
    let mut bodies = vec![Body::filled(
        trunk
            .windows(2)
            .map(|w| hard(capsule(w[0].at, w[0].weight, w[1].at, w[1].weight)))
            .collect(),
        first,
    )];
    for w in stations.windows(2) {
        let (size, chaos) = ((d.size)(&w[1]), (d.chaos)(&w[1]));
        let along = (w[1].at.y - w[0].at.y).atan2(w[1].at.x - w[0].at.x);
        let side = if chance.unit() < 0.5 { -1.0 } else { 1.0 };
        let mut contours = Vec::new();
        // Each branch: where it starts, its heading, its thickness, its steps.
        let start = along + side * chance.range(0.4, 1.2);
        let steps = 4 + (chance.unit().powi(2) * 22.0) as usize;
        let mut growing = vec![(w[1].at, start, thick(&w[1]) * 0.8, steps)];
        let mut buds = 6;
        while let Some((mut at, mut heading, thickness, steps)) = growing.pop() {
            for step in 0..steps {
                heading += chance.signed() * (0.15 + chaos * 0.9);
                let next = at.polar(heading, size * chance.range(0.12, 0.35));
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
        bodies.push(Body::filled(contours, w[1]));
    }
    bodies.retain(|b| !b.contours.is_empty());
    bodies
}

fn bristle(trail: &[Station], d: &Dials, chance: &Chance) -> Vec<Body> {
    let stations = d.stations(trail, 8.0);
    let Some(&first) = stations.first() else {
        return Vec::new();
    };
    let normals: Vec<(f32, f32)> = (0..stations.len())
        .map(|i| {
            let from = stations[i.saturating_sub(2)].at;
            let to = stations[(i + 2).min(stations.len() - 1)].at;
            let length = from.distance(to).max(1e-3);
            ((from.y - to.y) / length, (to.x - from.x) / length)
        })
        .collect();
    let hairs = (5.0 + d.pace * 0.7).min(60.0) as u32;
    let mut bodies = Vec::new();
    for hair in 0..hairs {
        // One source per hair, so that a longer trail leaves the others alone.
        let mut chance = chance.aside(hair);
        // Across the brush, from one edge to the other.
        let mut offset = chance.signed();
        let width = d.line.unwrap_or(1.0) * chance.range(0.4, 1.6);
        let tone = chance.range(0.45, 1.0);
        let mut load = chance.unit();
        let mut strokes: Vec<Vec<Point>> = vec![Vec::new()];
        for (st, normal) in stations.iter().zip(&normals) {
            let (size, chaos) = ((d.size)(st), (d.chaos)(st));
            offset += chance.signed() * chaos * 2.0 / size.max(1.0);
            load = (load + chance.signed() * 0.22).clamp(0.0, 1.0);
            // A light hand and a chaotic brush both leave the paper more often.
            if load < chaos * 0.55 + (0.35 - st.weight).max(0.0) {
                if strokes.last().is_some_and(|s| !s.is_empty()) {
                    strokes.push(Vec::new());
                }
                continue;
            }
            let spread = offset * size * (0.35 + st.weight);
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
            bodies.push(Body { contours, line: Some(width), tone, born: first });
        }
    }
    bodies
}

fn mic(samples: &[Station], d: &Dials, chance: &mut Chance) -> Vec<Body> {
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
        let throw = loudest
            * (d.size)(now)
            * 4.0
            * (d.weight)(now)
            * chance.range(1.0 - (d.chaos)(now) * 0.8, 1.0)
            * side;
        let normal = pt((before.y - now.at.y) / step, (now.at.x - before.x) / step);
        points.push(pt(now.at.x + normal.x * throw, now.at.y + normal.y * throw));
        side = -side;
        before = now.at;
        loudest = 0.0;
    }
    freehand(points, d, samples)
}
