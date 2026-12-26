//! Loops that are drawn before they are played.
//!
//! What moves takes too long to draw to be drawn on time, in front of people. Each
//! pad is therefore drawn once in the background, over its whole loop: first a few
//! frames of each, for all of them to start at once, then those between. What is
//! left to do on stage is to unpack them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::ColorImage;
use nigredo::film::Stage;
use nigredo::render::View;
use nigredo::{Clock, Drawing};
use tiny_skia::Pixmap;

/// Frames in a second of a loop.
const RATE: f32 = 30.0;
/// The frames come in this order: one in eight, one in four...
const STRIDES: [usize; 4] = [8, 4, 2, 1];
/// Beyond this many bytes for all the loops, no more frames are put between those
/// that there are.
const ROOM: usize = 2_000_000_000;
/// The size of the small pictures on the pads.
const THUMB: usize = 208;

/// A loop, drawn or being drawn.
pub struct Take {
    pub drawing: Arc<Drawing>,
    pub view: View,
    pub size: [u32; 2],
    frames: Vec<OnceLock<Frame>>,
    done: AtomicUsize,
    bytes: AtomicUsize,
    /// It is on stage, or about to be.
    pub on: AtomicBool,
}

pub struct Frame {
    /// The part of the picture that has ink: left, top, width and height.
    pub area: [u32; 4],
    data: Vec<u8>,
    pub thumb: Option<Arc<ColorImage>>,
}

impl Take {
    pub fn new(drawing: Drawing, view: View, size: [u32; 2]) -> Arc<Self> {
        let moves = drawing.moves();
        let count = if moves { (drawing.clock.length * RATE).round().max(1.0) as usize } else { 1 };
        Arc::new(Self {
            drawing: Arc::new(drawing),
            view,
            size,
            frames: (0..count).map(|_| OnceLock::new()).collect(),
            done: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
            on: AtomicBool::new(false),
        })
    }

    /// How much of it is drawn, from 0 to 1.
    pub fn share(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / self.frames.len() as f32
    }

    /// The frame for a moment of the loop, from 0 to 1, or the last one before it
    /// that is there.
    pub fn at(&self, share: f64) -> Option<usize> {
        let count = self.frames.len();
        let wanted = ((share.rem_euclid(1.0) * count as f64) as usize).min(count - 1);
        (0..count).map(|back| (wanted + count - back) % count).find(|i| self.get(*i).is_some())
    }

    pub fn get(&self, i: usize) -> Option<&Frame> {
        self.frames.get(i)?.get()
    }

    /// The next frame to draw, and in which turn it comes.
    fn missing(&self) -> Option<(usize, usize)> {
        STRIDES.iter().enumerate().find_map(|(turn, stride)| {
            let mut all = (0..self.frames.len()).step_by(*stride);
            all.find(|i| self.get(*i).is_none()).map(|i| (turn, i))
        })
    }

    fn draw(&self, stage: &Stage, i: usize) {
        let length = self.drawing.clock.length;
        let now = length * i as f32 / self.frames.len() as f32;
        let picture = stage.frame(Clock { now, length }, None);
        let (area, ink) = crop(&picture);
        let data = lz4_flex::compress_prepend_size(&ink);
        // One in four is enough for a pad.
        let thumb = i.is_multiple_of(4).then(|| Arc::new(small(&picture)));
        let small = thumb.as_ref().map_or(0, |t| t.pixels().len() * 4);
        self.bytes.fetch_add(data.len() + small, Ordering::Relaxed);
        if self.frames[i].set(Frame { area, data, thumb }).is_ok() {
            self.done.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The part of a picture that has ink, with a border of one empty pixel.
fn crop(p: &Pixmap) -> ([u32; 4], Vec<u8>) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let rows = p.data().chunks_exact(w * 4);
    let inked = |row: &[u8]| {
        let row = row.as_chunks::<4>().0;
        let first = row.iter().position(|p| p[3] != 0)?;
        Some((first, row.iter().rposition(|p| p[3] != 0)?))
    };
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
    for (y, row) in rows.enumerate() {
        if let Some((a, b)) = inked(row) {
            (x0, x1, y0, y1) = (x0.min(a), x1.max(b + 1), y0.min(y), y + 1);
        }
    }
    if x0 >= x1 {
        return ([0; 4], Vec::new());
    }
    (x0, y0) = (x0.saturating_sub(1), y0.saturating_sub(1));
    (x1, y1) = ((x1 + 1).min(w), (y1 + 1).min(h));
    let rows = p.data().chunks_exact(w * 4).skip(y0).take(y1 - y0);
    let ink = rows.flat_map(|row| &row[x0 * 4..x1 * 4]).copied().collect();
    ([x0, y0, x1 - x0, y1 - y0].map(|v| v as u32), ink)
}

fn small(p: &Pixmap) -> ColorImage {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let by = (w.max(h) as f32 / THUMB as f32).max(1.0);
    let size = [w, h].map(|v| ((v as f32 / by) as usize).max(1));
    let mut out = Vec::with_capacity(size[0] * size[1] * 4);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let mut sum = [0_u32; 4];
            for k in 0..9 {
                let at = |v: usize, k: usize, max: usize| {
                    (((v as f32 + (k as f32 + 0.5) / 3.0) * by) as usize).min(max - 1)
                };
                let i = (at(y, k / 3, h) * w + at(x, k % 3, w)) * 4;
                (0..4).for_each(|c| sum[c] += u32::from(p.data()[i + c]));
            }
            out.extend(sum.map(|v| (v / 9) as u8));
        }
    }
    ColorImage::from_rgba_premultiplied(size, &out)
}

