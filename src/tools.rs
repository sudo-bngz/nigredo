//! The tools. Each turns a trail into bodies, and each body is a list of
//! contours painted together.
//!
//! Chance is read in order along the trail. The part already drawn therefore
//! keeps its shape while the hand moves on.

use std::f32::consts::TAU;

use crate::chance::Chance;
use crate::geometry::{Contour, Point, Station, capsule, simplify, space_evenly};
use crate::mark::{Sample, Settings};

type Body = Vec<Contour>;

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
    let hard = |points| Contour { points, smooth: false, closed: true };
    let body = if let [only] = line[..] {
        vec![hard(capsule(only.at, radius(only.weight), only.at, radius(only.weight)))]
    } else {
        line.windows(2)
            .map(|w| hard(capsule(w[0].at, radius(w[0].weight), w[1].at, radius(w[1].weight))))
            .collect()
    };
    vec![body]
}

pub fn shape(trail: &[Station], s: &Settings, chance: &mut Chance) -> Vec<Body> {
    let points = space_evenly(trail, 6.0)
        .iter()
        .map(|st| {
            // Rare large spikes read as character, constant small ones as noise.
            let spike = chance.unit().powi(4) * s.size * 2.5 * s.chaos;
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
        let throw = vx.hypot(vy) * s.size / 400.0;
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
    vec![vec![Contour { points, smooth: s.curved, closed }]]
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
            vec![Contour { points, smooth: true, closed: true }]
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
            vec![Contour { points, smooth: false, closed: true }]
        })
        .collect()
}
