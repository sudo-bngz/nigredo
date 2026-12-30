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
use crate::track::RATE;

/// How ffmpeg is installed on this system.
pub const HOW_TO_GET_IT: &str = if cfg!(target_os = "macos") {
    "brew install ffmpeg"
} else if cfg!(windows) {
    "winget install ffmpeg"
} else {
    "sudo apt install ffmpeg"
};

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

pub(crate) fn tool() -> Result<Command, Error> {
    let Some(path) = ffmpeg() else {
        let how = format!("This format needs ffmpeg, which was not found ({HOW_TO_GET_IT}).");
        return Err(Error::Failed(how));
    };
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Otherwise a black window opens each time.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    Ok(command)
}

/// A file that goes away with whoever needed it.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new(extension: &str) -> Self {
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
pub(crate) struct Running(pub(crate) Child);

impl Drop for Running {
    fn drop(&mut self) {
        // Both fail only when it has already ended, which is the usual case.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    /// Waits for the end, and tells what ffmpeg complained about.
    pub(crate) fn finish(mut self) -> Result<(), Error> {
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

/// The sound of a file, left and right one after the other.
pub fn read_sound(path: &Path, rate: u32) -> Result<Vec<i16>, String> {
    let read = || -> Result<Vec<u8>, Error> {
        let mut command = tool()?;
        command.arg("-i").arg(path).args(["-vn", "-ac", "2", "-ar", &rate.to_string()]);
        command.args(["-f", "s16le", "-"]);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut running = Running(command.spawn().map_err(Error::from)?);
        let mut all = Vec::new();
        if let Some(mut pipe) = running.0.stdout.take() {
            pipe.read_to_end(&mut all).map_err(Error::from)?;
        }
        running.finish()?;
        Ok(all)
    };
    match read() {
        Ok(bytes) => Ok(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()),
        Err(Error::Failed(why)) => Err(why),
        Err(Error::Stopped) => Err("stopped".into()),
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
        for _ in 0..motion.shown(frame) {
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
    let times = o.times.max(1);
    let excerpt = drawing.excerpt.as_ref().filter(|_| o.sound);
    if times == 1 && excerpt.is_none() {
        return std::fs::read(&out.0).map_err(Error::from);
    }
    // The picture is repeated without encoding it again. The sound is laid in
    // one piece, for a compressed one would leave a gap at every turn.
    let whole = Scratch::new(o.format.extension());
    let mut command = tool()?;
    command.args(["-stream_loop", &(times - 1).to_string(), "-i"]).arg(&out.0);
    let sound = Scratch::new("raw");
    if let Some(excerpt) = excerpt {
        let once = motion.frames_shown() as f32 / rate as f32;
        let cut = excerpt.sound(once, once * times as f32);
        let bytes: Vec<u8> = cut.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(&sound.0, bytes).map_err(Error::from)?;
        let pace = RATE.to_string();
        command.args(["-f", "s16le", "-ar", &pace, "-ac", "2", "-i"]).arg(&sound.0);
        command.args(["-map", "0:v", "-map", "1:a"]);
        if o.format == Format::Mp4 {
            command.args(["-c:a", "aac", "-b:a", "256k"]);
        } else {
            command.args(["-c:a", "pcm_s16le"]);
        }
    }
    command.args(["-c:v", "copy", "-movflags", "+faststart"]).arg(&whole.0);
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
