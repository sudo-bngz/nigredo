//! Runs a gesture through a patch.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{Id, Input, Kind, Module, Patch};
use crate::affects;
use crate::chance::{Chance, hash};
use crate::drawing::Scene;
use crate::geometry::{Placement, Point, Station};
use crate::mark::{Ink, Shape};
use crate::pen;
use crate::timeline::Turned;
use crate::tools::{self, Dials};
use crate::track::Part;

/// What the patch is given, besides the gesture.
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    pub ink: Ink,
    pub opacity: f32,
    /// Width of the line, or `None` to fill.
    pub line: Option<f32>,
    /// Where the mirrors cross.
    pub centre: Point,
    pub scene: Scene<'a>,
    /// The position of the mark in the drawing.
    pub mark: u64,
    /// Knobs that the film turns.
    pub turned: &'a [Turned],
}

/// A shape on its way through the patch.
#[derive(Clone)]
struct Body {
    shape: Shape,
    /// Stays the same while the gesture grows, whatever comes before.
    key: u64,
    /// The moment of the gesture that made it. Controls are read there.
    born: Station,
}

struct Player<'a> {
    modules: HashMap<Id, &'a Module>,
    cables: HashMap<(Id, Input), ((Id, u8), f32)>,
    env: Env<'a>,
    /// The knobs that the film turns, and to what position.
    turned: HashMap<(Id, usize), f32>,
    raw: Vec<Station>,
    trail: Vec<Station>,
    start: f32,
    /// One output can feed several modules.
    done: RefCell<HashMap<Id, Rc<Vec<Body>>>>,
}

pub fn play(patch: &Patch, samples: &[crate::mark::Sample], env: Env) -> Vec<Shape> {
    let Some(sheet) = patch.find(Kind::Sheet) else {
        return Vec::new();
    };
    let raw = pen::weigh(samples);
    if raw.is_empty() {
        return Vec::new();
    }
    let player = Player::new(patch, env, raw);
    let bodies = player.ink_into((sheet, Input::Port(0)));
    drop(player);
    // Not cloned when the sheet is the only one to hold them.
    let bodies = Rc::try_unwrap(bodies).unwrap_or_else(|shared| (*shared).clone());
    bodies.into_iter().map(|b| b.shape).filter(|s| s.opacity > 0.002).collect()
}

/// What a control output gives at each of these moments, for the lights and the
/// screens. `start` is when the stroke began.
pub fn read_control(
    patch: &Patch,
    from: (Id, u8),
    at: &[Station],
    start: f32,
    scene: Scene,
) -> Vec<f32> {
    let env = Env {
        ink: Ink::Paper,
        opacity: 1.0,
        line: None,
        centre: Point::default(),
        scene,
        mark: 0,
        turned: &[],
    };
    let mut player = Player::new(patch, env, Vec::new());
    player.start = start;
    at.iter().map(|at| player.control(from, at)).collect()
}

impl<'a> Player<'a> {
    fn new(patch: &'a Patch, env: Env<'a>, raw: Vec<Station>) -> Self {
        let turned = env.turned.iter().filter_map(|t| {
            let mut same = patch.modules.iter().filter(|m| m.kind == t.kind);
            Some(((same.nth(usize::from(t.nth))?.id, usize::from(t.knob)), t.position))
        });
        Self {
            modules: patch.modules.iter().map(|m| (m.id, m)).collect(),
            cables: patch.cables.iter().map(|c| (c.to, (c.from, c.amount))).collect(),
            turned: turned.collect(),
            env,
            trail: pen::round(&raw),
            start: raw.first().map_or(0.0, |s| s.time),
            raw,
            done: RefCell::default(),
        }
    }

    /// A knob at one moment, turned by whatever is plugged into it.
    fn knob(&self, m: &Module, i: usize, at: &Station) -> f32 {
        let Some(knob) = m.kind.spec().knobs.get(i) else {
            return 0.0;
        };
        let mut rest = m.knobs.get(i).copied().unwrap_or(0.0);
        if !self.turned.is_empty()
            && let Some(position) = self.turned.get(&(m.id, i))
        {
            rest = *position;
        }
        let turned = match self.cables.get(&(m.id, Input::Knob(i as u8))) {
            Some(&(from, amount)) => rest + self.control(from, at) * amount,
            None => rest,
        };
        knob.value(turned)
    }

    fn switch(&self, m: &Module, i: usize) -> u8 {
        m.switches.get(i).copied().unwrap_or(0)
    }

    /// How far a clock has run at this moment.
    fn clock(&self, setting: u8, at: &Station) -> f32 {
        match setting {
            0 => at.time,
            1 => at.time - self.start,
            // A hand covers some 400 points in an ordinary second.
            2 => at.along / 400.0,
            _ => 0.0,
        }
    }

