//! Pictures and videos of others, laid on the sheet like marks.
//!
//! Common pictures are read by the program itself. Videos, and what is less common,
//! are read by ffmpeg, and on a Mac by the system too.

use std::collections::VecDeque;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageReader};
use tiny_skia::Pixmap;

use crate::export::video::{Running, Scratch, tool};
use crate::packed::Packed;

/// The endings of the pictures that are offered. Others are tried too.
pub const PICTURES: [&str; 40] = [
    "png", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "tif", "tiff", "bmp", "ico", "tga", "qoi",
    "hdr", "exr", "dds", "ff", "pbm", "pgm", "ppm", "pam", "pnm", "svg", "svgz", "apng", "avif",
    "heic", "heif", "jxl", "jp2", "j2k", "psd", "pcx", "xbm", "xpm", "dng", "cr2", "nef", "arw",
    "raf",
];
pub const VIDEOS: [&str; 27] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "mpg", "mpeg", "m2v", "ts", "mts", "m2ts", "wmv",
    "asf", "flv", "f4v", "ogv", "3gp", "3g2", "mxf", "vob", "dv", "rm", "rmvb", "divx", "y4m",
    "mjpeg",
];
/// What belongs to the music.
pub const SOUNDS: [&str; 13] =
    ["wav", "aif", "aiff", "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wma", "caf", "alac"];

/// The longest side of a picture, in pixels.
const LARGE: u32 = 4096;
/// Frames in a second of a video, at most.
const RATE: f32 = 30.0;
/// The longest that a video can be, in seconds. What comes after is left out.
pub const LONGEST: f32 = 300.0;
/// Pictures up to this many bytes are kept in the file of the drawing.
const KEPT: usize = 24_000_000;
/// How many frames stay open.
const OPEN: usize = 6;

/// How large the frames of a video are kept, by how long it lasts.
fn side_for(seconds: f32) -> u32 {
    match seconds {
        s if s <= 25.0 => 1920,
        s if s <= 75.0 => 1280,
        _ => 960,
    }
}

/// A picture, or a video.
pub struct Media {
    pub name: String,
    pub path: Option<PathBuf>,
    /// The file itself, when it is kept with the drawing.
    bytes: Option<Arc<Vec<u8>>>,
    /// The same as text, as it is written.
    text: OnceLock<String>,
    /// Width and height, in its own pixels.
    pub size: (u32, u32),
    /// How long it lasts, or 0 for a picture that stands still.
    pub seconds: f32,
    state: RwLock<State>,
}

enum State {
    /// Nobody has asked for it yet.
    Waits,
    Still(Arc<Levels>),
    Film(Film),
    Failed(String),
}

struct Film {
    frames: Vec<Packed>,
    /// When each of them begins, in seconds.
    starts: Vec<f32>,
    seconds: f32,
    open: Mutex<VecDeque<(usize, Arc<Levels>)>>,
}

/// The same picture smaller and smaller, to draw it small without a shimmer.
pub struct Levels(Vec<OnceLock<Pixmap>>);

impl Levels {
    fn new(picture: Pixmap) -> Self {
        let long = picture.width().max(picture.height());
        let count = (1..12).take_while(|k| long >> k >= 16).count() + 1;
        let mut all: Vec<OnceLock<Pixmap>> = Vec::new();
        all.resize_with(count, OnceLock::new);
        let _ = all[0].set(picture);
        Self(all)
    }

    pub fn whole(&self) -> &Pixmap {
        self.level(0)
    }

    /// The smallest that is not smaller than what is drawn, `scale` being the pixels
    /// drawn for one of the whole picture.
    pub fn for_scale(&self, scale: f32) -> &Pixmap {
        let k = (1.0 / scale.max(1e-4)).log2().floor().max(0.0) as usize;
        self.level(k.min(self.0.len() - 1))
    }

    fn level(&self, k: usize) -> &Pixmap {
        self.0[k].get_or_init(|| halved(self.level(k - 1)))
    }
}

