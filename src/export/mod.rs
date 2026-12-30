//! Turns a drawing into a file: how it is framed, whether it moves, and how it
//! is encoded.

mod encode;
mod motion;
mod palette;
mod vector;
pub(crate) mod video;

use std::path::{Path, PathBuf};

pub use encode::Compression;
pub use motion::Motion;
pub use video::{HOW_TO_GET_IT, ffmpeg, frames as film_frames, read_sound};

use crate::drawing::{Clock, Drawing};
use crate::geometry::{Bounds, pt};
use crate::render::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    WebP,
    Tiff,
    Gif,
    /// H.264, for everywhere.
    Mp4,
    /// ProRes, for editing.
    Mov,
    Svg,
    Pdf,
}

impl Format {
    pub const ALL: [Self; 9] = [
        Self::Png,
        Self::Jpeg,
        Self::WebP,
        Self::Tiff,
        Self::Gif,
        Self::Mp4,
        Self::Mov,
        Self::Svg,
        Self::Pdf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Tiff => "TIFF",
            Self::Gif => "GIF",
            Self::Mp4 => "MP4",
            Self::Mov => "MOV",
            Self::Svg => "SVG",
            Self::Pdf => "PDF",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Tiff => "tif",
            Self::Gif => "gif",
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Svg => "svg",
            Self::Pdf => "pdf",
        }
    }

    pub fn is_vector(self) -> bool {
        matches!(self, Self::Svg | Self::Pdf)
    }

    pub fn can_move(self) -> bool {
        matches!(self, Self::Png | Self::WebP | Self::Gif) || self.is_video()
    }

    pub fn is_video(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov)
    }

    pub fn can_be_transparent(self) -> bool {
        !matches!(self, Self::Jpeg | Self::Mp4)
    }
}

/// What the picture is taken of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// The sheet, as it was on screen.
    Sheet,
    /// Only what is drawn, even past the edges of the sheet.
    Drawing,
}

/// What to do when the picture has other proportions than the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Show all of it, with more paper around.
    Whole,
    /// Leave no margin, and cut what exceeds.
    Fill,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    /// Pixels per inch: sets the printed size.
    pub density: u32,
    pub area: Area,
    pub fit: Fit,
    pub transparent: bool,
    /// For JPEG, MP4 and lossy WebP, `1..=100`.
    pub quality: u8,
    /// For WebP.
    pub lossless: bool,
    /// For JPEG: appears coarse first, then sharpens while loading.
    pub progressive: bool,
    /// For GIF, and for PNG when `indexed`: `2..=256`.
    pub colours: u16,
    /// For PNG: a palette instead of full colour.
    pub indexed: bool,
    /// Trades flat areas for smoother shades when colours are few.
    pub dither: bool,
    /// For TIFF.
    pub compression: Compression,
    pub motion: Motion,
    /// Whether a video has the music of the drawing.
    pub sound: bool,
    /// How many times a video plays its film.
    pub times: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            format: Format::Png,
            width: 1200,
            height: 800,
            density: 144,
            area: Area::Sheet,
            fit: Fit::Whole,
            transparent: false,
            quality: 88,
            lossless: false,
            progressive: true,
            colours: 256,
            indexed: false,
            dither: true,
            compression: Compression::Lzw,
            motion: Motion::Still,
            sound: true,
            times: 1,
        }
    }
}

impl Options {
    /// The motion that the format can really show.
    pub fn motion(&self) -> Motion {
        match self.motion {
            // A video of a still is a very short one.
            Motion::Still if self.format.is_video() => Motion::Loop { seconds: 1.0, rate: 30 },
            motion if self.format.can_move() => motion,
            _ => Motion::Still,
        }
    }

    pub fn is_transparent(&self) -> bool {
        self.transparent && self.format.can_be_transparent()
    }
}

/// The largest picture accepted, in pixels. A1 at 300 pixels per inch fits.
pub const MOST_PIXELS: u64 = 100_000_000;
/// The longest side accepted. JPEG and GIF stop at 65535, WebP at 16383.
pub const LONGEST_SIDE: u32 = 16_383;

#[derive(Debug)]
pub enum Error {
    /// The caller asked to stop.
    Stopped,
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("stopped"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl Error {
    fn from(e: impl std::fmt::Display) -> Self {
        Self::Failed(e.to_string())
    }
}

/// The part of the plane that the area covers, for a sheet of that size.
pub fn area(drawing: &Drawing, sheet: (f32, f32), area: Area) -> Bounds {
    let whole = Bounds { x0: 0.0, y0: 0.0, x1: sheet.0.max(1.0), y1: sheet.1.max(1.0) };
    match area {
        Area::Sheet => whole,
        Area::Drawing => moments(drawing)
            .iter()
            .flat_map(|d| d.shapes().filter_map(|s| s.bounds()).collect::<Vec<_>>())
            .reduce(Bounds::union)
            // A little air, or the ink would touch the edge.
            .map_or(whole, |b| b.grow(8.0)),
    }
}

/// The drawing at a few moments, if it moves: a frame has to hold them all.
fn moments(drawing: &Drawing) -> Vec<Drawing> {
    if !drawing.moves() {
        return vec![drawing.clone()];
    }
    let Clock { length, .. } = drawing.clock;
    let at = |i: u8| Clock { now: length * f32::from(i) / 12.0, length };
    (0..12).map(|i| Drawing { clock: at(i), plays: true, ..drawing.clone() }).collect()
}

/// How to look at `source` so that it fits the picture.
fn view(drawing: &Drawing, source: Bounds, o: &Options) -> View {
    let (w, h) = (source.x1 - source.x0, source.y1 - source.y0);
    let (across, down) = (o.width as f32 / w, o.height as f32 / h);
    let scale = match o.fit {
        Fit::Whole => across.min(down),
        Fit::Fill => across.max(down),
    };
    let origin = pt(
        source.x0 + (w - o.width as f32 / scale) / 2.0,
        source.y0 + (h - o.height as f32 / scale) / 2.0,
    );
    View { origin, scale, paper: (!o.is_transparent()).then_some(drawing.paper) }
}

/// Encodes the drawing. `source` comes from [`area`]. `go_on` is told how far
/// the work is, from 0 to 1, and stops it by returning `false`.
pub fn encode(
    drawing: &Drawing,
    source: Bounds,
    o: &Options,
    go_on: &mut dyn FnMut(f32) -> bool,
) -> Result<Vec<u8>, Error> {
    let pixels = u64::from(o.width) * u64::from(o.height);
    if pixels == 0 || pixels > MOST_PIXELS || o.width.max(o.height) > LONGEST_SIDE {
        return Err(Error::Failed(format!("{} × {} is too large", o.width, o.height)));
    }
    // Videos keep colour for blocks of two pixels, so both sides are even.
    let even = Options { width: o.width & !1, height: o.height & !1, ..o.clone() };
    let o = if o.format.is_video() { &even } else { o };
    if o.width * o.height == 0 {
        return Err(Error::Failed("a video needs at least two pixels".into()));
    }
    let view = view(drawing, source, o);
    match o.format {
        Format::Svg => Ok(vector::svg(drawing, &view, o).into_bytes()),
        Format::Pdf => vector::pdf(drawing, &view, o),
        _ => encode::raster(drawing, &view, o, go_on),
    }
}

/// A path in `dir` that no file has yet.
pub fn free_path(dir: &Path, name: &str, format: Format) -> PathBuf {
    let at = |stem: &str| dir.join(format!("{stem}.{}", format.extension()));
    let first = at(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| at(&format!("{name}-{n}")))
        .find(|p| !p.exists())
        .expect("an unbounded range always has a free name")
}
