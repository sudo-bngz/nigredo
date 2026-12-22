//! Films written by ffmpeg, which is called and not included.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::encode::straight;
use super::{Error, Format, Options, motion};
use crate::drawing::Drawing;
use crate::render::View;

/// Where ffmpeg is, if it is installed.
pub fn ffmpeg() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
            let path = std::env::var_os("PATH").unwrap_or_default();
            // An application opened from the Finder does not get the PATH of the
            // terminal, hence the usual places of Homebrew and MacPorts.
            let usual = ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin"];
            std::env::split_paths(&path)
                .chain(usual.map(PathBuf::from))
                .map(|dir| dir.join(&name))
                .find(|p| p.is_file())
        })
        .as_deref()
}

fn tool() -> Result<Command, Error> {
    let Some(path) = ffmpeg() else {
        let how = "This format needs ffmpeg, which was not found (brew install ffmpeg).";
        return Err(Error::Failed(how.into()));
    };
    let mut command = Command::new(path);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    Ok(command)
}

/// A file that goes away with whoever needed it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(extension: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nigredo-{}-{n}.{extension}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // It may never have been written.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A process that does not outlive the work it does.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // Both fail only when it has already ended, which is the usual case.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    /// Waits for the end, and tells what ffmpeg complained about.
    fn finish(mut self) -> Result<(), Error> {
        drop(self.0.stdin.take());
        let mut said = String::new();
        if let Some(mut e) = self.0.stderr.take() {
            let _ = e.read_to_string(&mut said);
        }
        let status = self.0.wait().map_err(Error::from)?;
        if status.success() {
            return Ok(());
        }
        let last = said.lines().last().unwrap_or("no reason given");
        Err(Error::Failed(format!("ffmpeg: {last}")))
    }
}

pub fn film(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    advance: &mut dyn FnMut(u32) -> Result<(), Error>,
) -> Result<Vec<u8>, Error> {
    let motion = o.motion();
    let rate = motion.rate();
    let out = Scratch::new(o.format.extension());
    let size = format!("{}x{}", o.width, o.height);
    let mut command = tool()?;
    command.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", &rate.to_string()]);
    command.args(["-i", "-", "-an"]);
    // Says what the colours mean, or players would guess, each its own way.
    let colours = "scale=out_color_matrix=bt709:out_range=tv";
    let named = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];
    if o.format == Format::Mp4 {
        // From 49, very rough, to 17, where hardly anything shows.
        let crf = (49.0 - f32::from(o.quality) * 0.32).round().to_string();
        command.args(["-vf", &format!("{colours},format=yuv420p"), "-c:v", "libx264"]);
        command.args(["-preset", "medium", "-crf", &crf, "-movflags", "+faststart"]);
    } else {
        let clear = o.is_transparent();
        let (profile, pixels) = if clear { ("4", "yuva444p10le") } else { ("3", "yuv422p10le") };
        command.args(["-vf", &format!("{colours},format={pixels}"), "-c:v", "prores_ks"]);
        command.args(["-profile:v", profile, "-vendor", "apl0"]);
    }
    command.args(named).arg(&out.0);
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut running = Running(command.spawn().map_err(Error::from)?);
    let mut broken = false;
    motion::play(drawing, view, o, &mut |frame, picture| {
        let rgba = straight(picture);
        // A video has one pace: a frame that stays is written several times.
        let times = (motion.delay(frame) as f32 * rate as f32 / 1000.0).round().max(1.0) as u32;
        for _ in 0..times {
            let pipe = running.0.stdin.as_mut();
            if pipe.is_none_or(|p| p.write_all(&rgba).is_err()) {
                // It has stopped, and finish() will say why.
                broken = true;
                return Err(Error::Stopped);
            }
        }
        advance(frame + 1)
    })
    .or_else(|e| if broken { Ok(()) } else { Err(e) })?;
    running.finish()?;
    if o.times <= 1 {
        return std::fs::read(&out.0).map_err(Error::from);
    }
    // Repeated without encoding again.
    let whole = Scratch::new(o.format.extension());
    let mut command = tool()?;
    command.args(["-stream_loop", &(o.times - 1).to_string(), "-i"]).arg(&out.0);
    command.args(["-c", "copy", "-movflags", "+faststart"]).arg(&whole.0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    Running(command.spawn().map_err(Error::from)?).finish()?;
    std::fs::read(&whole.0).map_err(Error::from)
}

/// Reads a film back as RGBA pictures of this size, `most` at the most.
pub fn frames(
    bytes: &[u8],
    format: Format,
    (width, height): (u32, u32),
    most: u32,
) -> Result<Vec<Vec<u8>>, Error> {
    let file = Scratch::new(format.extension());
    std::fs::write(&file.0, bytes).map_err(Error::from)?;
    let mut command = tool()?;
    command.arg("-i").arg(&file.0).args(["-frames:v", &most.to_string()]);
    command.args(["-vf", &format!("scale={width}:{height}"), "-pix_fmt", "rgba"]);
    command.args(["-f", "rawvideo", "-"]);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = Running(command.spawn().map_err(Error::from)?);
    let mut all = Vec::new();
    if let Some(mut pipe) = running.0.stdout.take() {
        pipe.read_to_end(&mut all).map_err(Error::from)?;
    }
    running.finish()?;
    Ok(all.chunks_exact((width * height * 4) as usize).map(<[u8]>::to_vec).collect())
}