fn halved(p: &Pixmap) -> Pixmap {
    let (w, h) = (p.width().div_ceil(2), p.height().div_ceil(2));
    let mut out = crate::render::blank([w, h]);
    let (from, wide, high) = (p.pixels(), p.width() as usize, p.height() as usize);
    for (i, to) in out.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % w as usize * 2, i / w as usize * 2);
        let mut sum = [0_u32; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let c = from[(y + dy).min(high - 1) * wide + (x + dx).min(wide - 1)];
            for (s, v) in sum.iter_mut().zip([c.red(), c.green(), c.blue(), c.alpha()]) {
                *s += u32::from(v);
            }
        }
        let [r, g, b, a] = sum.map(|v| ((v + 2) / 4) as u8);
        // Means of colours that are not more than their opacity are not either.
        *to = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a).unwrap_or(*to);
    }
    out
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Media({}, {:?}, {} s)", self.name, self.size, self.seconds)
    }
}

/// Told how far the reading is, from 0 to 1. It stops when this says no.
type Report<'a> = &'a mut dyn FnMut(f32) -> bool;

impl Media {
    /// Reads a file of any kind.
    pub fn read(path: &Path, report: Report) -> Result<Self, String> {
        let state = read(path, report)?;
        let (size, seconds) = match &state {
            State::Still(p) => ((p.whole().width(), p.whole().height()), 0.0),
            State::Film(f) => (f.frames.first().map_or((1, 1), |p| (p.width, p.height)), f.seconds),
            State::Waits | State::Failed(_) => return Err("it could not be read".into()),
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        // A video is too heavy for the file of the drawing.
        let short = std::fs::metadata(path).is_ok_and(|m| m.len() as usize <= KEPT);
        let kept = short && (seconds == 0.0 || !is(path, &VIDEOS));
        Ok(Self {
            name: name.unwrap_or_default(),
            path: Some(std::path::absolute(path).unwrap_or_else(|_| path.to_owned())),
            bytes: kept.then(|| std::fs::read(path).ok().map(Arc::new)).flatten(),
            text: OnceLock::new(),
            size,
            seconds,
            state: RwLock::new(state),
        })
    }

    /// One that a drawing refers to, not read yet.
    pub fn known(
        name: String,
        path: Option<PathBuf>,
        bytes: Option<Vec<u8>>,
        size: (u32, u32),
        seconds: f32,
    ) -> Self {
        Self {
            name,
            path,
            bytes: bytes.map(Arc::new),
            text: OnceLock::new(),
            size: (size.0.clamp(1, 100_000), size.1.clamp(1, 100_000)),
            seconds: if seconds.is_finite() { seconds.clamp(0.0, LONGEST) } else { 0.0 },
            state: RwLock::new(State::Waits),
        }
    }

    pub fn is_film(&self) -> bool {
        self.seconds > 0.0
    }

    /// The file as text, if it is kept with the drawing.
    pub fn text(&self) -> Option<&str> {
        use base64::Engine as _;
        let bytes = self.bytes.as_ref()?;
        Some(self.text.get_or_init(|| base64::engine::general_purpose::STANDARD.encode(&**bytes)))
    }

    /// Reads it if nobody has yet.
    pub fn load(&self, report: Report) -> Result<(), String> {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, State::Waits) {
            let known = self.path.as_deref().filter(|p| p.is_file());
            let read = match (&self.bytes, known) {
                (Some(bytes), _) => read_bytes(bytes, &self.name, report),
                (None, Some(path)) => read(path, report),
                (None, None) => Err(format!("{} is missing", self.name)),
            };
            *state = read.unwrap_or_else(State::Failed);
        }
        match &*state {
            State::Failed(why) => Err(why.clone()),
            _ => Ok(()),
        }
    }

    /// Whether it still has to be read, and takes time.
    pub fn waits(&self) -> bool {
        self.state.try_read().is_ok_and(|s| matches!(*s, State::Waits))
    }

    /// Whether its file was not found, or could not be read.
    pub fn failed(&self) -> bool {
        self.state.try_read().is_ok_and(|s| matches!(*s, State::Failed(_)))
    }

    /// Takes the place of one that was missing.
    pub fn becomes(&self, other: Self) {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        *state = other.state.into_inner().unwrap_or_else(PoisonError::into_inner);
    }

