use std::sync::Arc;

use std::io::Cursor;

use image::{AnimationDecoder, DynamicImage, ImageFormat};
use nigredo::export::{self, Area, Compression, Error, Fit, Format, Motion, Options};
use nigredo::geometry::{Bounds, pt};
use nigredo::{Drawing, Ink, Mark, Sample, Settings, Tool};

const SHEET: (f32, f32) = (300.0, 200.0);

/// Puts these marks in place of the others.
fn fill(d: &mut Drawing, marks: Vec<Mark>) {
    d.layers[0].marks.clear();
    marks.into_iter().for_each(|m| d.draw(m));
}

fn stroke(tool: Tool, ink: Ink, y: f32, start: f32) -> Mark {
    let samples = (0..60)
        .map(|i| Sample {
            at: pt(40.0 + i as f32 * 3.5, y + (i as f32 * 0.3).sin() * 20.0),
            time: start + i as f32 * 0.01,
            pressure: Some(0.7),
            sound: 0.0,
        })
        .collect();
    let settings = Settings { tool, ink, size: 30.0, ..Settings::default() };
    Mark {
        settings,
        patch: None,
        samples,
        centre: pt(150.0, 100.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn drawing() -> Drawing {
    let mut d = Drawing::with_seed(42);
    d.paper = [250, 240, 220];
    d.draw(stroke(Tool::Ink, Ink::Colour([200, 30, 40]), 70.0, 0.0));
    d.draw(stroke(Tool::Blot, Ink::Colour([20, 30, 160]), 140.0, 9.0));
    d
}

fn options(format: Format) -> Options {
    Options { format, width: 300, height: 200, ..Options::default() }
}

fn encode(d: &Drawing, o: &Options) -> Vec<u8> {
    let source = export::area(d, SHEET, o.area);
    export::encode(d, source, o, &mut |_| true).unwrap()
}

fn decode(bytes: &[u8], format: Format) -> DynamicImage {
    let format = match format {
        Format::Png => ImageFormat::Png,
        Format::Jpeg => ImageFormat::Jpeg,
        Format::WebP => ImageFormat::WebP,
        Format::Tiff => ImageFormat::Tiff,
        _ => ImageFormat::Gif,
    };
    image::load_from_memory_with_format(bytes, format).unwrap()
}

const PIXELS: [Format; 5] = [Format::Png, Format::Jpeg, Format::WebP, Format::Tiff, Format::Gif];

/// The mean difference per channel between two pictures.
fn difference(a: &DynamicImage, b: &DynamicImage) -> f32 {
    let (a, b) = (a.to_rgb8(), b.to_rgb8());
    assert_eq!(a.dimensions(), b.dimensions());
    let sum: u64 = a.iter().zip(b.iter()).map(|(p, q)| u64::from(p.abs_diff(*q))).sum();
    sum as f32 / a.len() as f32
}

#[test]
fn every_pixel_format_shows_the_same_picture() {
    let d = drawing();
    let reference = decode(&encode(&d, &options(Format::Png)), Format::Png);
    for format in PIXELS {
        let picture = decode(&encode(&d, &options(format)), format);
        let off = difference(&reference, &picture);
        assert!(off < 2.0, "{format:?} is off by {off}");
    }
    for compression in [Compression::None, Compression::Lzw, Compression::Deflate] {
        let o = Options { compression, ..options(Format::Tiff) };
        assert_eq!(difference(&reference, &decode(&encode(&d, &o), Format::Tiff)), 0.0);
    }
    let o = Options { lossless: true, ..options(Format::WebP) };
    assert_eq!(difference(&reference, &decode(&encode(&d, &o), Format::WebP)), 0.0);
}

#[test]
fn a_transparent_ground_is_clear_and_paper_ink_erases() {
    let mut d = drawing();
    fill(
        &mut d,
        vec![
            stroke(Tool::Ink, Ink::Colour([200, 30, 40]), 100.0, 0.0),
            stroke(Tool::Ink, Ink::Paper, 100.0, 1.0),
        ],
    );
    for format in [Format::Png, Format::WebP, Format::Tiff, Format::Gif] {
        let o = Options { transparent: true, ..options(format) };
        let whole = decode(&encode(&d, &o), format).to_rgba8();
        assert_eq!(whole.get_pixel(2, 2)[3], 0, "{format:?}");
        let covered = |i: &image::RgbaImage| i.pixels().filter(|p| p[3] > 128).count();
        let mut alone = d.clone();
        alone.layers[0].marks.pop();
        let alone = decode(&encode(&alone, &o), format).to_rgba8();
        assert!(covered(&alone) > 1000, "{format:?}");
        assert!(covered(&whole) < covered(&alone) / 2, "{format:?}");
    }
}

#[test]
fn quality_and_colours_weigh() {
    let d = drawing();
    for format in [Format::Jpeg, Format::WebP] {
        let weigh = |quality| encode(&d, &Options { quality, ..options(format) }).len();
        assert!(weigh(30) < weigh(95), "{format:?}");
    }
    let o = Options { colours: 4, dither: false, ..options(Format::Gif) };
    let picture = decode(&encode(&d, &o), Format::Gif).to_rgb8();
    let mut colours: Vec<_> = picture.pixels().map(|p| p.0).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() <= 4);
    // The paper is most of the picture, and keeps its exact colour.
    assert_eq!(picture.get_pixel(2, 2).0, [250, 240, 220]);
}

#[test]
fn the_picture_is_framed_as_asked() {
    let d = drawing();
    let trimmed = export::area(&d, SHEET, Area::Drawing);
    assert!(trimmed.x0 > 5.0 && trimmed.y1 < 199.0);
    // One stain in the middle, which no framing cuts.
    let mut d = d;
    d.layers[0].marks.truncate(1);
    let first = Arc::make_mut(&mut d.layers[0].marks[0].mark);
    first.samples.truncate(1);
    first.samples[0].at = pt(150.0, 90.0);
    let ink = |o: &Options| {
        let picture = decode(&encode(&d, o), Format::Png).to_rgb8();
        let marked = picture
            .enumerate_pixels()
            .filter(|(_, _, p)| p.0 != [250, 240, 220])
            .map(|(x, y, _)| pt(x as f32, y as f32));
        Bounds::of(marked).unwrap()
    };
    // Twice as high as the sheet is: all of it shows, in the middle.
    let tall = Options { height: 400, ..options(Format::Png) };
    let plain = ink(&options(Format::Png));
    let whole = ink(&tall);
    assert!((whole.y0 - plain.y0 - 100.0).abs() <= 1.0 && whole.x0 == plain.x0);
    // Filled, it is twice as large and cut on the sides.
    let filled = ink(&Options { fit: Fit::Fill, ..tall });
    assert!((filled.y0 - plain.y0 * 2.0).abs() <= 2.0, "{} {}", filled.y0, plain.y0);
    assert!(filled.x0 < plain.x0, "{} {}", filled.x0, plain.x0);
}

#[test]
fn a_replay_starts_almost_empty_and_ends_on_the_drawing() {
    let d = drawing();
    let motion = Motion::Replay { seconds: 1.0, rate: 10, hold: 1.0, alive: false };
    for format in [Format::Gif, Format::Png, Format::WebP] {
        let o = Options { motion, lossless: true, dither: false, ..options(format) };
        let bytes = encode(&d, &o);
        let source = Cursor::new(&bytes);
        let frames = match format {
            Format::Gif => image::codecs::gif::GifDecoder::new(source).unwrap().into_frames(),
            Format::Png => {
                image::codecs::png::PngDecoder::new(source).unwrap().apng().unwrap().into_frames()
            }
            _ => image::codecs::webp::WebPDecoder::new(source).unwrap().into_frames(),
        };
        let frames = frames.collect_frames().unwrap();
        assert_eq!(frames.len(), 10, "{format:?}");
        let shown: u32 =
            frames.iter().map(|f| f.delay().numer_denom_ms()).map(|(n, d)| n / d).sum();
        assert!((1990..=2010).contains(&shown), "{format:?} lasts {shown} ms");
        let inked = |i: usize| {
            let paper = frames[i].buffer().get_pixel(2, 2);
            frames[i].buffer().pixels().filter(|p| *p != paper).count()
        };
        let ink = [inked(0), inked(4), inked(9)];
        assert!(ink[0] > 0 && ink[0] < ink[1] && ink[1] < ink[2], "{format:?}: {ink:?}");
        let still = Options { motion: Motion::Still, ..o };
        let still = decode(&encode(&d, &still), format);
        let last = DynamicImage::ImageRgba8(frames[9].buffer().clone());
        let off = difference(&still, &last);
        // Edges are rounded differently when marks are drawn one by one.
        assert!(off < 0.2, "{format:?} ends off by {off}");
    }
}

#[test]
fn a_boil_begins_with_the_known_drawing() {
    let d = drawing();
    let motion = Motion::Boil { seeds: 4, rate: 8 };
    let bytes = encode(&d, &Options { motion, ..options(Format::Gif) });
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(&bytes)).unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    assert_eq!(frames.len(), 4);
    let picture = |i: usize| DynamicImage::ImageRgba8(frames[i].buffer().clone());
    let still = decode(&encode(&d, &options(Format::Gif)), Format::Gif);
    assert!(difference(&picture(0), &still) < 0.01);
    assert!(difference(&picture(0), &picture(1)) > 0.5);
}

#[test]
fn outlines_are_complete() {
    let mut d = drawing();
    Arc::make_mut(&mut d.layers[0].marks[1].mark).settings.fade = 0.8;
    d.draw(stroke(Tool::Ink, Ink::Paper, 100.0, 1.0));
    let svg = String::from_utf8(encode(&d, &options(Format::Svg))).unwrap();
    assert!(svg.contains("viewBox=\"0 0 300 200\"") && svg.contains("seed 42"));
    assert_eq!(svg.matches("<path").count(), d.shapes().count());
    assert!(svg.contains("fill=\"url(#f1)\"") && !svg.contains("NaN"));
    // The ground and the ink that uncovers it.
    assert_eq!(svg.matches("#faf0dc").count(), 2);
    let clear = Options { transparent: true, ..options(Format::Svg) };
    let clear = String::from_utf8(encode(&d, &clear)).unwrap();
    // Without paper, the ink that uncovers it opens the layer.
    assert!(!clear.contains("#faf0dc") && clear.contains("<mask") && clear.contains("mask=\"url("));

    // 300 pixels at 150 per inch are two inches, 144 points of a PDF.
    let pdf = encode(&d, &Options { density: 150, ..options(Format::Pdf) });
    assert!(pdf.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/MediaBox [0 0 144 96]"));
}

#[test]
fn work_can_be_stopped_and_sizes_are_checked() {
    let d = drawing();
    let motion = Motion::Replay { seconds: 1.0, rate: 10, hold: 0.0, alive: false };
    let o = Options { motion, ..options(Format::Gif) };
    let source = export::area(&d, SHEET, Area::Sheet);
    let mut calls = 0;
    let stopped = export::encode(&d, source, &o, &mut |_| {
        calls += 1;
        calls < 4
    });
    assert!(matches!(stopped, Err(Error::Stopped)) && calls == 4);
    let huge = Options { width: 16_000, height: 16_000, ..options(Format::Png) };
    assert!(matches!(export::encode(&d, source, &huge, &mut |_| true), Err(Error::Failed(_))));
}

#[test]
fn an_empty_sheet_can_be_exported() {
    let d = Drawing::with_seed(1);
    let made = |f: &Format| !f.is_video() || export::ffmpeg().is_some();
    for format in Format::ALL.into_iter().filter(made) {
        for motion in
            [Motion::Still, Motion::Replay { seconds: 1.0, rate: 5, hold: 0.0, alive: false }]
        {
            let o = Options { motion, area: Area::Drawing, transparent: true, ..options(format) };
            assert!(!encode(&d, &o).is_empty(), "{format:?}");
        }
    }
}

#[test]
fn a_file_is_never_overwritten() {
    let dir = std::env::temp_dir().join(format!("nigredo-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = export::free_path(&dir, "a", Format::Png);
    std::fs::write(&first, "x").unwrap();
    let second = export::free_path(&dir, "a", Format::Png);
    assert!(first.ends_with("a.png") && second.ends_with("a-2.png"));
    std::fs::remove_dir_all(dir).unwrap();
}
