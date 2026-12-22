//! Pictures over time.

use std::sync::Arc;

use tiny_skia::Pixmap;

use super::{Error, Options};
use crate::drawing::{Clock, Drawing};
use crate::film::{Stage, clear};
use crate::layer::{Layer, Placed, lay};
use crate::mark::{Mark, Shape};
use crate::render::{self, View};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    /// The patches run for one loop.
    Loop {
        seconds: f32,
        rate: u32,
    },
    /// The drawing makes itself, gesture after gesture.
    Replay {
        seconds: f32,
        /// Pictures per second.
        rate: u32,
        /// How long the finished drawing stays, in seconds.
        hold: f32,
        /// Whether the patches run meanwhile.
        alive: bool,
    },
    /// The same gestures under several seeds, in a loop. The line boils.
    Boil {
        seeds: u32,
        rate: u32,
    },
}

impl Motion {
    pub fn frames(self) -> u32 {
        match self {
            Self::Still => 1,
            Self::Loop { seconds, rate } => ((seconds * rate as f32).round() as u32).max(2),
            Self::Replay { seconds, rate, hold, alive } => {
                // Alive, the end is a film too rather than one long frame.
                let seconds = if alive { seconds + hold } else { seconds };
                ((seconds * rate as f32) as u32).max(2)
            }
            Self::Boil { seeds, .. } => seeds.max(2),
        }
    }

    /// Milliseconds that a frame stays.
    pub fn delay(self, frame: u32) -> u32 {
        match self {
            Self::Still => 0,
            Self::Loop { rate, .. } => 1000 / rate.max(1),
            Self::Replay { rate, hold, alive, .. } => {
                let last = frame + 1 == self.frames() && !alive;
                1000 / rate.max(1) + if last { (hold * 1000.0) as u32 } else { 0 }
            }
            Self::Boil { rate, .. } => 1000 / rate.max(1),
        }
    }

    /// How long it lasts, in seconds.
    pub fn seconds(self) -> f32 {
        match self {
            Self::Loop { seconds, .. } => seconds,
            Self::Replay { seconds, hold, .. } => seconds + hold,
            _ => (0..self.frames()).map(|f| self.delay(f)).sum::<u32>() as f32 / 1000.0,
        }
    }

    /// How many frames of a video, which has one pace, this one takes.
    pub fn shown(self, frame: u32) -> u32 {
        (self.delay(frame) as f32 * self.rate() as f32 / 1000.0).round().max(1.0) as u32
    }

    /// The frames of a whole video.
    pub fn frames_shown(self) -> u32 {
        (0..self.frames()).map(|f| self.shown(f)).sum()
    }

    /// Frames per second.
    pub fn rate(self) -> u32 {
        match self {
            Self::Still => 1,
            Self::Loop { rate, .. } | Self::Replay { rate, .. } | Self::Boil { rate, .. } => {
                rate.max(1)
            }
        }
    }

    /// The moment of the patches at this frame, if they run.
    pub fn clock(self, frame: u32) -> Option<Clock> {
        let length = match self {
            Self::Loop { seconds, .. } => seconds,
            Self::Replay { seconds, hold, alive: true, .. } => seconds + hold,
            _ => return None,
        };
        // The frame after the last would be the first one again.
        Some(Clock { now: length * frame as f32 / self.frames() as f32, length })
    }
}

/// The finished picture, before any motion.
pub fn still(drawing: &Drawing, view: &View, o: &Options) -> Result<Pixmap, Error> {
    Stage::still(drawing, view, o.width, o.height).ok_or_else(too_large)
}

/// A few moments of the film, enough to know its colours.
pub fn glimpses(drawing: &Drawing, view: &View, o: &Options) -> Result<Vec<Pixmap>, Error> {
    let motion = o.motion();
    let frames = motion.frames();
    if motion.clock(0).is_none() {
        // The finished drawing has every colour that appears on the way.
        return Ok(vec![still(drawing, view, o)?]);
    }
    (0..6)
        .filter_map(|i| motion.clock(frames * i / 6))
        .map(|clock| still(&Drawing { clock, ..drawing.clone() }, view, o))
        .collect()
}

fn blank(view: &View, o: &Options) -> Result<Pixmap, Error> {
    match view.paper {
        Some(paper) => render::paper(o.width, o.height, paper),
        None => Pixmap::new(o.width, o.height),
    }
    .ok_or_else(too_large)
}

fn too_large() -> Error {
    Error::Failed("the picture is too large".into())
}