    /// The speed at which a module moves by itself.
    fn flow(&self, m: &Module) -> f32 {
        let knobs = m.kind.spec().knobs;
        let flow = knobs.iter().position(|k| k.is_flow());
        flow.map_or(0.0, |i| knobs[i].value(m.knobs.get(i).copied().unwrap_or(0.0)))
    }

    /// Where a field has drifted, going at `speed` along a circle: that is the
    /// way for it to always move on and still come back.
    fn drift(&self, speed: f32) -> Point {
        let radius = speed * self.env.scene.clock.length / std::f32::consts::TAU;
        let angle = self.env.scene.clock.share() * std::f32::consts::TAU;
        Point { x: (angle.cos() - 1.0) * radius, y: angle.sin() * radius }
    }

    fn control(&self, (id, out): (Id, u8), at: &Station) -> f32 {
        let Some(&m) = self.modules.get(&id) else {
            return 0.0;
        };
        if m.off {
            return 0.0;
        }
        let into =
            |i: u8| self.cables.get(&(id, Input::Port(i))).map(|&(from, _)| self.control(from, at));
        // The same drawing seed, but other numbers for each module.
        let seed = self.env.scene.seed ^ (u64::from(id) + 1) << 32;
        match m.kind {
            Kind::Hand if out == 1 => at.weight,
            Kind::Hand => at.speed / (at.speed + 600.0),
            Kind::Sound => at.sound,
            Kind::Track => {
                let Some(excerpt) = self.env.scene.excerpt else {
                    return 0.0;
                };
                // Further along the stroke, the music is heard later.
                let late = match self.switch(m, 0) {
                    0 => 0.0,
                    1 => at.time - self.start,
                    _ => at.along / 400.0,
                } * self.knob(m, 1, at);
                let clock = self.env.scene.clock;
                let now = excerpt.at((clock.now - late).rem_euclid(clock.length.max(0.01)));
                let part = Part::ALL[usize::from(out).min(Part::ALL.len() - 1)];
                excerpt.track.read(part, now, self.knob(m, 0, at))
            }
            Kind::Lfo => {
                let turns = self.clock(self.switch(m, 1), at) * self.knob(m, 0, at)
                    + self.knob(m, 1, at)
                    - self.env.scene.clock.turns(self.flow(m));
                let p = turns.rem_euclid(1.0);
                match self.switch(m, 0) {
                    0 => (p * std::f32::consts::TAU).sin(),
                    1 => 1.0 - 4.0 * (p - 0.5).abs(),
                    2 => 1.0 - 2.0 * p,
                    _ => {
                        if p < 0.5 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                }
            }
            Kind::Sequencer => {
                let steps = self.knob(m, 9, at).max(1.0) as i64;
                // It moves by whole rounds, or the loop would end on another step.
                let gone = self.env.scene.clock.turns(self.flow(m) / steps as f32) * steps as f32;
                let beat = self.clock(self.switch(m, 1), at) * self.knob(m, 8, at) - gone;
                let step = |k: i64| self.knob(m, k.rem_euclid(steps) as usize, at);
                held(beat, self.switch(m, 0) == 1, step)
            }
            Kind::Chance => {
                let beat = self.clock(self.switch(m, 1), at) * self.knob(m, 0, at);
                let glides = self.switch(m, 0) == 1;
                // Each step draws again where it is, as often as it flows.
                let draws = self.env.scene.clock.whole(self.flow(m)).max(1);
                let draw = self.env.scene.clock.share() * draws as f32;
                let step = |k: i64| held(draw, glides, |n| hash(k, n.rem_euclid(draws), seed));
                held(beat, glides, step) * 2.0 - 1.0
            }
            Kind::Terrain => {
                let scale = self.knob(m, 0, at).max(1.0);
                let drift = self.drift(self.flow(m));
                let (x, y) = (at.at.x / scale + drift.x, at.at.y / scale + drift.y);
                // Noise rarely reaches its bounds: it is widened, then held.
                (affects::noise(x, y, seed) * 1.6).clamp(-1.0, 1.0)
            }
            Kind::Envelope => {
                let mut since = at.time - self.start;
                if self.switch(m, 0) == 1 {
                    let pulses = self.env.scene.clock.whole(self.flow(m)).max(1) as f32;
                    since = (self.env.scene.clock.now - since)
                        .rem_euclid(self.env.scene.clock.length / pulses);
                }
                let (attack, decay) = (self.knob(m, 0, at), self.knob(m, 1, at));
                if since < attack {
                    since / attack
                } else {
                    (1.0 - (since - attack) / decay).max(0.0)
                }
            }
            Kind::Combine => {
                let (a, b) = match (into(0), into(1)) {
                    (Some(a), Some(b)) => (a, b),
                    // With one cable it only passes it on.
                    (a, b) => return a.or(b).unwrap_or(0.0),
                };
                match self.switch(m, 0) {
                    0 => (a + b).clamp(-1.0, 1.0),
                    1 => a * b,
                    2 => a.max(b),
                    _ => a.min(b),
                }
            }
            _ => 0.0,
        }
    }

    fn ink_into(&self, to: (Id, Input)) -> Rc<Vec<Body>> {
        self.cables.get(&to).map_or_else(Rc::default, |&(from, _)| self.ink(from.0))
    }

    fn ink(&self, id: Id) -> Rc<Vec<Body>> {
        if let Some(done) = self.done.borrow().get(&id) {
            return done.clone();
        }
        let bodies = match self.modules.get(&id) {
            Some(m) if m.kind == Kind::Mixer => self.mix(m),
            Some(m) => match tools::by_kind(m.kind) {
                Some(tool) => Rc::new(self.create(m, tool)),
                None if m.off => self.ink_into((id, Input::Port(0))),
                None => Rc::new(self.affect(m, &self.ink_into((id, Input::Port(0))))),
            },
            None => Rc::default(),
        };
        self.done.borrow_mut().insert(id, bodies.clone());
        bodies
    }

    fn mix(&self, m: &Module) -> Rc<Vec<Body>> {
        if m.off {
            return self.ink_into((m.id, Input::Port(0)));
        }
        let mut all = Vec::new();
        for i in 0..m.kind.spec().inputs.len() {
            for body in self.ink_into((m.id, Input::Port(i as u8))).iter() {
                let mut body = body.clone();
                body.shape.opacity *= self.knob(m, i, &body.born);
                all.push(body);
            }
        }
        Rc::new(all)
    }

    fn create(&self, m: &Module, tool: tools::Tool) -> Vec<Body> {
        if m.off || !self.cables.contains_key(&(m.id, Input::Port(0))) {
            return Vec::new();
        }
        let dials = Dials {
            size: &|at| self.knob(m, 0, at),
            chaos: &|at| self.knob(m, 1, at),
            weight: &|at| self.knob(m, 2, at),
            // Spacing cannot change on the way, or everything would shift.
            pace: (m.kind.spec().knobs.first())
                .map_or(0.0, |k| k.value(m.knobs.first().copied().unwrap_or(0.5))),
            line: self.env.line,
            curved: self.switch(m, 0) == 0,
        };
        let mut chance = Chance::new(self.env.scene.seed, self.env.mark, m.id);
        tool(&self.trail, &self.raw, &dials, &mut chance)
            .into_iter()
            .enumerate()
            .map(|(i, made)| Body {
                shape: Shape {
                    contours: made.contours,
                    ink: self.env.ink,
                    opacity: self.env.opacity * made.tone,
                    line: made.line,
                    fade: None,
                    picture: None,
                },
                key: self.env.mark << 44 | u64::from(m.id) << 32 | i as u64,
                born: made.born,
            })
            .collect()
    }

    fn affect(&self, m: &Module, bodies: &[Body]) -> Vec<Body> {
        let seed = self.env.scene.seed;
        // A source of chance for one body, whatever stands before it.
        let pick = |b: &Body, n: i64| hash(b.key as i64, n, seed ^ u64::from(m.id) << 48);
        match m.kind {
            Kind::Mirror => {
                let flips: &[(bool, bool)] = match self.switch(m, 0) {
                    0 => &[(false, false), (true, false)],
                    1 => &[(false, false), (false, true)],
                    _ => &[(false, false), (true, false), (false, true), (true, true)],
                };
                flips
                    .iter()
                    .flat_map(|&flip| {
                        let place = Placement::new(self.env.centre, 1.0, 0.0, flip);
                        bodies.iter().map(move |b| placed(b, &place, 1.0))
                    })
                    .collect()
            }
            Kind::Kaleidoscope => {
                let folds: Vec<(u32, f32)> = bodies
                    .iter()
                    .map(|b| {
                        let turn = self.knob(m, 1, &b.born).to_radians();
                        (self.knob(m, 0, &b.born).max(1.0) as u32, turn)
                    })
                    .collect();
                let most = folds.iter().map(|f| f.0).max().unwrap_or(1);
                let mut out = Vec::with_capacity(bodies.len() * most as usize);
                for fold in 0..most {
                    for (b, &(count, turn)) in bodies.iter().zip(&folds) {
                        if fold < count {
                            let angle = std::f32::consts::TAU * fold as f32 / count as f32 + turn;
                            out.push(placed(b, &self.around(1.0, angle), 1.0));
                        }
                    }
                }
                out
            }
            Kind::Echo => {
                let most =
                    bodies.iter().map(|b| self.knob(m, 0, &b.born) as u32).max().unwrap_or(0);
                let mut out = Vec::with_capacity(bodies.len() * (most as usize + 1));
                // Under the ink itself, the faintest at the bottom.
                for copy in (0..=most).rev() {
                    for b in bodies {
                        if copy > self.knob(m, 0, &b.born) as u32 {
                            continue;
                        }
                        let n = copy as i32;
                        let scale = self.knob(m, 1, &b.born).powi(n);
                        let turn = self.knob(m, 3, &b.born).to_radians() * copy as f32;
                        let mut b = placed(b, &self.around(scale, turn), scale);
                        b.shape.opacity *= self.knob(m, 2, &b.born).powi(n);
                        out.push(b);
                    }
                }
                out
            }
            Kind::Displace => each(bodies, |b| {
                let scale = self.knob(m, 1, &b.born);
                let drift = self.drift(self.flow(m) * 130.0 * scale);
                for contour in &mut b.shape.contours {
                    // Read at every point: a terrain can bend one side only.
                    let amount = |p: Point| self.knob(m, 0, &Station { at: p, ..b.born });
                    affects::bend(contour, &amount, scale, drift, seed);
                }
            }),
            Kind::Glitch => {
                // Other slices every so often. The first are those of the still.
                let cuts = self.env.scene.clock.whole(self.flow(m)).max(1) as u64;
                let cut = (self.env.scene.clock.share() * cuts as f32) as u64 % cuts;
                let seed = seed ^ cut << 20;
                each(bodies, |b| {
                    let amount = self.knob(m, 0, &b.born);
                    if amount > 0.0 {
                        b.shape.contours.iter_mut().for_each(|c| affects::glitch(c, amount, seed));
                    }
                })
            }
            Kind::Gradient => {
                let turned = self.switch(m, 0) == 1;
                // Without an angle of its own, one for the whole mark.
                let any = hash(self.env.mark as i64, i64::from(m.id), seed);
                each(bodies, |b| {
                    let angle = if turned {
                        self.knob(m, 1, &b.born).to_radians()
                    } else {
                        any * std::f32::consts::TAU
                    };
                    b.shape.fade =
                        affects::fade(&b.shape.contours, self.knob(m, 0, &b.born), angle);
                })
            }
            Kind::Switcher => each(bodies, |b| {
                let amount = self.knob(m, 0, &b.born);
                // One pick is shared and moves the light, the others the hue.
                let picks = [0, 1, 2, 3].map(|n| pick(b, n) * 2.0 - 1.0);
                if let Ink::Colour(colour) = &mut b.shape.ink
                    && amount > 0.0
                {
                    for (c, own) in colour.iter_mut().zip(&picks[1..]) {
                        let moved = f32::from(*c) + (picks[0] * 90.0 + own * 130.0) * amount;
                        *c = moved.round().clamp(0.0, 255.0) as u8;
                    }
                }
            }),
            Kind::Colour => each(bodies, |b| {
                if let Ink::Colour(colour) = &mut b.shape.ink {
                    let [h, s, l] = [0, 1, 2].map(|i| self.knob(m, i, &b.born));
                    *colour = affects::from_hsl(h, s, l);
                }
            }),
            Kind::Move => each(bodies, |b| {
                let [x, y, scale, turn] = [0, 1, 2, 3].map(|i| self.knob(m, i, &b.born));
                let around = if self.switch(m, 0) == 0 { b.born.at } else { self.env.centre };
                let place =
                    Placement::new(around, scale, turn.to_radians(), (false, false)).shifted(x, y);
                *b = placed(b, &place, scale);
            }),
            Kind::Vca => {
                let cuts = self.switch(m, 0) == 1;
                let mut out = Vec::with_capacity(bodies.len());
                for b in bodies {
                    let level = self.knob(m, 0, &b.born);
                    if cuts && level < 0.5 {
                        continue;
                    }
                    let mut b = b.clone();
                    b.shape.opacity *= if cuts { 1.0 } else { level };
                    out.push(b);
                }
                out
            }
            _ => bodies.to_vec(),
        }
    }

    fn around(&self, scale: f32, turn: f32) -> Placement {
        Placement::new(self.env.centre, scale, turn, (false, false))
    }
}

/// The value of a stepped control: held until the next step, or sliding to it.
fn held(beat: f32, glides: bool, step: impl Fn(i64) -> f32) -> f32 {
    let now = beat.floor();
    let value = step(now as i64);
    if !glides {
        return value;
    }
    let t = beat - now;
    value + (step(now as i64 + 1) - value) * t * t * (3.0 - 2.0 * t)
}

fn each(bodies: &[Body], mut change: impl FnMut(&mut Body)) -> Vec<Body> {
    let mut bodies = bodies.to_vec();
    bodies.iter_mut().for_each(&mut change);
    bodies
}

fn placed(b: &Body, place: &Placement, scale: f32) -> Body {
    let shape = b.shape.placed(place, scale);
    Body { shape, key: b.key, born: Station { at: place.apply(b.born.at), ..b.born } }
}