    /// Which frame is seen at a moment. A video that ends begins again.
    pub fn frame_at(&self, seconds: f32) -> usize {
        match self.state.try_read().as_deref() {
            Ok(State::Film(f)) if f.seconds > 0.0 => {
                let now = seconds.rem_euclid(f.seconds);
                f.starts.partition_point(|s| *s <= now + 1e-3).max(1) - 1
            }
            _ => 0,
        }
    }

    /// A frame of it. `None` while a video is being read, or when it is missing.
    pub fn picture(&self, frame: usize) -> Option<Arc<Levels>> {
        if !self.is_film() && self.waits() {
            // A picture is read when it is first seen. What fails is said by `load`.
            let _ = self.load(&mut |_| true);
        }
        match &*self.state.try_read().ok()? {
            State::Still(p) => Some(p.clone()),
            State::Film(f) => f.frame(frame),
            State::Waits | State::Failed(_) => None,
        }
    }
}

impl Film {
    fn new(frames: Vec<Packed>, starts: Vec<f32>, seconds: f32) -> Self {
        Self { frames, starts, seconds, open: Mutex::new(VecDeque::new()) }
    }

    fn frame(&self, i: usize) -> Option<Arc<Levels>> {
        let lock = || self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, p)) = lock().iter().find(|(k, _)| *k == i) {
            return Some(p.clone());
        }
        // Opened outside the lock: several frames are asked for at once.
        let packed = self.frames.get(i)?;
        let size = tiny_skia::IntSize::from_wh(packed.width, packed.height)?;
        let picture = Arc::new(Levels::new(Pixmap::from_vec(packed.open(), size)?));
        let mut open = lock();
        open.push_back((i, picture.clone()));
        if open.len() > OPEN {
            open.pop_front();
        }
        Some(picture)
    }
}

/// Whether the file has one of these endings.
pub fn is(path: &Path, endings: &[&str]) -> bool {
    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    end.is_some_and(|e| endings.contains(&e.as_str()))
}

fn read(path: &Path, report: Report) -> Result<State, String> {
    if !path.is_file() {
        return Err("there is no such file".into());
    }
    if is(path, &VIDEOS) {
        return by_ffmpeg(path, report);
    }
    let own = std::fs::metadata(path).is_ok_and(|m| m.len() < 1_000_000_000);
    if own
        && let Ok(bytes) = std::fs::read(path)
        && let Some(state) = by_itself(&bytes, path)
    {
        return Ok(state);
    }
    // What a phone or a camera writes is better known by the system. The first
    // tile of such a picture is all that some versions of ffmpeg see.
    if let Some(state) = by_system(path) {
        return Ok(state);
    }
    let heic = is(path, &["heic", "heif"]);
    match by_ffmpeg(path, report) {
        Ok(State::Still(p)) if heic && p.whole().width().max(p.whole().height()) <= 512 => {
            Err("this HEIC picture cannot be read here. Save it as a JPEG first".into())
        }
        other => other,
    }
}

/// The same for a file that was kept with the drawing.
fn read_bytes(bytes: &[u8], name: &str, report: Report) -> Result<State, String> {
    if let Some(state) = by_itself(bytes, Path::new(name)) {
        return Ok(state);
    }
    let end = Path::new(name).extension().map_or("bin".into(), |e| e.to_string_lossy());
    let scratch = Scratch::new(&end);
    std::fs::write(&scratch.0, bytes).map_err(|e| e.to_string())?;
    read(&scratch.0, report)
}