/// Draws every frame in turn.
pub fn play(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    each: &mut dyn FnMut(u32, &Pixmap) -> Result<(), Error>,
) -> Result<(), Error> {
    let motion = o.motion();
    match motion {
        Motion::Still => each(0, &still(drawing, view, o)?),
        Motion::Boil { .. } => {
            for frame in 0..motion.frames() {
                // The first frame is the drawing as it is known.
                let seed = drawing.seed.wrapping_add(u64::from(frame) * 7919);
                let other = Drawing { seed, ..drawing.clone() };
                each(frame, &still(&other, view, o)?)?;
            }
            Ok(())
        }
        Motion::Loop { .. } => {
            let stage = Stage::new(Arc::new(drawing.clone()), *view, o.width, o.height, false)
                .ok_or_else(too_large)?;
            (0..motion.frames()).try_for_each(|frame| {
                let clock = motion.clock(frame).unwrap_or(drawing.clock);
                each(frame, &stage.frame(clock, None))
            })
        }
        Motion::Replay { .. } => replay(drawing, view, o, each),
    }
}

fn replay(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    each: &mut dyn FnMut(u32, &Pixmap) -> Result<(), Error>,
) -> Result<(), Error> {
    // The pauses between marks are left out, and a tap still takes a moment.
    let lasts = |m: &Mark| match (m.samples.first(), m.samples.last()) {
        (Some(a), Some(b)) => (b.time - a.time).max(0.12),
        _ => 0.0,
    };
    let layers: Vec<&Layer> = drawing.visible().collect();
    // As the hand made them, whatever their layer.
    let mut marks: Vec<(usize, &Placed)> =
        layers.iter().enumerate().flat_map(|(i, l)| l.marks.iter().map(move |p| (i, p))).collect();
    marks.sort_by_key(|(_, p)| p.id);
    let total: f32 = marks.iter().map(|(_, p)| lasts(&p.mark)).sum();
    let motion = o.motion();
    let (frames, alive) = match motion {
        Motion::Replay { seconds, hold, alive: true, .. } => {
            (motion.frames(), Some(seconds / (seconds + hold).max(0.01)))
        }
        _ => (motion.frames(), None),
    };
    // What is finished is kept in each layer, unless it goes on moving. A plain
    // first layer needs no plate: it is drawn on the paper.
    let mut ground = blank(view, o)?;
    let direct = |i: usize| i == 0 && layers[0].is_plain();
    let mut plates =
        (0..layers.len())
            .map(|i| {
                if direct(i) {
                    Ok(None)
                } else {
                    Pixmap::new(o.width, o.height).ok_or(()).map(Some)
                }
            })
            .collect::<Result<Vec<_>, ()>>()
            .map_err(|()| too_large())?;
    let over = clear(view);
    let (mut done, mut begun) = (0, 0.0);
    for frame in 0..frames {
        let clock = motion.clock(frame).unwrap_or(drawing.clock);
        // Starts just after the beginning: an empty first frame shows nothing.
        let share = (frame + 1) as f32 / frames as f32;
        let share = alive.map_or(share, |drawn| (share / drawn).min(1.0));
        let now = total * share;
        while let Some(&(layer, p)) = marks.get(done) {
            if share < 1.0 && begun + lasts(&p.mark) > now {
                break;
            }
            if alive.is_none() {
                let shapes = p.mark.expand_at(drawing.scene(clock), p.id);
                match &mut plates[layer] {
                    Some(plate) => render::draw(plate, &shapes, &over),
                    None => render::draw(&mut ground, &shapes, view),
                }
            }
            begun += lasts(&p.mark);
            done += 1;
        }
        // What is only on this frame, layer by layer.
        let mut wet: Vec<Vec<Shape>> = vec![Vec::new(); layers.len()];
        if alive.is_some() {
            for (layer, p) in &marks[..done] {
                wet[*layer].extend(p.mark.expand_at(drawing.scene(clock), p.id));
            }
        }
        if let Some((layer, p)) = marks.get(done).filter(|_| now > begun) {
            let start = p.mark.samples.first().map_or(0.0, |s| s.time);
            let samples = p.mark.samples.iter().copied();
            let samples = samples.take_while(|s| s.time - start <= now - begun).collect();
            let part = Mark { samples, ..(*p.mark).clone() };
            wet[*layer].extend(part.expand_at(drawing.scene(clock), p.id));
        }
        let mut picture = ground.clone();
        for ((layer, plate), wet) in layers.iter().zip(&plates).zip(wet) {
            let rows = 0..o.height as usize;
            match plate {
                None => render::draw(&mut picture, &wet, view),
                Some(plate) if wet.is_empty() => {
                    lay(&mut picture, plate, layer.opacity, layer.blend, rows);
                }
                Some(plate) => {
                    let mut plate = plate.clone();
                    render::draw(&mut plate, &wet, &over);
                    lay(&mut picture, &plate, layer.opacity, layer.blend, rows);
                }
            }
        }
        each(frame, &picture)?;
    }
    Ok(())
}