#[derive(Default)]
struct Plan {
    takes: Vec<Arc<Take>>,
    ends: bool,
}

/// Draws the loops, one frame after the other.
pub struct Baker {
    plan: Arc<(Mutex<Plan>, Condvar)>,
}

/// The one that needs a frame the most: what is on stage comes first in each turn.
fn next(takes: &[Arc<Take>]) -> Option<(Arc<Take>, usize)> {
    let bytes: usize = takes.iter().map(|t| t.bytes.load(Ordering::Relaxed)).sum();
    let open = takes.iter().filter_map(|t| t.missing().map(|(turn, i)| (t, turn, i)));
    let open = open.filter(|(_, turn, _)| *turn == 0 || bytes < ROOM);
    let first = open.min_by_key(|(t, turn, _)| (*turn, !t.on.load(Ordering::Relaxed)))?;
    Some((first.0.clone(), first.2))
}

impl Baker {
    pub fn new() -> Self {
        let plan = Arc::new((Mutex::new(Plan::default()), Condvar::new()));
        let shared = plan.clone();
        std::thread::spawn(move || {
            let mut stages: HashMap<*const Take, (Arc<Take>, Option<Stage>)> = HashMap::new();
            let (lock, wake) = &*shared;
            loop {
                let mut plan = lock.lock().unwrap_or_else(PoisonError::into_inner);
                let (take, i) = loop {
                    if plan.ends {
                        return;
                    }
                    stages.retain(|p, _| {
                        plan.takes.iter().any(|t| Arc::as_ptr(t) == *p && t.missing().is_some())
                    });
                    match next(&plan.takes) {
                        Some(found) => break found,
                        None => plan = wake.wait(plan).unwrap_or_else(PoisonError::into_inner),
                    }
                };
                drop(plan);
                let start = Instant::now();
                let (_, stage) = stages.entry(Arc::as_ptr(&take)).or_insert_with(|| {
                    let [w, h] = take.size;
                    let stage = Stage::new(take.drawing.clone(), take.view, w, h, false);
                    (take.clone(), stage)
                });
                // Only a picture without a size has no stage.
                let Some(stage) = stage else { return };
                take.draw(stage, i);
                // The show itself comes before what it may need later.
                std::thread::sleep((start.elapsed() / 6).min(Duration::from_millis(20)));
            }
        });
        Self { plan }
    }

    /// The loops that are wanted. The others are dropped.
    pub fn want(&self, takes: Vec<Arc<Take>>) {
        let (lock, wake) = &*self.plan;
        lock.lock().unwrap_or_else(PoisonError::into_inner).takes = takes;
        wake.notify_all();
    }
}

impl Drop for Baker {
    fn drop(&mut self) {
        let (lock, wake) = &*self.plan;
        lock.lock().unwrap_or_else(PoisonError::into_inner).ends = true;
        wake.notify_all();
    }
}

/// A picture ready for the graphics card.
pub struct Ready<K> {
    pub key: K,
    pub area: [u32; 4],
    pub pixels: Vec<u8>,
}

type Job<K> = (K, Arc<Take>, usize);

/// Unpacks frames, several at a time.
pub struct Unpacker<K> {
    jobs: Sender<Job<K>>,
    pub done: Receiver<Ready<K>>,
}

impl<K: Send + 'static> Unpacker<K> {
    pub fn new() -> Self {
        let (jobs, todo) = channel::<Job<K>>();
        let (ready, done) = channel();
        let todo = Arc::new(Mutex::new(todo));
        let hands = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 4);
        for _ in 0..hands {
            let (todo, ready) = (todo.clone(), ready.clone());
            std::thread::spawn(move || {
                loop {
                    let job = todo.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok((key, take, i)) = job else { return };
                    let Some(frame) = take.get(i) else { continue };
                    let pixels = lz4_flex::decompress_size_prepended(&frame.data);
                    let pixels = pixels.unwrap_or_default();
                    if ready.send(Ready { key, area: frame.area, pixels }).is_err() {
                        return;
                    }
                }
            });
        }
        Self { jobs, done }
    }

    pub fn ask(&self, key: K, take: &Arc<Take>, i: usize) {
        // It only fails when the program ends.
        let _ = self.jobs.send((key, take.clone(), i));
    }
}

