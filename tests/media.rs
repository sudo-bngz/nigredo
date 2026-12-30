use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use nigredo::film::Stage;
use nigredo::geometry::{Bounds, Placement, pt};
use nigredo::mark::Import;
use nigredo::media::Media;
use nigredo::project::{Hand, Project};
use nigredo::render::View;
use nigredo::{Clock, Drawing, Mark, Sample, Settings};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nigredo-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Red on the left, blue on the right, and green under the middle.
fn flag() -> image::RgbaImage {
    image::RgbaImage::from_fn(80, 40, |x, y| {
        image::Rgba(match (x < 40, y < 20) {
            (_, false) => [20, 200, 20, 255],
            (true, _) => [220, 20, 20, 255],
            _ => [20, 20, 220, 255],
        })
    })
}

fn sheet(media: Media) -> Drawing {
    let mut d = Drawing::with_seed(1);
    let corner = |x, y| Sample { at: pt(x, y), time: 0.0, pressure: None, sound: 0.0 };
    d.draw(Mark {
        settings: Settings::default(),
        patch: None,
        samples: vec![corner(10.0, 10.0), corner(90.0, 60.0)],
        centre: pt(50.0, 35.0),
        again: None,
        place: None,
        twin: None,
        import: Some(Import { media: Arc::new(media), fits: false }),
    });
    d
}

/// The colour of a point of the sheet, on white.
fn seen(d: &Drawing, x: u32, y: u32, now: f32) -> [u8; 3] {
    let mut d = d.clone();
    d.clock = Clock { now, length: 4.0 };
    d.plays = true;
    let p = Stage::still(&d, &View::sheet([255; 3], 1.0), 100, 70).unwrap();
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue()]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 26)
}

