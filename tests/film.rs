use std::sync::Arc;

use nigredo::export::{self, Area, Format, Motion, Options};
use nigredo::film::Stage;
use nigredo::geometry::pt;
use nigredo::patch::{Input, Kind, PRESETS};
use nigredo::render::View;
use nigredo::{Again, Clock, Drawing, Ink, Mark, Patch, Sample, Scene, Settings, Shape};

/// Puts these marks in place of the others.
fn fill(d: &mut Drawing, marks: Vec<Mark>) {
    d.layers[0].marks.clear();
    marks.into_iter().for_each(|m| d.draw(m));
}

fn mark(patch: Option<Patch>, y: f32) -> Mark {
    let samples = (0..90)
        .map(|i| Sample {
            at: pt(60.0 + i as f32 * 2.0, y + (i as f32 * 0.1).sin() * 25.0),
            time: 3.0 + i as f32 * 0.012,
            pressure: Some(0.6),
            sound: 0.0,
        })
        .collect();
    let settings = Settings { ink: Ink::Colour([200, 60, 30]), size: 12.0, ..Settings::default() };
    Mark {
        settings,
        patch: patch.map(Arc::new),
        samples,
        centre: pt(150.0, 100.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn at(m: &Mark, now: f32) -> Vec<Shape> {
    m.expand_at(
        Scene { seed: 5, clock: Clock { now, length: 4.0 }, excerpt: None, plays: false },
        0,
    )
}

/// How far the points of two versions are from each other, at the most.
fn apart(a: &[Shape], b: &[Shape]) -> f32 {
    assert_eq!(a.len(), b.len());
    let points = |s: &[Shape]| -> Vec<_> {
        s.iter().flat_map(|s| &s.contours).flat_map(|c| c.points.clone()).collect()
    };
    let (a, b) = (points(a), points(b));
    assert_eq!(a.len(), b.len());
    a.iter().zip(&b).map(|(p, q)| p.distance(*q)).fold(0.0, f32::max)
}

#[test]
fn every_flow_moves_and_comes_back() {
    let flows = |k: &Kind| k.spec().knobs.iter().any(|k| k.is_flow());
    for kind in Kind::ALL.into_iter().filter(flows) {
        let mut p = Patch::default();
        p.add(Kind::Hand);
        p.add(Kind::Sheet);
        let tool = p.insert(Kind::Blot);
        let id = p.insert(kind);
        if kind == Kind::Envelope {
            p.module_mut(id).unwrap().switches[0] = 1;
        }
        p.connect((id, 0), (tool, Input::Knob(0)), 0.3);
        assert!(p.moves(), "{kind:?}");
        let m = mark(Some(p.clone()), 100.0);
        // The still is the first frame, and the end of the loop is its beginning.
        assert_eq!(at(&m, 0.0), m.expand(5, 0), "{kind:?}");
        let moved = [0.7, 1.3, 2.1, 3.2].iter().any(|&t| at(&m, t) != at(&m, 0.0));
        assert!(moved, "{kind:?}");
        if kind != Kind::Glitch {
            let off = apart(&at(&m, 0.0), &at(&m, 4.0));
            assert!(off < 0.05, "{kind:?} jumps by {off}");
        } else {
            assert_eq!(at(&m, 0.0), at(&m, 4.0));
        }

        let knobs = kind.spec().knobs;
        let flow = knobs.iter().position(|k| k.is_flow()).unwrap();
        p.module_mut(id).unwrap().knobs[flow] = knobs[flow].position(0.0);
        assert!(!p.moves() || kind == Kind::Envelope, "{kind:?}");
    }
}

#[test]
fn a_smooth_control_never_shuffles_the_drawing() {
    for tool in
        Kind::ALL.into_iter().filter(|k| k.spec().inputs.first().is_some_and(|p| p.name == "Hand"))
    {
        let mut p = Patch::default();
        p.add(Kind::Hand);
        p.add(Kind::Sheet);
        let id = p.insert(tool);
        let lfo = p.add(Kind::Lfo);
        p.connect((lfo, 0), (id, Input::Knob(0)), 0.1);
        let m = mark(Some(p), 100.0);
        let middle = |s: &Shape| {
            let b = s.bounds().unwrap();
            pt((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
        };
        let (a, b) = (at(&m, 1.0), at(&m, 1.02));
        // A fiftieth of a second moves everything a little, and nothing a lot.
        assert_eq!(a.len(), b.len(), "{tool:?}");
        let far = a.iter().zip(&b).map(|(a, b)| middle(a).distance(middle(b))).fold(0.0, f32::max);
        // Threads are tied and untied, which shifts the knot they belong to.
        let most = if tool == Kind::Web { 20.0 } else { 8.0 };
        assert!(far < most, "{tool:?} jumps by {far}");
    }
}

#[test]
fn a_stage_draws_the_same_as_the_whole_drawing() {
    let moving = PRESETS.iter().find(|p| p.name == "Jellyfish").unwrap();
    let mut d = Drawing::with_seed(5);
    fill(&mut d, vec![mark(None, 60.0), mark(Some((moving.make)()), 100.0), mark(None, 140.0)]);
    assert!(d.moves() && !d.layers[0].marks[0].mark.moves());
    let clock = Clock { now: 1.7, length: 4.0 };
    let view = View::sheet(d.paper, 1.0);
    let stage = Stage::new(Arc::new(d.clone()), view, 300, 200, true).unwrap();
    let last = d.layers[0].marks.pop().map(|p| p.mark);
    let without = Stage::new(Arc::new(d.clone()), view, 300, 200, true).unwrap();
    // A wet mark is drawn as it will be once finished.
    let (a, b) = (stage.frame(clock, None), without.frame(clock, last.as_deref()));
    assert_eq!(a.data(), b.data());
    assert_ne!(a.data(), stage.frame(Clock { now: 2.5, length: 4.0 }, None).data());
}

#[test]
fn a_loop_and_a_living_replay_have_their_length() {
    let turn = Motion::Loop { seconds: 2.0, rate: 25 };
    assert_eq!((turn.frames(), turn.delay(49)), (50, 40));
    assert_eq!(turn.clock(25).unwrap(), Clock { now: 1.0, length: 2.0 });
    let replay = Motion::Replay { seconds: 2.0, rate: 10, hold: 1.0, alive: true };
    assert_eq!((replay.frames(), replay.delay(29)), (30, 100));
}

fn film(format: Format, motion: Motion, transparent: bool, times: u32) -> (Vec<u8>, Options) {
    let make = PRESETS.iter().find(|p| p.name == "Carousel").unwrap().make;
    let mut d = Drawing::with_seed(5);
    d.paper = [30, 90, 60];
    fill(&mut d, vec![mark(Some(make()), 60.0)]);
    // An odd size, which videos cannot have.
    let o = Options {
        format,
        width: 301,
        height: 201,
        motion,
        transparent,
        times,
        ..Options::default()
    };
    let source = export::area(&d, (300.0, 200.0), Area::Sheet);
    (export::encode(&d, source, &o, &mut |_| true).unwrap(), o)
}

#[test]
fn videos_are_written_and_read_back() {
    if export::ffmpeg().is_none() {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let turn = Motion::Loop { seconds: 1.0, rate: 12 };
    let (mp4, _) = film(Format::Mp4, turn, false, 3);
    let frames = export::film_frames(&mp4, Format::Mp4, (300, 200), 999).unwrap();
    assert_eq!(frames.len(), 36, "three times twelve frames");
    // The colour of the paper survives the trip through the video colours.
    let corner = &frames[5][..3];
    assert!(corner.iter().zip([30u8, 90, 60]).all(|(a, b)| a.abs_diff(b) <= 4), "{corner:?}");
    assert_ne!(frames[0], frames[6]);

    let (mov, _) = film(Format::Mov, turn, true, 1);
    let frames = export::film_frames(&mov, Format::Mov, (300, 200), 999).unwrap();
    assert_eq!(frames.len(), 12);
    let alphas = frames[0].iter().skip(3).step_by(4);
    assert!(frames[0][3] < 5 && alphas.clone().any(|&a| a > 250), "transparent, but not empty");

    // A replay that holds its last frame, in a format with one pace.
    let replay = Motion::Replay { seconds: 1.0, rate: 10, hold: 0.5, alive: false };
    let (mp4, _) = film(Format::Mp4, replay, false, 1);
    assert_eq!(export::film_frames(&mp4, Format::Mp4, (30, 20), 999).unwrap().len(), 15);
}

#[test]
fn a_loop_goes_into_a_gif_with_all_its_colours() {
    let (gif, _) = film(Format::Gif, Motion::Loop { seconds: 1.0, rate: 8 }, false, 1);
    use image::AnimationDecoder;
    let gif = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(gif)).unwrap();
    let frames = gif.into_frames().collect_frames().unwrap();
    assert_eq!(frames.len(), 8);
    assert_eq!(frames[3].buffer().get_pixel(1, 1).0, [30, 90, 60, 255]);
}

#[test]
fn still_marks_over_a_moving_one_are_kept_as_they_are() {
    let of = |name: &str| (PRESETS.iter().find(|p| p.name == name).unwrap().make)();
    let mut d = Drawing::with_seed(5);
    for (i, name) in ["Snake", "Cathedral", "Snake", "Cathedral"].into_iter().enumerate() {
        d.draw(mark(Some(of(name)), 50.0 + 30.0 * i as f32));
    }
    d.draw(Mark {
        settings: Settings { ink: Ink::Paper, ..Settings::default() },
        ..mark(None, 80.0)
    });
    for plain in [true, false] {
        d.layers[0].opacity = if plain { 1.0 } else { 0.7 };
        let view = View::sheet(d.paper, 1.0);
        let stage = Stage::new(Arc::new(d.clone()), view, 300, 200, true).unwrap();
        for now in [0.0, 1.3, 2.9] {
            let clock = Clock { now, length: 4.0 };
            let frame = stage.frame(clock, None);
            let whole = Stage::still(&Drawing { clock, ..d.clone() }, &view, 300, 200).unwrap();
            let pairs = frame.data().iter().zip(whole.data());
            // Painted apart, they may be rounded another way.
            let most = pairs.map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most <= Some(4), "{most:?} at {now}");
        }
    }
}

#[test]
fn a_mark_that_loops_goes_round_in_the_film_and_is_whole_at_rest() {
    let mut d = Drawing::with_seed(2);
    let again = Again { at: 0.5, pace: 0.25, times: 1, fades: Some(0.05), pass: 1 };
    let plain = mark(None, 90.0);
    d.draw(Mark { again: Some(again), ..plain.clone() });
    assert!(d.moves());
    let view = View::sheet(d.paper, 1.0);
    let ink = |p: &tiny_skia::Pixmap| {
        let paper = p.data()[..4].to_vec();
        p.data().as_chunks::<4>().0.iter().filter(|q| **q != paper[..]).count()
    };
    let stage = Stage::new(Arc::new(d.clone()), view, 300, 200, false).unwrap();
    let at = |now| ink(&stage.frame(Clock { now, length: 4.0 }, None));
    let lasts = plain.lasts();
    let (early, whole) = (at(2.0 + lasts * 0.4), at(2.0 + lasts));
    assert_eq!(at(1.0), 0);
    assert!(early > 0 && early < whole, "{early} {whole}");
    let mut still = Drawing::with_seed(2);
    still.draw(plain);
    let rest = |d: &Drawing| Stage::still(d, &view, 300, 200).unwrap();
    assert_eq!(rest(&d).data(), rest(&still).data());
    assert_eq!(ink(&rest(&d)), whole);
}
