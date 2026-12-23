//! Shows the film on the sheet while it runs.
//!
//! Frames are drawn on another thread, one at a time. When they take too long
//! they get coarser, so that the movement stays fluid and the toolbar answers.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use nigredo::film::{Plates, Stage};
use nigredo::geometry::{Bounds, pt};
use nigredo::render::View;
use nigredo::{Clock, Drawing, Mark};

struct Shot {
    drawing: Arc<Drawing>,
    clock: Clock,
    wet: Option<Mark>,
    size: [u32; 2],
    view: View,
}

struct Print {
    image: ColorImage,
    seconds: f32,
}

pub struct Projector {
    shots: Sender<Shot>,
    prints: Receiver<Print>,
    /// A frame is being drawn.
    busy: bool,
    texture: Option<TextureHandle>,
    /// The share of the full resolution that the machine can follow.
    quality: f32,
    /// What the last frame asked for shows, to not draw it twice.
    shown: Option<(Arc<Drawing>, Clock, usize, Vec2, Bounds, f32)>,
}

/// Slower than this, frames get coarser.
const SLOW: f32 = 1.0 / 24.0;
const FAST: f32 = 1.0 / 70.0;
const COARSEST: f32 = 0.3;

/// The next quality, after a frame that took this long. It drops at once to what
/// the machine can follow, and comes back slowly, not to hesitate between two.
fn follow(quality: f32, seconds: f32) -> f32 {
    if seconds > SLOW {
        // The time goes with the surface, more or less.
        let drop = (SLOW * 0.8 / seconds).sqrt().clamp(0.4, 0.9);
        (quality * drop).max(COARSEST)
    } else if seconds < FAST {
        (quality * 1.1).min(1.0)
    } else {
        quality
    }
}

impl Projector {
    pub fn new(ctx: Context) -> Self {
        let (shots, todo) = channel::<Shot>();
        let (done, prints) = channel();
        // Ends when the projector is dropped, which closes the channel.
        std::thread::spawn(move || {
            let mut stage: Option<(Arc<Drawing>, [u32; 2], View, Stage)> = None;
            let mut plates = Plates::default();
            while let Ok(shot) = todo.recv() {
                let start = Instant::now();
                let ready = stage.as_mut().is_some_and(|(d, size, view, stage)| {
                    let same = Arc::ptr_eq(d, &shot.drawing) || stage.retime(&shot.drawing);
                    if same {
                        *d = shot.drawing.clone();
                    }
                    same && *size == shot.size && *view == shot.view
                });
                if !ready {
                    let [w, h] = shot.size;
                    let copy = shot.drawing.clone();
                    let new = if copy.plays {
                        Stage::new(copy, shot.view, w, h, true)
                    } else {
                        Stage::resting(copy, shot.view, w, h, &mut plates)
                    };
                    stage = new.map(|s| (shot.drawing.clone(), shot.size, shot.view, s));
                }
                let Some((_, _, _, stage)) = &stage else { break };
                // At rest, all that is done counts: it is done again for each change.
                let start = if shot.drawing.plays { Instant::now() } else { start };
                let frame = stage.frame(shot.clock, shot.wet.as_ref());
                let size = shot.size.map(|v| v as usize);
                let image = ColorImage::from_rgba_premultiplied(size, frame.data());
                let seconds = start.elapsed().as_secs_f32();
                if done.send(Print { image, seconds }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { shots, prints, busy: false, texture: None, quality: 1.0, shown: None }
    }

    /// Whether it has something to show.
    pub fn has_shown(&self) -> bool {
        self.texture.is_some()
    }

    /// Asks for this moment, unless a frame is still being drawn. A film at rest
    /// is shown at full resolution.
    pub fn show(
        &mut self,
        ctx: &Context,
        drawing: &Arc<Drawing>,
        clock: Clock,
        wet: Option<&Mark>,
        // How large it is on screen, and what part of the plane it shows.
        (sheet, place): (Vec2, Bounds),
        runs: bool,
    ) -> Option<&TextureHandle> {
        if let Some(print) = self.prints.try_iter().last() {
            self.busy = false;
            if runs {
                self.quality = follow(self.quality, print.seconds);
            }
            let options = TextureOptions::LINEAR;
            match &mut self.texture {
                Some(texture) => texture.set(print.image, options),
                None => self.texture = Some(ctx.load_texture("film", print.image, options)),
            }
        }
        let quality = if runs { self.quality } else { 1.0 };
        let samples = wet.map_or(0, |m| m.samples.len());
        let same = self.shown.as_ref().is_some_and(|(d, c, n, s, p, q)| {
            Arc::ptr_eq(d, drawing) && *c == clock && *n == samples && *s == sheet && *p == place
                // A coarse frame is drawn again once the film rests.
                && (runs || *q == quality)
        });
        if !self.busy && !same {
            let scale = ctx.pixels_per_point() * quality;
            let size = sheet * scale;
            let size = [size.x, size.y].map(|v| (v.round() as u32).max(1));
            let view = View {
                origin: pt(place.x0, place.y0),
                scale: size[0] as f32 / (place.x1 - place.x0),
                paper: Some(drawing.paper),
            };
            let wet = wet.cloned();
            let shot = Shot { drawing: drawing.clone(), clock, wet, size, view };
            self.busy = self.shots.send(shot).is_ok();
            self.shown = Some((drawing.clone(), clock, samples, sheet, place, quality));
        }
        self.texture.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quality_settles_soon_where_the_machine_can_follow() {
        // Frames that take a tenth of a second when complete.
        let time = |quality: f32| 0.1 * quality * quality;
        let mut quality = 1.0;
        for _ in 0..3 {
            quality = follow(quality, time(quality));
        }
        assert!(time(quality) <= SLOW && quality > 0.5);
        let settled = quality;
        (0..100).for_each(|_| quality = follow(quality, time(quality)));
        assert_eq!(quality, settled);
        assert_eq!(follow(COARSEST, 1.0), COARSEST);
        assert_eq!(follow(1.0, 0.001), 1.0);
    }
}