/// What the program knows without help.
fn by_itself(bytes: &[u8], path: &Path) -> Option<State> {
    let start = &bytes[..bytes.len().min(2048)];
    if is(path, &["svg", "svgz"]) || String::from_utf8_lossy(start).contains("<svg") {
        return svg(bytes).map(|p| State::Still(Arc::new(Levels::new(p))));
    }
    if let Some(film) = animation(bytes) {
        return Some(State::Film(film));
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    if reader.format().is_none() {
        // Some kinds only have their ending to be known by.
        reader.set_format(image::ImageFormat::from_path(path).ok()?);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(2_000_000_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    still(picture)
}

fn still(picture: DynamicImage) -> Option<State> {
    let long = picture.width().max(picture.height());
    let picture = if long > LARGE {
        picture.resize(LARGE, LARGE, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let all = picture.into_rgba8();
    Some(State::Still(Arc::new(Levels::new(pixmap(all)?))))
}

fn pixmap(picture: image::RgbaImage) -> Option<Pixmap> {
    let size = tiny_skia::IntSize::from_wh(picture.width(), picture.height())?;
    Pixmap::from_vec(premultiplied(picture.into_raw()), size)
}

fn premultiplied(mut pixels: Vec<u8>) -> Vec<u8> {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a < 255 {
            (0..3).for_each(|i| p[i] = ((u32::from(p[i]) * a + 127) / 255) as u8);
        }
    }
    pixels
}

/// An SVG, large enough to be seen whole.
fn svg(bytes: &[u8]) -> Option<Pixmap> {
    use resvg::{tiny_skia as skia, usvg};
    let mut options = usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_data(bytes, &options).ok()?;
    let size = tree.size();
    let by = 2048.0 / size.width().max(size.height());
    let [w, h] = [size.width(), size.height()].map(|v| ((v * by).round() as u32).max(1));
    let mut picture = skia::Pixmap::new(w, h)?;
    resvg::render(&tree, skia::Transform::from_scale(by, by), &mut picture.as_mut());
    Pixmap::from_vec(picture.take(), tiny_skia::IntSize::from_wh(w, h)?)
}

/// A GIF, a PNG or a WebP that moves.
fn animation(bytes: &[u8]) -> Option<Film> {
    use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
    let read = Cursor::new(bytes);
    let frames = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Gif => GifDecoder::new(read).ok()?.into_frames(),
        image::ImageFormat::Png => {
            let decoder = PngDecoder::new(read).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            decoder.apng().ok()?.into_frames()
        }
        image::ImageFormat::WebP => {
            let decoder = WebPDecoder::new(read).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            decoder.into_frames()
        }
        _ => return None,
    };
    let (mut packed, mut starts, mut now) = (Vec::new(), Vec::new(), 0.0);
    for frame in frames.map_while(Result::ok) {
        let (a, b) = frame.delay().numer_denom_ms();
        let lasts = a as f32 / b.max(1) as f32 / 1000.0;
        let picture = frame.into_buffer();
        let (w, h) = picture.dimensions();
        packed.push(Packed::new(&premultiplied(picture.into_raw()), w, h));
        starts.push(now);
        // Browsers take what is said to be too short for a tenth of a second.
        now += if lasts < 0.015 { 0.1 } else { lasts };
        if now >= LONGEST {
            break;
        }
    }
    (packed.len() > 1).then(|| Film::new(packed, starts, now))
}

/// What the Mac can read: HEIC, raw files of cameras, PSD and more.
#[cfg(target_os = "macos")]
fn by_system(path: &Path) -> Option<State> {
    let scratch = Scratch::new("png");
    let mut command = std::process::Command::new("/usr/bin/sips");
    command.args(["-s", "format", "png"]).arg(path).arg("--out").arg(&scratch.0);
    let done = command.stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?;
    let bytes = done.success().then(|| std::fs::read(&scratch.0).ok()).flatten()?;
    by_itself(&bytes, &scratch.0)
}

#[cfg(not(target_os = "macos"))]
fn by_system(_: &Path) -> Option<State> {
    None
}

/// What ffmpeg says of a file.
#[derive(Debug, Default, PartialEq)]
struct Said {
    seconds: Option<f32>,
    rate: f32,
    clear: bool,
    /// The reader to ask for, when the usual one forgets the opacity.
    reader: Option<&'static str>,
}

/// Finds the video in what ffmpeg tells, or says why there is none.
fn said(text: &str) -> Result<Said, String> {
    let mut out = Said { rate: RATE, ..Said::default() };
    let mut found = false;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            let mut parts = rest.split(',').next().unwrap_or("").split(':');
            let mut next = || parts.next()?.trim().parse::<f32>().ok();
            if let (Some(h), Some(m), Some(s)) = (next(), next(), next()) {
                out.seconds = Some(h * 3600.0 + m * 60.0 + s);
            }
        }
        // The cover of a song is no video.
        if line.contains("Video: ") && !line.contains("(attached pic)") && !found {
            found = true;
            let parts = line.split("Video: ").nth(1).unwrap_or("");
            let kind = parts.split([' ', ',']).next().unwrap_or("");
            let rate = line.split(", ").find_map(|p| p.trim().strip_suffix(" fps"));
            let rate = rate.and_then(|r| r.parse::<f32>().ok()).filter(|r| *r > 0.0);
            out.rate = rate.unwrap_or(RATE).min(RATE);
            let clear = ["yuva", "rgba", "argb", "bgra", "abgr", "gbrap", "pal8", "ya8", "ya16"];
            out.clear = clear.iter().any(|c| parts.contains(c));
            out.reader = match kind {
                "vp9" => Some("libvpx-vp9"),
                "vp8" => Some("libvpx"),
                _ => None,
            };
        }
    }
    let marked = text.lines().any(|l| {
        let mut parts = l.splitn(2, ':').map(|p| p.trim().to_lowercase());
        parts.next().as_deref() == Some("alpha_mode") && parts.next().as_deref() == Some("1")
    });
    out.reader = out.reader.filter(|_| marked);
    out.clear |= marked;
    if found { Ok(out) } else { Err("there is no picture in it".into()) }
}

fn probe(path: &Path) -> Result<Said, String> {
    let mut command = tool().map_err(|e| e.to_string())?;
    // It complains that nothing is to be written, once it has told what it read.
    command.args(["-loglevel", "info", "-i"]).arg(path).stdin(Stdio::null());
    let text = command.stdout(Stdio::null()).stderr(Stdio::piped()).output();
    let text = text.map_err(|e| e.to_string())?.stderr;
    let text = String::from_utf8_lossy(&text);
    said(&text).map_err(|why| {
        let known = text.contains("Input #0");
        if known { why } else { "this kind of file cannot be read".into() }
    })
}

fn by_ffmpeg(path: &Path, report: Report) -> Result<State, String> {
    let said = probe(path)?;
    let seconds = said.seconds.unwrap_or(0.0).min(LONGEST);
    // Pictures last one frame, or nothing.
    let moves = seconds > 1.5 / RATE || is(path, &VIDEOS);
    let frames = take(path, &said, moves.then_some(seconds), report)?;
    let count = frames.len();
    if count == 0 {
        return Err("there is no picture in it".into());
    }
    if count == 1 {
        let one = &frames[0];
        let size = tiny_skia::IntSize::from_wh(one.width, one.height);
        let picture = size.and_then(|s| Pixmap::from_vec(one.open(), s));
        let picture = picture.ok_or("it could not be read")?;
        return Ok(State::Still(Arc::new(Levels::new(picture))));
    }
    let starts = (0..count).map(|i| i as f32 / said.rate).collect();
    Ok(State::Film(Film::new(frames, starts, count as f32 / said.rate)))
}

/// The frames of a video, or the first one only without a length.
fn take(
    path: &Path,
    said: &Said,
    seconds: Option<f32>,
    report: Report,
) -> Result<Vec<Packed>, String> {
    let side = seconds.map_or(LARGE, side_for);
    // Pixels that are not square are made so. The colours are those of a JPEG.
    let mut filter = format!(
        "scale='max(1,round(iw*max(sar,0.01)))':ih,setsar=1,\
         scale='min({side},iw)':'min({side},ih)':force_original_aspect_ratio=decrease\
         :flags=bicubic:out_color_matrix=bt601:out_range=pc"
    );
    let mut command = tool().map_err(|e| e.to_string())?;
    if let Some(reader) = said.reader {
        command.args(["-c:v", reader]);
    }
    command.arg("-i").arg(path).args(["-an", "-sn", "-dn", "-map", "0:V:0"]);
    match seconds {
        Some(_) => {
            filter = format!("fps={},{filter}", said.rate);
            command.args(["-t", &LONGEST.to_string()]);
        }
        None => {
            command.args(["-frames:v", "1"]);
        }
    }
    command.args(["-vf", &filter, "-f", "image2pipe"]);
    let photo = !said.clear && seconds.is_some();
    if photo {
        command.args(["-pix_fmt", "yuvj420p", "-c:v", "mjpeg", "-q:v", "3", "-"]);
    } else {
        command.args(["-pix_fmt", "rgba", "-c:v", "pam", "-"]);
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = Running(command.spawn().map_err(|e| e.to_string())?);
    // Its complaints are read aside: a full pipe would stop it.
    let mut stderr = running.0.stderr.take();
    let words = std::thread::spawn(move || {
        let mut said = String::new();
        if let Some(e) = &mut stderr {
            let _ = e.read_to_string(&mut said);
        }
        said
    });
    let mut out = Vec::new();
    if let Some(pipe) = running.0.stdout.take() {
        let mut pipe = BufReader::with_capacity(1 << 20, pipe);
        let next = if photo { next_jpeg } else { next_pam };
        let whole = (seconds.unwrap_or(0.0) * said.rate).max(1.0);
        while let Some(frame) = next(&mut pipe) {
            out.push(frame);
            if !report((out.len() as f32 / whole).min(1.0)) {
                return Err("stopped".into());
            }
        }
    }
    let ended = running.finish();
    let words = words.join().unwrap_or_default();
    // A file that is cut short still has what comes before.
    if out.is_empty() && ended.is_err() {
        let last = words.lines().last().unwrap_or("no reason given");
        return Err(format!("ffmpeg: {last}"));
    }
    Ok(out)
}

/// The next of many JPEG pictures that follow each other.
fn next_jpeg(pipe: &mut impl std::io::BufRead) -> Option<Packed> {
    let mut jpeg = Vec::with_capacity(200_000);
    loop {
        // In the data of a JPEG, no other FF is followed by D9.
        if pipe.read_until(0xD9, &mut jpeg).ok()? == 0 {
            return None;
        }
        if jpeg.ends_with(&[0xFF, 0xD9]) {
            return Packed::from_jpeg(jpeg);
        }
    }
}

/// The same with raw pixels, each time after a few lines that say their size.
fn next_pam(pipe: &mut impl std::io::BufRead) -> Option<Packed> {
    let (mut w, mut h, mut depth) = (0_u32, 0_u32, 4_usize);
    loop {
        let mut line = String::new();
        if pipe.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let mut parts = line.split_whitespace();
        let (key, value) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        match key {
            "WIDTH" => w = value.parse().ok()?,
            "HEIGHT" => h = value.parse().ok()?,
            "DEPTH" => depth = value.parse().ok()?,
            "ENDHDR" => break,
            _ => {}
        }
    }
    if depth != 4 || w == 0 || h == 0 || w > 16_384 || h > 16_384 {
        return None;
    }
    let mut pixels = vec![0; (w * h) as usize * 4];
    pipe.read_exact(&mut pixels).ok()?;
    Some(Packed::new(&premultiplied(pixels), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_understands_what_ffmpeg_says() {
        let text = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:01:02.50, start: 0.0\n  \
                    Stream #0:0(und): Video: h264 (High), yuv420p(tv, bt709), 1920x1080 \
                    [SAR 1:1 DAR 16:9], 4500 kb/s, 60 fps, 60 tbr\n";
        let s = said(text).unwrap();
        assert_eq!((s.seconds, s.rate, s.clear), (Some(62.5), 30.0, false));
        let text = "Duration: N/A\nStream #0:0: Video: vp9 (Profile 0), yuv420p, 24 fps\n   \
                    alpha_mode      : 1\n";
        let s = said(text).unwrap();
        assert_eq!((s.seconds, s.rate, s.clear), (None, 24.0, true));
        assert_eq!(s.reader, Some("libvpx-vp9"));
        let song = "Duration: 00:03:00.00\nStream #0:0: Audio: mp3\n\
                    Stream #0:1: Video: mjpeg, 600x600, 90k tbr (attached pic)\n";
        assert!(said(song).is_err());
    }

    #[test]
    fn small_ones_are_made_once_they_are_needed() {
        let mut p = Pixmap::new(301, 100).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(200, 100, 0, 128));
        let all = Levels::new(p);
        assert_eq!(all.for_scale(1.0).width(), 301);
        assert_eq!(all.for_scale(0.6).width(), 301);
        let half = all.for_scale(0.4);
        assert_eq!((half.width(), half.height()), (151, 50));
        assert_eq!(half.pixels()[0], all.whole().pixels()[0]);
        assert!(all.for_scale(0.0001).width() >= 16);
    }
}
