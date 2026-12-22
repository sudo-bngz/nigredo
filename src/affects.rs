//! Affects that work on the outlines themselves.
//!
//! They read the seed rather than the mark: a drawing has one field and one set
//! of slices, and everything drawn in it is bent and cut in the same places.

use crate::chance::hash;
use crate::geometry::{Bounds, Contour, Point, pt};
use crate::mark::Fade;

/// Pushes points along a slow noise field, as far as `amount` says at each. `drift` is
/// how far the field itself has moved.
pub fn bend(
    contour: &mut Contour,
    amount: &dyn Fn(Point) -> f32,
    scale: f32,
    drift: Point,
    seed: u64,
) {
    // Long straight sides need points to bend at.
    if !contour.smooth {
        subdivide(contour, 12.0);
    }
    for p in &mut contour.points {
        let reach = amount(*p) * 130.0;
        let field = |axis: u64| {
            let read = |size: f32, salt: u64| {
                let (x, y) = (p.x + drift.x, p.y + drift.y);
                noise(x / (size * scale), y / (size * scale), seed ^ (salt << 40))
            };
            (read(130.0, axis) + read(37.0, axis + 8) * 0.35) * reach
        };
        *p = pt(p.x + field(1), p.y + field(2));
    }
}

/// Height of the thinnest slice.
const SLICE: f32 = 5.0;

/// Cuts horizontal slices and slides them sideways.
pub fn glitch(contour: &mut Contour, amount: f32, seed: u64) {
    let slip = |y: f32| {
        let thin = (y / SLICE).floor() as i64;
        let thick = thin.div_euclid(8);
        let pick = |row: i64, salt: u64, rate: f32, reach: f32| {
            if hash(row, 0, seed ^ (salt << 40)) < rate {
                (hash(row, 1, seed ^ (salt << 40)) * 2.0 - 1.0) * reach
            } else {
                0.0
            }
        };
        (pick(thick, 21, 0.4, 150.0) + pick(thin, 22, 0.12, 70.0)) * amount
    };
    let points = flatten(contour);
    let mut out: Vec<Point> = Vec::with_capacity(points.len() * 2);
    let sides = points.len() - usize::from(!contour.closed && !points.is_empty());
    for i in 0..sides {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        // Every edge of a slice crossed by this side, in the order of travel.
        let (low, high) = ((a.y.min(b.y) / SLICE).floor(), (a.y.max(b.y) / SLICE).ceil());
        let mut cuts: Vec<f32> = (low as i64 + 1..high as i64)
            .map(|k| (k as f32 * SLICE - a.y) / (b.y - a.y))
            .filter(|t| *t > 0.0 && *t < 1.0)
            .collect();
        cuts.sort_by(f32::total_cmp);
        cuts.push(1.0);
        let mut from = 0.0;
        for to in cuts {
            // The middle of a piece is safely inside its slice.
            let dx = slip(a.lerp(b, (from + to) / 2.0).y);
            for t in [from, to] {
                let p = a.lerp(b, t);
                let p = pt(p.x + dx, p.y);
                match out[..] {
                    [.., last] if last == p => {}
                    // Skips the middle of straight runs within one slip.
                    [.., q, last] if last.x - q.x == 0.0 && p.x == last.x => {
                        let n = out.len();
                        if (p.y - last.y) * (last.y - q.y) >= 0.0 {
                            out[n - 1] = p;
                        } else {
                            out.push(p);
                        }
                    }
                    _ => out.push(p),
                }
            }
            from = to;
        }
    }
    if !out.is_empty() {
        *contour = Contour { points: out, smooth: false, closed: contour.closed };
    }
}

/// Ink that runs out across a body, along `heading`.
pub fn fade(contours: &[Contour], amount: f32, heading: f32) -> Option<Fade> {
    if amount <= 0.0 {
        return None;
    }
    let b = Bounds::of(contours.iter().flat_map(|c| c.points.iter().copied()))?;
    let middle = pt((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    let (w, h) = ((b.x1 - b.x0) / 2.0, (b.y1 - b.y0) / 2.0);
    let reach = (w * heading.cos()).abs() + (h * heading.sin()).abs();
    (reach > 0.01).then(|| Fade {
        from: middle.polar(heading, -reach),
        to: middle.polar(heading, reach),
        rest: 1.0 - amount,
    })
}

fn subdivide(contour: &mut Contour, longest: f32) {
    let points = &contour.points;
    let mut out = Vec::with_capacity(points.len());
    for (i, &a) in points.iter().enumerate() {
        out.push(a);
        if i + 1 == points.len() && !contour.closed {
            break;
        }
        let b = points[(i + 1) % points.len()];
        let parts = (a.distance(b) / longest).ceil().clamp(1.0, 400.0) as u32;
        out.extend((1..parts).map(|k| a.lerp(b, k as f32 / parts as f32)));
    }
    contour.points = out;
}

/// The corners of the contour once its curves are cut into short sides.
fn flatten(contour: &Contour) -> Vec<Point> {
    use crate::geometry::Step;
    const SIDES: u32 = 5;
    if !contour.smooth {
        return contour.points.clone();
    }
    let mut out: Vec<Point> = Vec::with_capacity(contour.points.len() * SIDES as usize);
    for step in contour.steps() {
        match step {
            Step::Move(p) | Step::Line(p) => out.push(p),
            Step::Curve(c, to) => {
                let from = out.last().copied().unwrap_or(c);
                out.extend((1..=SIDES).map(|i| {
                    let t = i as f32 / SIDES as f32;
                    from.lerp(c, t).lerp(c.lerp(to, t), t)
                }));
            }
            Step::Close => {}
        }
    }
    out
}

/// Smooth noise in `-1.0..=1.0`.
pub fn noise(x: f32, y: f32, seed: u64) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - x0), ease(y - y0));
    let corner = |dx: i64, dy: i64| hash(x0 as i64 + dx, y0 as i64 + dy, seed);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let top = mix(corner(0, 0), corner(1, 0), tx);
    let bottom = mix(corner(0, 1), corner(1, 1), tx);
    mix(top, bottom, ty) * 2.0 - 1.0
}

/// A colour from its hue in degrees, and its depth and light from 0 to 1.
pub fn from_hsl(hue: f32, depth: f32, light: f32) -> [u8; 3] {
    let reach = depth * light.min(1.0 - light);
    [0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + hue / 30.0).rem_euclid(12.0);
        let part = light - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (part * 255.0).round() as u8
    })
}
