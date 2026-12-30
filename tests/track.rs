use std::sync::Arc;

use nigredo::export::{self, Area, Format, Motion, Options};
use nigredo::geometry::pt;
use nigredo::patch::{Input, Kind};
use nigredo::track::{Excerpt, Part, RATE, Track};
use nigredo::{Clock, Drawing, Mark, Patch, Sample, Settings};

/// A click track: a thud on each beat, a hiss between them.
fn clicks(bpm: f32, seconds: f32) -> Track {
    let beat = 60.0 / bpm;
    let mut noise = 1u32;
    let sound = (0..(seconds * RATE as f32) as usize)
        .flat_map(|i| {
            let t = i as f32 / RATE as f32;
            let since = t % beat;
            let thud = (since * 60.0 * std::f32::consts::TAU).sin() * (-since * 14.0).exp();
            let off = (t + beat / 2.0) % beat;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (noise >> 16) as f32 / 32_768.0 - 1.0;
            let hiss = white * (-off * 60.0).exp() * 0.3;
            let v = ((thud * 0.7 + hiss) * 28_000.0) as i16;
            [v, v]
        })
        .collect();
    Track::new("clicks".into(), sound)
}

#[test]
fn the_tempo_is_heard() {
    for bpm in [92.0, 120.0, 124.0, 133.0, 150.0] {
        let track = clicks(bpm, 30.0);
        assert!((track.tempo - bpm).abs() < 0.2, "{bpm} is heard as {}", track.tempo);
    }
    let groove = Track::groove();
    assert!((groove.tempo - 124.0).abs() < 0.2, "{groove:?}");
    // Four bars, to the hundredth.
    assert!((groove.seconds() - 16.0 * 60.0 / 124.0).abs() < 0.01, "{groove:?}");
}

#[test]
fn hits_and_bands_are_told_apart() {
    let track = clicks(120.0, 20.0);
    // On the beat the kick jumps and the hats do not, and half a beat later
    // it is the other way round.
    for n in 0..30 {
        let beat = n as f32 * 0.5;
        let on = |part, at| track.read(part, at, 0.1);
        assert!(on(Part::Kick, beat + 0.02) > 0.4, "kick {n}");
        assert!(on(Part::Kick, beat + 0.3) < 0.05, "kick {n}");
        assert!(on(Part::Hats, beat + 0.27) > 0.4, "hat {n}");
        assert!(on(Part::Bass, beat + 0.03) > on(Part::Bass, beat + 0.24) + 0.3, "bass {n}");
        assert!(on(Part::Highs, beat + 0.27) > on(Part::Highs, beat + 0.2) + 0.3, "highs {n}");
    }
    assert!((track.snap(5.13) - 5.0).abs() < 0.03, "{}", track.snap(5.13));
    assert_eq!(track.read(Part::Level, 999.0, 0.1), 0.0);
}

