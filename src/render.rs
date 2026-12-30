//! Rasterises shapes. The canvas is a stack of dried ink: marks are only added.

use std::ops::Range;
use std::sync::Mutex;

use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PixmapMut, SpreadMode,
    Transform,
};

use crate::geometry::{Point, pt};
use crate::mark::{Colour, Fade, Ink, Shape};
use crate::media::Levels;
use crate::raster::{self, FINE, Fit, Mask, Pool, Slope};

pub fn paper(width: u32, height: u32, [r, g, b]: Colour) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(Color::from_rgba8(r, g, b, 255));
    Some(pixmap)
}

/// Which part of the plane is drawn, how large, and on what.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The point that lands on the top left corner.
    pub origin: Point,
    /// Pixels per point.
    pub scale: f32,
    /// `None` for a transparent ground, on which paper ink erases.
    pub paper: Option<Colour>,
}

impl View {
    /// The sheet as it lies on screen.
    pub fn sheet(paper: Colour, scale: f32) -> Self {
        Self { origin: pt(0.0, 0.0), scale, paper: Some(paper) }
    }
}

/// Draws the shapes in order, on all cores. The canvas is cut in bands that are
/// painted in parallel, since a folded and echoed mark can hold thousands of shapes.
pub fn draw(pixmap: &mut Pixmap, shapes: &[Shape], view: &View) {
    draw_all(pixmap, &[shapes], view);
}

pub(crate) fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The same with the shapes of several marks.
pub(crate) fn draw_all(pixmap: &mut Pixmap, marks: &[&[Shape]], view: &View) {
    if marks.iter().any(|m| m.iter().any(|s| s.picture.is_some())) {
        // Pictures are laid by other means, each at its turn.
        for run in
            marks.iter().flat_map(|m| m.chunk_by(|a, b| a.picture.is_none() && b.picture.is_none()))
        {
            let shown = run[0].picture.as_ref().and_then(|p| p.media.picture(p.frame));
            match shown {
                Some(picture) => lay_picture(pixmap, &run[0], &picture, view),
                None => {
                    let bare = |s: &Shape| Shape {
                        opacity: s.opacity * if s.picture.is_some() { 0.3 } else { 1.0 },
                        picture: None,
                        ..s.clone()
                    };
                    let run: Vec<Shape> = run.iter().map(bare).collect();
                    draw_all(pixmap, &[&run], view);
                }
            }
        }
        return;
    }
    let shapes = marks.iter().copied().flatten();
    let points = shapes.flat_map(|s| &s.contours).map(|c| c.points.len()).sum::<usize>();
    // A few points are drawn before the threads would have started.
    let workers = if points < 300 { 1 } else { cores() };
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let fit = Fit {
        origin: view.origin,
        scale: view.scale * FINE,
        width: width as f32,
        height: height as f32,
    };
    let parts = if workers == 1 { 1 } else { workers * 4 };
    let count = marks.iter().map(|m| m.len()).sum::<usize>();
    let sheaves =
        share(marks.iter().flat_map(|m| m.chunks(count.div_ceil(parts).max(1))), workers, |s| {
            Sheaf::new(s, view, &fit)
        });

    let ready = || sheaves.iter().flat_map(|s| &s.ready);
    let top = ready().map(|r| r.top).fold(f32::INFINITY, f32::min) / FINE;
    let bottom = ready().map(|r| r.bottom).fold(f32::NEG_INFINITY, f32::max) / FINE;
    let first = top.floor().clamp(0.0, height as f32) as usize;
    let last = bottom.ceil().clamp(0.0, height as f32) as usize;
    if first >= last {
        return;
    }
    // More bands than workers, because some are emptier than others, and short
    // ones, because their masks stay close to the processor.
    let rows = (last - first).div_ceil(parts).clamp(16, 64);
    let row = width * 4;
    let area = &mut pixmap.data_mut()[first * row..last * row];
    share(area.chunks_mut(row * rows).enumerate(), workers, |(i, band)| {
        let top = first + i * rows;
        let mut mask = Mask::new(width, top, band.len() / row);
        let (from, to) = (top as f32 * FINE, (top + band.len() / row) as f32 * FINE);
        for sheaf in &sheaves {
            for r in sheaf.ready.iter().filter(|r| r.bottom >= from && r.top <= to) {
                mask.paint(&sheaf.pool, &sheaf.pool.outlines[r.outlines.clone()], &r.ink, band);
            }
        }
    });
}