type Page<K> = (K, Arc<Drawing>, View, [u32; 2], Clock);

/// Draws what the hand has just made, until it is in its loop.
pub struct Sketcher<K> {
    jobs: Sender<Page<K>>,
    pub done: Receiver<Ready<K>>,
}

impl<K: Send + 'static> Sketcher<K> {
    pub fn new() -> Self {
        let (jobs, todo) = channel::<Page<K>>();
        let (ready, done) = channel();
        std::thread::spawn(move || {
            while let Ok((key, drawing, view, [w, h], clock)) = todo.recv() {
                let stage = Stage::new(drawing, view, w, h, false);
                let Some(stage) = stage else { return };
                let (area, pixels) = crop(&stage.frame(clock, None));
                if ready.send(Ready { key, area, pixels }).is_err() {
                    return;
                }
            }
        });
        Self { jobs, done }
    }

    pub fn ask(&self, key: K, drawing: Arc<Drawing>, view: View, size: [u32; 2], clock: Clock) {
        // It only fails when the program ends.
        let _ = self.jobs.send((key, drawing, view, size, clock));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nigredo::geometry::pt;
    use nigredo::{Mark, Sample, Settings, Tool};

    fn take(moves: bool) -> Arc<Take> {
        let mut d = Drawing::with_seed(5);
        let samples = (0..30).map(|i| Sample {
            at: pt(60.0 + i as f32, 40.0 + (i as f32 * 0.5).sin() * 9.0),
            time: i as f32 * 0.02,
            pressure: None,
            sound: 0.0,
        });
        let settings = Settings { tool: Tool::Ink, size: 9.0, ..Settings::default() };
        let samples = samples.collect();
        d.draw(Mark {
            settings,
            patch: None,
            samples,
            centre: pt(80.0, 60.0),
            again: None,
            place: None,
            twin: None,
        });
        if moves {
            d.layers[0].effects = vec![nigredo::Effect::new(nigredo::Filter::Glitch)];
        }
        d.clock.length = 1.0;
        Take::new(d, View { origin: pt(0.0, 0.0), scale: 1.0, paper: None }, [160, 120])
    }

    #[test]
    fn a_loop_comes_coarse_then_whole() {
        let t = take(true);
        assert_eq!((t.frames.len(), t.at(0.5)), (30, None));
        let stage = Stage::new(t.drawing.clone(), t.view, 160, 120, false).unwrap();
        for expected in [0, 8, 16, 24, 4] {
            let (_, i) = t.missing().unwrap();
            assert_eq!(i, expected);
            t.draw(&stage, i);
        }
        assert_eq!(
            (t.at(0.5), t.at(0.2), t.at(0.99), t.at(1.02)),
            (Some(8), Some(4), Some(24), Some(0))
        );
        while let Some((_, i)) = t.missing() {
            t.draw(&stage, i);
        }
        assert_eq!((t.share(), t.at(0.5)), (1.0, Some(15)));
    }

    #[test]
    fn what_is_on_stage_comes_first_and_all_begin_before_one_is_whole() {
        let (a, b) = (take(true), take(true));
        b.on.store(true, Ordering::Relaxed);
        let all = [a.clone(), b.clone()];
        let stage = Stage::new(a.drawing.clone(), a.view, 160, 120, false).unwrap();
        let mut order = Vec::new();
        for _ in 0..9 {
            let (t, i) = next(&all).unwrap();
            order.push(Arc::ptr_eq(&t, &b));
            t.draw(&stage, i);
        }
        assert_eq!(order, [true, true, true, true, false, false, false, false, true]);
    }

    #[test]
    fn unpacked_frames_are_the_drawn_ones() {
        let t = take(false);
        assert_eq!(t.frames.len(), 1, "what is still has one frame");
        let stage = Stage::new(t.drawing.clone(), t.view, 160, 120, false).unwrap();
        t.draw(&stage, 0);
        let hands = Unpacker::new();
        hands.ask(7, &t, 0);
        let ready = hands.done.recv().unwrap();
        let [x, y, w, h] = ready.area.map(|v| v as usize);
        assert!(ready.key == 7 && w < 100 && h < 80);
        let whole = stage.frame(Clock { now: 0.0, length: 1.0 }, None);
        for (j, row) in ready.pixels.chunks_exact(w * 4).enumerate() {
            let from = ((y + j) * 160 + x) * 4;
            assert_eq!(row, &whole.data()[from..from + w * 4]);
        }
        let ink = |data: &[u8]| data.iter().skip(3).step_by(4).filter(|a| **a > 0).count();
        assert_eq!(ink(&ready.pixels), ink(whole.data()));
    }
}