fn drawing(clock: u8) -> Drawing {
    let mut p = Patch::default();
    p.add(Kind::Hand);
    p.add(Kind::Sheet);
    let blot = p.insert(Kind::Blot);
    let track = p.add(Kind::Track);
    p.module_mut(track).unwrap().switches[0] = clock;
    assert!(!p.moves(), "it is not plugged yet");
    assert!(p.connect((track, 1), (blot, Input::Knob(0)), 0.3));
    assert!(p.moves());
    let samples = (0..80)
        .map(|i| Sample {
            at: pt(40.0 + i as f32 * 2.5, 100.0),
            time: i as f32 * 0.02,
            pressure: Some(0.5),
            sound: 0.0,
        })
        .collect();
    let settings = Settings { size: 8.0, ..Settings::default() };
    let mut d = Drawing::with_seed(4);
    d.draw(Mark {
        settings,
        patch: Some(Arc::new(p)),
        samples,
        centre: pt(150.0, 100.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    });
    d.excerpt = Some(Excerpt { track: Arc::new(clicks(120.0, 12.0)), from: 2.0, every: None });
    d.clock = Clock { now: 0.0, length: 4.0 };
    d
}

#[test]
fn the_kick_moves_the_drawing() {
    let width = |d: &Drawing, now: f32, i: usize| {
        let clock = Clock { now, length: 4.0 };
        let shapes = d.layers[0].marks[0].mark.expand_at(d.scene(clock), 0);
        let b = shapes[i].bounds().unwrap();
        b.x1 - b.x0
    };
    // Together, all blots jump at once.
    let d = drawing(0);
    for i in [2, 12] {
        assert!(width(&d, 1.03, i) > width(&d, 1.4, i) * 1.3, "blot {i}");
    }
    // Along the stroke, the end hears it later than the beginning.
    let d = drawing(1);
    let middle = d.layers[0].marks[0].mark.expand(4, 0).len() / 2;
    assert!(width(&d, 1.03, 0) > width(&d, 1.4, 0) * 1.3);
    let loudest = |i: usize| {
        let at = |k: u32| 1.0 + k as f32 * 0.02;
        (0..25).map(at).max_by(|a, b| width(&d, *a, i).total_cmp(&width(&d, *b, i))).unwrap()
    };
    assert!((loudest(0) - loudest(middle)).abs() > 0.04);
    // Without music it is still, and draws all the same.
    let mut silent = drawing(0);
    silent.excerpt = None;
    assert_eq!(width(&silent, 1.03, 3), width(&silent, 1.4, 3));
}

#[test]
fn a_loop_repeats_without_a_gap() {
    let track = Arc::new(clicks(120.0, 6.0));
    let excerpt = |from| Excerpt { track: track.clone(), from, every: None };
    let sound = excerpt(1.0).sound(2.0, 5.0);
    let frames = |s: f32| (s * RATE as f32) as usize * 2;
    assert_eq!(sound.len(), frames(5.0));
    assert_eq!(sound[..frames(1.0)], track.sound[frames(1.0)..frames(2.0)]);
    assert_eq!(sound[..frames(1.0)], sound[frames(2.0)..frames(3.0)]);
    // Past the end of the track there is silence.
    assert!(excerpt(5.5).sound(3.0, 2.0)[frames(1.0)..].iter().all(|v| *v == 0));
    // Turned anywhere, a steady tone goes on without a jump.
    let tone = |i: usize| ((i as f32 * 0.05).sin() * 20_000.0) as i16;
    let tone = Track::new("tone".into(), (0..RATE as usize * 4).map(|i| tone(i / 2)).collect());
    let sound = Excerpt { track: Arc::new(tone), from: 0.3, every: None }.sound(0.777, 1.6);
    let left: Vec<i32> = sound.iter().step_by(2).map(|v| i32::from(*v)).collect();
    let jump = left.windows(2).map(|w| (w[1] - w[0]).abs()).max().unwrap();
    assert!(jump < 1_400, "{jump}");
}

#[test]
fn a_video_carries_its_music() {
    if export::ffmpeg().is_none() {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let d = drawing(0);
    let motion = Motion::Loop { seconds: 2.0, rate: 15 };
    for (format, sound) in [(Format::Mp4, true), (Format::Mov, true), (Format::Mp4, false)] {
        let options = Options { width: 120, height: 80, ..Options::default() };
        let o = Options { format, motion, sound, times: 2, ..options };
        let source = export::area(&d, (300.0, 200.0), Area::Sheet);
        let bytes = export::encode(&d, source, &o, &mut |_| true).unwrap();
        assert_eq!(export::film_frames(&bytes, format, (60, 40), 999).unwrap().len(), 60);
        let name = format!("nigredo-sound-{}-{sound}.{}", std::process::id(), format.extension());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, &bytes).unwrap();
        let heard = Track::open(&path);
        std::fs::remove_file(&path).unwrap();
        if !sound {
            assert!(heard.is_err());
            continue;
        }
        let heard = heard.unwrap();
        assert!((heard.seconds() - 4.0).abs() < 0.08, "{heard:?}");
        // The first kick of the excerpt is the first sound of the video.
        assert!(
            heard.read(Part::Kick, 0.52, 0.1) > 0.4
                && heard.read(Part::Kick, 0.02, 0.1) > 0.4
                && heard.read(Part::Kick, 0.85, 0.1) < 0.05
        );
    }
}
