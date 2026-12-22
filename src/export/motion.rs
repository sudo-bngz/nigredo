//! Pictures over time.

use tiny_skia::Pixmap;

use super::{Error, Options};
use crate::drawing::Drawing;
use crate::mark::{Mark, Shape};
use crate::render::{self, View};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    /// The drawing makes itself, gesture after gesture.
    Replay {
        seconds: f32,
        /// Pictures per second.
        rate: u32,
        /// How long the finished drawing stays, in seconds.
        hold: f32,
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
            Self::Replay { seconds, rate, .. } => ((seconds * rate as f32) as u32).max(2),
            Self::Boil { seeds, .. } => seeds.max(2),
        }
    }

    /// Milliseconds that a frame stays.
    pub fn delay(self, frame: u32) -> u32 {
        match self {
            Self::Still => 0,
            Self::Replay { rate, hold, .. } => {
                let last = frame + 1 == self.frames();
                1000 / rate.max(1) + if last { (hold * 1000.0) as u32 } else { 0 }
            }
            Self::Boil { rate, .. } => 1000 / rate.max(1),
        }
    }
}

/// The finished picture, before any motion.
pub fn still(drawing: &Drawing, view: &View, o: &Options) -> Result<Pixmap, Error> {
    let mut canvas = blank(view, o)?;
    let shapes: Vec<Shape> = drawing.shapes().collect();
    render::draw(&mut canvas, &shapes, view);
    Ok(canvas)
}

fn blank(view: &View, o: &Options) -> Result<Pixmap, Error> {
    match view.paper {
        Some(paper) => render::paper(o.width, o.height, paper),
        None => Pixmap::new(o.width, o.height),
    }
    .ok_or_else(|| Error::Failed("the picture is too large".into()))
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
    let total: f32 = drawing.marks.iter().map(lasts).sum();
    let frames = o.motion().frames();
    let mut dry = blank(view, o)?;
    let (mut done, mut begun) = (0, 0.0);
    for frame in 0..frames {
        let last = frame + 1 == frames;
        // Starts just after the beginning: an empty first frame shows nothing.
        let now = total * (frame + 1) as f32 / frames as f32;
        while let Some(mark) = drawing.marks.get(done) {
            if !last && begun + lasts(mark) > now {
                break;
            }
            render::draw(&mut dry, &mark.expand(drawing.seed, done), view);
            begun += lasts(mark);
            done += 1;
        }
        match drawing.marks.get(done) {
            Some(mark) if now > begun => {
                let start = mark.samples.first().map_or(0.0, |s| s.time);
                let samples = mark
                    .samples
                    .iter()
                    .copied()
                    .take_while(|s| s.time - start <= now - begun)
                    .collect();
                let part = Mark { samples, ..mark.clone() };
                let mut wet = dry.clone();
                render::draw(&mut wet, &part.expand(drawing.seed, done), view);
                each(frame, &wet)?;
            }
            _ => each(frame, &dry)?,
        }
    }
    Ok(())
}
