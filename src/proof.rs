//! Encodes in the background and shows what came out.
//!
//! A proof is made of the encoded file itself, decoded again. Its flaws and its
//! weight are therefore the real ones, and saving writes those very bytes.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{ColorImage, Context};
use image::{AnimationDecoder, Frame, RgbaImage, imageops};
use nigredo::Drawing;
use nigredo::export::{self, Error, Format, Motion, Options};
use nigredo::geometry::Bounds;

pub struct Proof {
    pub options: Options,
    pub result: Result<Shown, String>,
}

pub struct Shown {
    pub bytes: Vec<u8>,
    /// Every pixel, for a picture that does not move.
    pub full: Option<RgbaImage>,
    /// Reduced to fit a screen, each with the milliseconds it stays.
    pub frames: Vec<(ColorImage, u32)>,
}

struct Job {
    id: u64,
    source: Bounds,
    options: Options,
}

pub struct Prover {
    jobs: Sender<Job>,
    proofs: Receiver<Proof>,
    /// The first picture of a film, to look at while the rest is made.
    drafts: Receiver<ColorImage>,
    /// The only job still worth doing.
    wanted: Arc<AtomicU64>,
    progress: Arc<AtomicU32>,
}

impl Prover {
    pub fn new(ctx: Context, drawing: Arc<Drawing>) -> Self {
        let (jobs, todo) = channel::<Job>();
        let (done, proofs) = channel();
        let (sketch, drafts) = channel();
        let wanted = Arc::new(AtomicU64::new(0));
        let progress = Arc::new(AtomicU32::new(0));
        let (current, told) = (wanted.clone(), progress.clone());
        // Ends when the prover is dropped, which closes the channel.
        std::thread::spawn(move || {
            while let Ok(job) = todo.recv() {
                if current.load(Ordering::Relaxed) != job.id {
                    continue;
                }
                if job.options.motion() != Motion::Still
                    && let Ok(first) = first_frame(&drawing, &job)
                    && sketch.send(first).is_ok()
                {
                    ctx.request_repaint();
                }
                let result = prove(&drawing, &job, &mut |part| {
                    told.store(part.to_bits(), Ordering::Relaxed);
                    ctx.request_repaint();
                    current.load(Ordering::Relaxed) == job.id
                });
                let result = match result {
                    Ok(shown) => Ok(shown),
                    Err(Error::Stopped) => continue,
                    Err(Error::Failed(why)) => Err(why),
                };
                if done.send(Proof { options: job.options, result }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { jobs, proofs, drafts, wanted, progress }
    }

    /// Drops what was being done and starts on this.
    pub fn ask(&self, source: Bounds, options: Options) {
        let id = self.wanted.fetch_add(1, Ordering::Relaxed) + 1;
        self.progress.store(0, Ordering::Relaxed);
        // Fails only if the worker is gone, and then no proof ever comes.
        let _ = self.jobs.send(Job { id, source, options });
    }

    pub fn latest(&self) -> Option<Proof> {
        self.proofs.try_iter().last()
    }

    pub fn draft(&self) -> Option<ColorImage> {
        self.drafts.try_iter().last()
    }

    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
}

impl Drop for Prover {
    fn drop(&mut self) {
        // Stops a long film when the export screen is closed.
        self.wanted.fetch_add(1, Ordering::Relaxed);
    }
}

/// The longest side of a reduced picture.
const STILL_SIDE: u32 = 1800;
const MOVING_SIDE: u32 = 900;

fn prove(drawing: &Drawing, job: &Job, go_on: &mut dyn FnMut(f32) -> bool) -> Result<Shown, Error> {
    let o = &job.options;
    let bytes = export::encode(drawing, job.source, o, go_on)?;
    if o.motion() != Motion::Still {
        let frames = if o.format.is_video() {
            video(&bytes, o)?
        } else {
            film(&bytes, o).map_err(failed)?
        };
        return Ok(Shown { bytes, full: None, frames });
    }
    let full = if o.format.is_vector() {
        // Outlines have no pixels of their own: these are drawn for the screen.
        let shrink = (STILL_SIDE as f32 / o.width.max(o.height) as f32).min(1.0);
        let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
        let picture = Options {
            format: Format::Png,
            width: side(o.width),
            height: side(o.height),
            indexed: false,
            ..o.clone()
        };
        let png = export::encode(drawing, job.source, &picture, go_on)?;
        decode(&png, Format::Png).map_err(failed)?
    } else {
        decode(&bytes, o.format).map_err(failed)?
    };
    let frames = vec![(reduce(&full, STILL_SIDE), 0)];
    Ok(Shown { bytes, full: Some(full), frames })
}

fn first_frame(drawing: &Drawing, job: &Job) -> Result<ColorImage, Error> {
    let o = &job.options;
    let shrink = (MOVING_SIDE as f32 / o.width.max(o.height) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
    let picture = Options {
        format: Format::Png,
        motion: Motion::Still,
        width: side(o.width),
        height: side(o.height),
        indexed: false,
        transparent: o.is_transparent(),
        ..o.clone()
    };
    // The film begins at 0, wherever the drawing was paused.
    let first = o.motion().clock(0);
    let drawing = Drawing {
        clock: first.unwrap_or(drawing.clock),
        plays: drawing.plays || first.is_some(),
        ..drawing.clone()
    };
    let png = export::encode(&drawing, job.source, &picture, &mut |_| true)?;
    decode(&png, Format::Png).map(|p| on_screen(&p)).map_err(failed)
}

fn failed(e: image::ImageError) -> Error {
    Error::Failed(e.to_string())
}

fn decode(bytes: &[u8], format: Format) -> image::ImageResult<RgbaImage> {
    let format = match format {
        Format::Jpeg => image::ImageFormat::Jpeg,
        Format::WebP => image::ImageFormat::WebP,
        Format::Tiff => image::ImageFormat::Tiff,
        Format::Gif => image::ImageFormat::Gif,
        Format::Png | Format::Mp4 | Format::Mov | Format::Svg | Format::Pdf => {
            image::ImageFormat::Png
        }
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    // The default limit is lower than the largest picture we make.
    reader.no_limits();
    Ok(reader.decode()?.into_rgba8())
}

/// The longest side of the frames of a film: they all are in memory together, so
/// a long film is seen smaller.
fn moving_side(o: &Options) -> u32 {
    let (w, h) = (o.width.max(1) as f32, o.height.max(1) as f32);
    let across = w.max(h) / w.min(h);
    let pixels = 60_000_000.0 / o.motion().frames() as f32;
    ((pixels * across).sqrt() as u32).clamp(200, MOVING_SIDE)
}

fn video(bytes: &[u8], o: &Options) -> Result<Vec<(ColorImage, u32)>, Error> {
    let motion = o.motion();
    let shrink = (moving_side(o) as f32 / o.width.max(o.height) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * shrink) as u32).max(2);
    let size = (side(o.width), side(o.height));
    let delay = 1000 / motion.rate();
    // One round is enough, and a held frame is stored as many.
    let ms: u32 = (0..motion.frames()).map(|f| motion.delay(f)).sum();
    let frames = export::film_frames(bytes, o.format, size, ms.div_ceil(delay.max(1)))?;
    let picture = |rgba| RgbaImage::from_raw(size.0, size.1, rgba);
    Ok(frames.into_iter().filter_map(picture).map(|p| (on_screen(&p), delay)).collect())
}

fn film(bytes: &[u8], o: &Options) -> image::ImageResult<Vec<(ColorImage, u32)>> {
    let source = Cursor::new(bytes);
    let side = moving_side(o);
    let frames = match o.format {
        Format::Gif => image::codecs::gif::GifDecoder::new(source)?.into_frames(),
        Format::WebP => image::codecs::webp::WebPDecoder::new(source)?.into_frames(),
        _ => image::codecs::png::PngDecoder::new(source)?.apng()?.into_frames(),
    };
    // Reduced one at a time: a whole film at full size would not fit in memory.
    frames
        .map(|frame| {
            let frame: Frame = frame?;
            let (n, d) = frame.delay().numer_denom_ms();
            Ok((reduce(frame.buffer(), side), n / d.max(1)))
        })
        .collect()
}

fn reduce(picture: &RgbaImage, side: u32) -> ColorImage {
    let (w, h) = picture.dimensions();
    if w.max(h) <= side {
        return on_screen(picture);
    }
    let shrink = side as f32 / w.max(h) as f32;
    let part = |v: u32| ((v as f32 * shrink).round() as u32).max(1);
    on_screen(&imageops::thumbnail(picture, part(w), part(h)))
}

pub fn on_screen(picture: &RgbaImage) -> ColorImage {
    let size = [picture.width() as usize, picture.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, picture.as_raw())
}
