use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    pub fn distance(self, o: Point) -> f32 {
        (self.x - o.x).hypot(self.y - o.y)
    }

    pub fn lerp(self, o: Point, t: f32) -> Point {
        pt(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }

    pub fn polar(self, angle: f32, radius: f32) -> Point {
        pt(self.x + angle.cos() * radius, self.y + angle.sin() * radius)
    }
}

/// An outline. A smooth one is drawn as quadratic curves that use the points as
/// controls and pass through the middle of each side.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub points: Vec<Point>,
    pub smooth: bool,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point),
    Close,
}

impl Contour {
    /// The pen movements that draw this contour, the same on screen and in SVG.
    pub fn steps(&self) -> Vec<Step> {
        let p = &self.points;
        let (Some(&first), Some(&last)) = (p.first(), p.last()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(p.len() + 2);
        match (self.smooth, self.closed) {
            (true, true) => {
                out.push(Step::Move(last.lerp(first, 0.5)));
                out.extend(
                    (0..p.len()).map(|i| Step::Curve(p[i], p[i].lerp(p[(i + 1) % p.len()], 0.5))),
                );
            }
            (true, false) => {
                out.push(Step::Move(first));
                out.extend(p.windows(2).skip(1).map(|w| Step::Curve(w[0], w[0].lerp(w[1], 0.5))));
                out.push(Step::Line(last));
            }
            (false, _) => {
                out.push(Step::Move(first));
                out.extend(p[1..].iter().map(|&q| Step::Line(q)));
            }
        }
        if self.closed {
            out.push(Step::Close);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Bounds {
    pub fn of(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        points.into_iter().fold(None, |acc: Option<Self>, p| {
            let b = Self { x0: p.x, y0: p.y, x1: p.x, y1: p.y };
            Some(acc.map_or(b, |a| a.union(b)))
        })
    }

    pub fn union(self, o: Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    pub fn grow(self, by: f32) -> Self {
        Self { x0: self.x0 - by, y0: self.y0 - by, x1: self.x1 + by, y1: self.y1 + by }
    }
}

/// A point on the trail left by the hand, and what was known at that moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Station {
    pub at: Point,
    /// How heavy the hand was.
    pub weight: f32,
    /// Seconds, from the same origin as the samples.
    pub time: f32,
    /// Points per second.
    pub speed: f32,
    /// How loud it was, from 0 to 1.
    pub sound: f32,
    /// Points travelled since the beginning.
    pub along: f32,
}

impl Station {
    fn lerp(self, o: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            at: self.at.lerp(o.at, t),
            weight: mix(self.weight, o.weight),
            time: mix(self.time, o.time),
            speed: mix(self.speed, o.speed),
            sound: mix(self.sound, o.sound),
            along: mix(self.along, o.along),
        }
    }
}

/// Chaikin corner cutting: rounds the trail while keeping both ends.
pub fn round_corners(trail: &[Station]) -> Vec<Station> {
    let (Some(&first), Some(&last)) = (trail.first(), trail.last()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(trail.len() * 2);
    out.push(first);
    for w in trail.windows(2) {
        out.push(w[0].lerp(w[1], 0.25));
        out.push(w[0].lerp(w[1], 0.75));
    }
    out.push(last);
    out
}

/// Stations at equal distances along the trail, always including the first.
pub fn space_evenly(trail: &[Station], step: f32) -> Vec<Station> {
    let Some(&first) = trail.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    let mut until_next = step;
    for w in trail.windows(2) {
        let length = w[0].at.distance(w[1].at);
        let mut along = until_next;
        while along <= length {
            out.push(w[0].lerp(w[1], along / length));
            along += step;
        }
        until_next = along - length;
    }
    out
}

/// Ramer-Douglas-Peucker over position and weight together. `scale` converts a
/// weight to a distance, so a change of width survives like a change of path.
pub fn simplify(trail: &[Station], scale: f32, tolerance: f32) -> Vec<Station> {
    if trail.len() < 3 {
        return trail.to_vec();
    }
    let mut keep = vec![false; trail.len()];
    keep[0] = true;
    keep[trail.len() - 1] = true;
    let mut spans = vec![(0, trail.len() - 1)];
    while let Some((a, b)) = spans.pop() {
        let (from, to) = (trail[a], trail[b]);
        let (dx, dy) = (to.at.x - from.at.x, to.at.y - from.at.y);
        let square = dx * dx + dy * dy;
        let mut worst = (0.0, a);
        for (i, s) in trail.iter().enumerate().take(b).skip(a + 1) {
            let t = if square > 0.0 {
                (((s.at.x - from.at.x) * dx + (s.at.y - from.at.y) * dy) / square).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let on = from.lerp(to, t);
            let off = s.at.distance(on.at).max((s.weight - on.weight).abs() * scale);
            if off > worst.0 {
                worst = (off, i);
            }
        }
        if worst.0 > tolerance {
            keep[worst.1] = true;
            spans.push((a, worst.1));
            spans.push((worst.1, b));
        }
    }
    trail.iter().zip(keep).filter_map(|(s, k)| k.then_some(*s)).collect()
}

/// The convex outline around two discs. Every outline turns the same way, so
/// overlapping ones merge under the non-zero fill rule.
pub fn capsule(a: Point, ra: f32, b: Point, rb: f32) -> Vec<Point> {
    let d = a.distance(b);
    if d <= (ra - rb).abs() + 1e-4 {
        let (c, r) = if ra >= rb { (a, ra) } else { (b, rb) };
        return arc(c, r, 0.0, TAU);
    }
    let heading = (b.y - a.y).atan2(b.x - a.x);
    let open = ((ra - rb) / d).acos();
    let mut out = arc(a, ra, heading + open, heading + TAU - open);
    out.extend(arc(b, rb, heading - open, heading + open));
    out
}

fn arc(c: Point, r: f32, from: f32, to: f32) -> Vec<Point> {
    // Enough sides to stay within a tenth of a pixel of the true circle.
    let side = 2.0 * (1.0 - (0.1 / r.max(0.2)).min(0.9)).acos();
    let sides = ((to - from) / side.min(PI / 3.0)).ceil().max(1.0) as usize;
    (0..=sides).map(|i| c.polar(from + (to - from) * i as f32 / sides as f32, r)).collect()
}

/// Moves, turns, flips and scales points.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    x: [f32; 3],
    y: [f32; 3],
}

impl Placement {
    /// Everything happens around `centre`; the flips come last.
    pub fn new(centre: Point, scale: f32, turn: f32, flip: (bool, bool)) -> Self {
        let (sin, cos) = (turn.sin() * scale, turn.cos() * scale);
        let fx = if flip.0 { -1.0 } else { 1.0 };
        let fy = if flip.1 { -1.0 } else { 1.0 };
        let (a, b, c, d) = (cos * fx, -sin * fx, sin * fy, cos * fy);
        Self {
            x: [a, b, centre.x - a * centre.x - b * centre.y],
            y: [c, d, centre.y - c * centre.x - d * centre.y],
        }
    }

    /// The same, then moved.
    pub fn shifted(mut self, x: f32, y: f32) -> Self {
        self.x[2] += x;
        self.y[2] += y;
        self
    }

    /// This one, and then another.
    pub fn then(&self, next: &Self) -> Self {
        let ([a, b, e], [c, d, f]) = (self.x, self.y);
        let row = |[p, q, r]: [f32; 3]| [p * a + q * c, p * b + q * d, p * e + q * f + r];
        Self { x: row(next.x), y: row(next.y) }
    }

    /// How much bigger it makes things.
    pub fn scale(&self) -> f32 {
        (self.x[0] * self.y[1] - self.x[1] * self.y[0]).abs().sqrt()
    }

    /// Whether something is left of what it moves.
    pub fn is_sane(&self) -> bool {
        self.x.iter().chain(&self.y).all(|v| v.is_finite() && v.abs() < 1e6)
            && (1e-4..1e4).contains(&self.scale())
    }

    /// Where a point was before. Nothing here makes everything flat.
    pub fn undo(&self, p: Point) -> Point {
        let ([a, b, e], [c, d, f]) = (self.x, self.y);
        let (x, y, by) = (p.x - e, p.y - f, a * d - b * c);
        pt((d * x - b * y) / by, (a * y - c * x) / by)
    }

    pub fn apply(&self, p: Point) -> Point {
        let along = |[a, b, c]: [f32; 3]| a * p.x + b * p.y + c;
        pt(along(self.x), along(self.y))
    }
}
