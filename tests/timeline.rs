use std::sync::Arc;

use nigredo::film::Stage;
use nigredo::geometry::pt;
use nigredo::patch::Kind;
use nigredo::render::View;
use nigredo::track::{Excerpt, Track};
use nigredo::{
    Clip, Clock, Drawing, Ink, Lane, Layer, Mark, Sample, Settings, Side, Target, Tool, Transition,
    Way,
};
use tiny_skia::Pixmap;

const LENGTH: f32 = 8.0;

/// A thick band across the middle of the sheet.
fn band() -> Mark {
    let samples = (0..60)
        .map(|i| Sample {
            at: pt(20.0 + i as f32 * 2.7, 100.0),
            time: i as f32 * 0.02,
            pressure: Some(0.7),
            sound: 0.0,
        })
        .collect();
    let ink = Ink::Colour([200, 30, 30]);
    let settings = Settings { tool: Tool::Ink, ink, size: 60.0, chaos: 0.0, ..Settings::default() };
    Mark {
        settings,
        patch: None,
        samples,
        centre: pt(100.0, 100.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn drawing() -> Drawing {
    let mut d = Drawing::with_seed(4);
    d.draw(band());
    d
}

fn frame(d: &Drawing, now: f32) -> Pixmap {
    let view = View::sheet(d.paper, 1.0);
    let stage = Stage::new(Arc::new(d.clone()), view, 200, 200, false).unwrap();
    stage.frame(Clock { now, length: LENGTH }, None)
}

/// How much ink there is between two columns.
fn ink(p: &Pixmap, from: u32, to: u32) -> f32 {
    let each = (0..200).flat_map(|y| (from..to).map(move |x| (x, y)));
    each.map(|(x, y)| 1.0 - f32::from(p.pixel(x, y).unwrap().green()) / 255.0).sum()
}

fn all(d: &Drawing, now: f32) -> f32 {
    ink(&frame(d, now), 0, 200)
}

fn with(way: Way, side: Side) -> Drawing {
    let mut d = drawing();
    let transition = Transition { way, seconds: 1.0, side };
    d.layers[0].clips =
        Some(vec![Clip { enter: transition, leave: transition, ..Clip::new(2.0, 6.0) }]);
    d
}

#[test]
fn a_layer_is_only_there_in_its_clips() {
    let mut d = drawing();
    let whole = all(&d, 1.0);
    d.layers[0].clips = Some(vec![Clip::new(1.0, 2.0), Clip::new(3.0, 4.0)]);
    for (now, there) in
        [(0.5, false), (1.0, true), (1.99, true), (2.0, false), (3.5, true), (7.0, false)]
    {
        assert_eq!(all(&d, now), if there { whole } else { 0.0 }, "at {now}");
    }
    // The still drawing shows it, but a moment of the film does not.
    let view = View::sheet(d.paper, 1.0);
    let still = |d: &Drawing| ink(&Stage::still(d, &view, 200, 200).unwrap(), 0, 200);
    assert_eq!(still(&d), whole);
    assert_eq!(still(&Drawing { plays: true, ..d.clone() }), 0.0);
    assert!(d.moves());
    d.layers[0].clips = Some(Vec::new());
    assert_eq!(all(&d, 1.0), 0.0);
}

#[test]
fn every_transition_begins_with_nothing_and_ends_with_all() {
    let whole = all(&drawing(), 0.0);
    for way in Way::ALL {
        for side in [Side::Right, Side::Left, Side::Up, Side::Down] {
            let d = with(way, side);
            assert_eq!(all(&d, 4.0), whole, "{way:?}");
            if way == Way::Cut {
                continue;
            }
            let enters = [0.01, 0.35, 0.65, 0.99].map(|t| all(&d, 2.0 + t) / whole);
            let leaves = [0.99, 0.65, 0.35, 0.01].map(|t| all(&d, 6.0 - t) / whole);
            for shares in [enters, leaves] {
                assert!(shares.iter().all(|s| *s <= 1.02), "{way:?} {side:?} {shares:?}");
            }
            // The first dot of a thick line is already large.
            let few = if way == Way::Draw { 0.2 } else { 0.12 };
            assert!(enters[0] < few && enters[3] > 0.88, "{way:?} {side:?} {enters:?}");
            assert!(leaves[3] < few && leaves[0] > 0.88, "{way:?} {side:?} {leaves:?}");
            assert!(enters[1] <= enters[2] + 0.01, "{way:?} {side:?} {enters:?}");
        }
    }
}

#[test]
fn a_wipe_goes_on_the_same_way() {
    let d = with(Way::Wipe, Side::Right);
    let half = frame(&d, 2.5);
    assert!(ink(&half, 0, 90) > 0.0 && ink(&half, 110, 200) == 0.0);
    let half = frame(&d, 5.5);
    assert!(ink(&half, 0, 90) == 0.0 && ink(&half, 110, 200) > 0.0);
}

#[test]
fn transitions_never_outlast_their_clip() {
    let long = |seconds| Transition { way: Way::Fade, seconds, side: Side::Right };
    let clip = Clip { enter: long(3.0), leave: long(1.0), ..Clip::new(0.0, 2.0) };
    assert_eq!(clip.spans(), (1.5, 0.5));
    assert_eq!(Clip::new(0.0, 2.0).spans(), (0.0, 0.0));
}

#[test]
fn a_clip_makes_room_for_itself() {
    let mut layer = Layer::new("One");
    layer.put_clip(Clip::new(2.0, 3.0), LENGTH);
    let spans = |l: &Layer| l.spans(LENGTH).iter().map(|c| (c.from, c.to)).collect::<Vec<_>>();
    assert_eq!(spans(&layer), [(0.0, 2.0), (2.0, 3.0), (3.0, 8.0)]);
    assert_eq!(layer.put_clip(Clip::new(1.0, 5.0), LENGTH), 1);
    assert_eq!(spans(&layer), [(0.0, 1.0), (1.0, 5.0), (5.0, 8.0)]);
}

#[test]
fn a_line_turns_a_knob_of_the_patch() {
    let mut d = drawing();
    let width = Target::Knob { kind: Kind::Ink, nth: 0, knob: 0 };
    let rest = d.layers[0].rest(width);
    let before = all(&d, 0.0);
    d.layers[0].lanes = vec![Lane { target: width, points: vec![(2.0, rest), (4.0, rest / 2.0)] }];
    let at = |now| all(&d, now);
    assert!((at(0.0) - before).abs() < 1.0);
    assert!(at(3.0) < before * 0.8 && at(4.0) < at(3.0) * 0.6);
    assert_eq!(at(4.0), at(7.0));
    // A knob that this patch does not have changes nothing.
    let other = Target::Knob { kind: Kind::Roots, nth: 0, knob: 0 };
    d.layers[0].lanes = vec![Lane { target: other, points: vec![(0.0, 0.0)] }];
    assert_eq!(all(&d, 1.0), before);
    assert_eq!(d.layers[0].devices(), [(Kind::Ink, 0)]);
}

#[test]
fn a_layer_moves_and_fades_along_its_lines() {
    let lane = |target: Target, low: f32, high: f32| {
        let k = target.knob();
        Lane { target, points: vec![(0.0, k.position(low)), (8.0, k.position(high))] }
    };
    let mut d = drawing();
    let whole = all(&d, 0.0);
    d.layers[0].lanes = vec![lane(Target::Opacity, 0.0, 100.0)];
    assert!((all(&d, 4.0) / whole - 0.5).abs() < 0.02);
    d.layers[0].lanes = vec![lane(Target::X, 0.0, 100.0)];
    let half = frame(&d, 4.0);
    assert!(ink(&half, 0, 90) == 0.0 && ink(&half, 130, 200) > 0.0);
    d.layers[0].lanes = vec![lane(Target::Size, 0.5, 0.5)];
    assert!((all(&d, 1.0) / whole - 0.25).abs() < 0.03);
    // Up on the line is up on the sheet.
    d.layers[0].lanes = vec![lane(Target::Y, 0.0, 100.0)];
    let up = frame(&d, 2.0);
    assert!(up.pixel(100, 50).unwrap().green() < 60 && up.pixel(100, 130).unwrap().green() > 200);
}

#[test]
fn moving_a_clip_draws_nothing_again() {
    let mut d = with(Way::Fade, Side::Right);
    d.layers.push(Layer::new("Two"));
    d.active = 1;
    d.draw(band());
    let view = View::sheet(d.paper, 1.0);
    let mut stage = Stage::new(Arc::new(d.clone()), view, 200, 200, true).unwrap();
    d.layers[0].clips = Some(vec![Clip::new(0.0, 1.0)]);
    let next = Arc::new(d.clone());
    assert!(stage.retime(&next));
    let clock = Clock { now: 0.5, length: LENGTH };
    let fresh = Stage::new(next, view, 200, 200, true).unwrap().frame(clock, None);
    assert_eq!(stage.frame(clock, None), fresh);
    // A layer that begins to have a time is another matter.
    d.layers[1].clips = Some(vec![Clip::new(0.0, 1.0)]);
    assert!(!stage.retime(&Arc::new(d.clone())));
}

#[test]
fn short_music_starts_again_under_a_long_film() {
    let track = Arc::new(Track::groove());
    let every = track.seconds();
    let excerpt = Excerpt { track, from: 0.0, every: Some(every) };
    assert!((excerpt.at(every + 0.25) - 0.25).abs() < 1e-3);
    let sound = excerpt.sound(every * 3.0, every * 3.0);
    let third = sound.len() / 3 / 2 * 2;
    let loud = |s: &[i16]| s.iter().map(|v| f64::from(*v).abs()).sum::<f64>();
    let (a, c) = (loud(&sound[..third]), loud(&sound[third * 2..]));
    assert!(a > 0.0 && (a - c).abs() / a < 0.02);
}