/// Fills the four corners of a shape with a picture.
fn lay_picture(pixmap: &mut Pixmap, shape: &Shape, picture: &Levels, view: &View) {
    let Some([a, b, c, d]) = shape.contours.first().and_then(|c| c.points.first_chunk::<4>())
    else {
        return;
    };
    let on = |p: &Point| ((p.x - view.origin.x) * view.scale, (p.y - view.origin.y) * view.scale);
    let [a, b, c, d] = [a, b, c, d].map(on);
    let far = |p: (f32, f32), q: (f32, f32)| (q.0 - p.0).hypot(q.1 - p.1);
    let whole = picture.whole();
    let scale = (far(a, b) / whole.width() as f32).max(far(a, d) / whole.height() as f32);
    let from = picture.for_scale(scale);
    let (w, h) = (from.width() as f32, from.height() as f32);
    let along = Transform::from_row(
        (b.0 - a.0) / w,
        (b.1 - a.1) / w,
        (d.0 - a.0) / h,
        (d.1 - a.1) / h,
        a.0,
        a.1,
    );
    let mut path = PathBuilder::new();
    path.move_to(a.0, a.1);
    [b, c, d].iter().for_each(|p| path.line_to(p.0, p.1));
    path.close();
    // Without a surface, there is nothing to see.
    let (Some(path), Some(_)) = (path.finish(), along.invert()) else {
        return;
    };
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let seen = path.bounds();
    let first = seen.top().floor().clamp(0.0, height as f32) as usize;
    let last = seen.bottom().ceil().clamp(0.0, height as f32) as usize;
    if first >= last {
        return;
    }
    let row = width * 4;
    let rows = (last - first).div_ceil(cores() * 2).max(32);
    let opacity = shape.opacity.clamp(0.0, 1.0);
    let quality = FilterQuality::Bilinear;
    let area = &mut pixmap.data_mut()[first * row..last * row];
    share(area.chunks_mut(row * rows).enumerate(), cores(), |(i, band)| {
        let high = (band.len() / row) as u32;
        let up = Transform::from_translate(0.0, -((first + i * rows) as f32));
        if let Some(mut band) = PixmapMut::from_bytes(band, width as u32, high) {
            let shader = Pattern::new(from.as_ref(), SpreadMode::Pad, quality, opacity, along);
            let paint = Paint { shader, anti_alias: true, ..Paint::default() };
            band.fill_path(&path, &paint, FillRule::Winding, up, None);
        }
    });
}

/// Hands out work to threads, and gives the results in order.
pub(crate) fn share<T: Send, R: Send>(
    work: impl Iterator<Item = T> + Send,
    workers: usize,
    run: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    if workers == 1 || work.size_hint().1.is_some_and(|n| n < 2) {
        return work.map(run).collect();
    }
    let work = Mutex::new(work.enumerate());
    let hand = || {
        let mut done = Vec::new();
        loop {
            // The lock is held to take something, not to work on it.
            let next = work.lock().ok().and_then(|mut w| w.next());
            let Some((i, item)) = next else { break done };
            done.push((i, run(item)));
        }
    };
    let mut done = std::thread::scope(|scope| {
        let hands: Vec<_> = (1..workers).map(|_| scope.spawn(hand)).collect();
        let mut done = hand();
        for h in hands {
            done.extend(h.join().unwrap_or_default());
        }
        done
    });
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// Some shapes, one after the other, ready to be painted.
struct Sheaf {
    pool: Pool,
    ready: Vec<Ready>,
}

struct Ready {
    outlines: Range<usize>,
    ink: raster::Ink,
    /// The rows it covers, in fine units.
    top: f32,
    bottom: f32,
}

impl Sheaf {
    fn new(shapes: &[Shape], view: &View, fit: &Fit) -> Self {
        let mut pool = Pool::default();
        let mut ready = Vec::with_capacity(shapes.len());
        for shape in shapes {
            // A line thinner than a pixel is drawn as wide as one, but fainter.
            let width = shape.line.map(|w| (w * fit.scale, (w * view.scale).min(1.0)));
            // Such threads darken where they cross, so each is painted by itself.
            let thin = width.is_some_and(|w| w.1 < 1.0);
            let ink = ink(shape, view, width.map_or(1.0, |w| w.1));
            for part in shape.contours.chunks(if thin { 1 } else { shape.contours.len().max(1) }) {
                let from = pool.outlines.len();
                for contour in part {
                    match width {
                        Some((width, _)) => pool.stroke(contour, width.max(FINE), fit),
                        None => pool.fill(contour, fit),
                    }
                }
                let outlines = from..pool.outlines.len();
                let rows = pool.outlines[outlines.clone()].iter().map(|o| (o.top, o.bottom));
                if let Some((top, bottom)) = rows.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) {
                    ready.push(Ready { outlines, ink: ink.clone(), top, bottom });
                }
            }
        }
        Self { pool, ready }
    }
}

fn ink(shape: &Shape, view: &View, share: f32) -> raster::Ink {
    let erases = view.paper.is_none() && shape.ink == Ink::Paper;
    let colour = shape.ink.on(view.paper.unwrap_or([0; 3])).map(|c| f32::from(c) / 255.0);
    let alpha = shape.opacity.clamp(0.0, 1.0) * share;
    let Some(Fade { from, to, rest }) = shape.fade else {
        return raster::Ink::flat(colour, alpha, erases);
    };
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let square = (dx * dx + dy * dy).max(1e-6);
    // From pixels back to the plane, then along the way of the fade.
    let (x, y) = (dx / square / view.scale, dy / square / view.scale);
    let start = ((view.origin.x - from.x) * dx + (view.origin.y - from.y) * dy) / square;
    let slope = Slope { start: alpha, end: alpha * rest.clamp(0.0, 1.0), at: [x, y, start] };
    raster::Ink::Fading { colour, erases, slope }
}

/// Nothing but transparency.
pub fn blank([width, height]: [u32; 2]) -> Pixmap {
    // It fails only for no size, or for one that no screen has.
    Pixmap::new(width, height).unwrap_or_else(|| Pixmap::new(1, 1).expect("a pixel"))
}