fn read(path: &Path) -> Media {
    Media::read(path, &mut |_| true).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

const RED: [u8; 3] = [220, 20, 20];
const BLUE: [u8; 3] = [20, 20, 220];
const GREEN: [u8; 3] = [20, 200, 20];

#[test]
fn common_pictures_need_no_other_program() {
    let folder = Folder::new("pictures");
    let rgb = image::DynamicImage::from(flag()).into_rgb8();
    for end in ["png", "jpg", "bmp", "tiff", "webp", "tga", "qoi", "ppm", "ico"] {
        let path = folder.0.join(format!("flag.{end}"));
        if end == "ico" || end == "qoi" { flag().save(&path) } else { rgb.save(&path) }.unwrap();
        let media = read(&path);
        assert_eq!((media.size, media.is_film()), ((80, 40), false), "{end}");
        let d = sheet(media);
        for (x, y, c) in [(20, 20, RED), (80, 20, BLUE), (50, 55, GREEN), (5, 5, [255; 3])] {
            let found = seen(&d, x, y, 0.0);
            assert!(near(found, c), "{end} at {x} {y}: {found:?}");
        }
    }
    let svg = folder.0.join("flag.svg");
    let text = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 4'>\
                <rect width='4' height='4' fill='#dc1414'/></svg>";
    std::fs::write(&svg, text).unwrap();
    let d = sheet(read(&svg));
    assert!(near(seen(&d, 20, 20, 0.0), RED));
    assert_eq!(seen(&d, 80, 20, 0.0), [255; 3], "it has no ground");
}

#[test]
fn a_picture_is_moved_like_a_mark() {
    let folder = Folder::new("moved");
    let path = folder.0.join("flag.png");
    flag().save(&path).unwrap();
    let mut d = sheet(read(&path));
    let mark = &mut Arc::make_mut(&mut d.layers[0].marks[0].mark);
    // Half a turn.
    mark.place = Some(Placement::new(pt(50.0, 35.0), 1.0, std::f32::consts::PI, (false, false)));
    assert!(near(seen(&d, 80, 50, 0.0), RED));
    assert!(near(seen(&d, 20, 50, 0.0), BLUE));
    assert!(near(seen(&d, 50, 15, 0.0), GREEN));
    assert!(d.layers[0].marks[0].mark.expand(1, 0)[0].bounds().is_some());
}

#[test]
fn a_gif_moves_and_is_kept_with_the_drawing() {
    let folder = Folder::new("gif");
    let path = folder.0.join("two.gif");
    let file = std::fs::File::create(&path).unwrap();
    let mut gif = image::codecs::gif::GifEncoder::new(file);
    for c in [RED, BLUE] {
        let one = image::RgbaImage::from_pixel(40, 20, image::Rgba([c[0], c[1], c[2], 255]));
        let long = image::Delay::from_numer_denom_ms(500, 1);
        gif.encode_frame(image::Frame::from_parts(one, 0, 0, long)).unwrap();
    }
    drop(gif);
    let media = read(&path);
    assert!((media.seconds - 1.0).abs() < 1e-3);
    let d = sheet(media);
    assert!(d.moves());
    let check = |d: &Drawing| {
        for (now, c) in [(0.1, RED), (0.6, BLUE), (1.2, RED), (3.7, BLUE)] {
            let found = seen(d, 50, 30, now);
            assert!(near(found, c), "{found:?} at {now}");
        }
    };
    check(&d);

    let place = Bounds { x0: 0.0, y0: 0.0, x1: 100.0, y1: 70.0 };
    let (sheet, cue, versions) = (None, None, Vec::new());
    let project = Project { drawing: d, place, sheet, cue, hand: Hand::default(), versions };
    let text = project.to_text(Some(&folder.0));
    // Even if the file goes away.
    std::fs::remove_file(&path).unwrap();
    let back = Project::from_text(&text, Some(&folder.0)).unwrap().drawing;
    let import = back.layers[0].marks[0].mark.import.clone().unwrap();
    assert!(import.media.waits() && import.media.is_film());
    import.media.load(&mut |_| true).unwrap();
    check(&back);
}

/// Without ffmpeg there is nothing to see here.
fn film(folder: &Folder, name: &str, args: &[&str]) -> Option<PathBuf> {
    let path = folder.0.join(name);
    let mut command = Command::new(nigredo::export::ffmpeg()?);
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg("color=red:s=160x80:r=20:d=1,drawbox=x='0':w=80:c=blue:t=fill:enable='gte(t,0.5)'");
    command.args(args).arg(&path);
    command.status().ok()?.success().then_some(path)
}

#[test]
fn videos_play_and_begin_again() {
    let folder = Folder::new("videos");
    for (name, args) in [
        ("a.mp4", &["-pix_fmt", "yuv420p"][..]),
        ("a.mov", &["-c:v", "prores_ks"]),
        ("a.mkv", &["-c:v", "ffv1"]),
        ("a.avi", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p"]),
        ("a.webm", &["-c:v", "libvpx"]),
        ("a.mpg", &["-r", "25"]),
    ] {
        let Some(path) = film(&folder, name, args) else {
            continue;
        };
        let media = read(&path);
        assert!((media.seconds - 1.0).abs() < 0.11, "{name}: {} s", media.seconds);
        assert_eq!(media.size, (160, 80));
        let d = sheet(media);
        for (now, left) in [(0.2, [254, 0, 0]), (0.8, [0, 0, 254]), (2.2, [254, 0, 0])] {
            let found = seen(&d, 25, 30, now);
            assert!(near(found, left), "{name} at {now}: {found:?}");
            assert!(near(seen(&d, 80, 30, now), [254, 0, 0]), "{name} at {now}");
        }
    }
}

#[test]
fn what_cannot_be_read_says_why() {
    let folder = Folder::new("bad");
    let path = folder.0.join("words.png");
    std::fs::write(&path, "not a picture").unwrap();
    assert!(Media::read(&path, &mut |_| true).is_err());
    assert!(Media::read(&folder.0.join("none.jpg"), &mut |_| true).is_err());
    // A drawing whose video is gone is still a drawing.
    let gone =
        Media::known("gone.mp4".into(), Some(path.with_file_name("gone.mp4")), None, (4, 2), 3.0);
    assert!(gone.load(&mut |_| true).is_err() && gone.failed());
    let d = sheet(gone);
    assert_ne!(seen(&d, 50, 30, 0.0), [255; 3], "its place is seen");
}

/// Of a video of two seconds that is not there.
fn long(seconds: f32) -> Drawing {
    let mut d = sheet(Media::known("long.mp4".into(), None, None, (4, 2), seconds));
    d.number_layers();
    d
}

#[test]
fn a_long_video_takes_several_loops_on_stage() {
    let d = long(14.0);
    let pad = d.pads()[0];
    assert_eq!(d.times_of(pad, 8.0), 2);
    assert_eq!(d.times_of(pad, 14.0), 1);
    assert_eq!(d.times_of(pad, 30.0), 1);
    // Not more than can be prepared.
    assert_eq!(long(300.0).times_of(pad, 8.0), 8);
    let mut fits = d.clone();
    let mark = &mut fits.layers[0].marks[0].mark;
    std::sync::Arc::make_mut(mark).import.as_mut().unwrap().fits = true;
    assert_eq!(fits.times_of(pad, 8.0), 1);
}

#[test]
fn a_video_begins_with_its_clip() {
    let mut d = long(3.0);
    let clip = d.layers[0].fresh_clip(5.0, 9.0);
    let round = clip.round.unwrap();
    assert_eq!((round.zero, round.takes, round.is_played()), (5.0, 3.0, false));
    d.layers[0].put_clip(clip, 20.0);
    assert!(d.round().is_none(), "nothing was played on stage");
    // What has no video goes with the film.
    assert!(nigredo::Layer::new("plain").fresh_clip(0.0, 1.0).round.is_none());
}
