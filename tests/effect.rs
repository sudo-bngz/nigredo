use std::sync::Arc;

use nigredo::effect::{Effect, Filter, LOOKS, Lens, apply, number};
use nigredo::film::{Plates, Stage};
use nigredo::geometry::pt;
use nigredo::render::View;
use nigredo::timeline::{Lane, Target};
use nigredo::{Blend, Clock, Drawing, Group, Ink, Layer, Mark, Sample, Settings};
use tiny_skia::Pixmap;

const SIZE: [u32; 2] = [200, 140];

fn mark(ink: [u8; 3], y: f32) -> Mark {
    let samples = (0..40)
        .map(|i| Sample {
            at: pt(20.0 + i as f32 * 4.0, y + (i as f32 * 0.3).sin() * 20.0),
            time: i as f32 * 0.02,
            pressure: Some(0.8),
            sound: 0.0,
        })
        .collect();
    let settings = Settings { ink: Ink::Colour(ink), size: 16.0, ..Settings::default() };
    Mark {
        settings,
        patch: None,
        samples,
        centre: pt(100.0, 70.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

/// Three layers of one mark.
fn drawing() -> Drawing {
    let mut d = Drawing::with_seed(4);
    d.paper = [250, 246, 238];
    for (i, ink) in [[40, 60, 150], [206, 78, 66], [255, 226, 90]].into_iter().enumerate() {
        if i > 0 {
            d.layers.push(Layer::new(format!("Layer {}", i + 1)));
            d.active = i;
        }
        d.draw(mark(ink, 40.0 + 25.0 * i as f32));
    }
    d
}

fn group(id: u32) -> Group {
    Group {
        id,
        name: format!("Group {id}"),
        visible: true,
        folded: false,
        opacity: 1.0,
        blend: Blend::Normal,
        effects: Vec::new(),
    }
}

fn view(d: &Drawing) -> View {
    View::sheet(d.paper, 1.0)
}

fn still(d: &Drawing) -> Pixmap {
    Stage::still(d, &view(d), SIZE[0], SIZE[1]).unwrap()
}

fn lens(d: &Drawing, scale: f32, whole: bool) -> Lens {
    let clock = Clock { now: 0.5, length: 4.0 };
    Lens { scale, origin: pt(0.0, 0.0), paper: d.paper, whole, seed: d.seed, clock }
}

/// The largest difference between two pictures.
fn apart(a: &Pixmap, b: &Pixmap) -> u8 {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

#[test]
fn every_filter_gives_a_sound_picture_whatever_its_knobs() {
    let d = drawing();
    let bare = View { paper: None, ..view(&d) };
    let sheet = still(&d);
    let layer = Stage::still(&d, &bare, SIZE[0], SIZE[1]).unwrap();
    for f in Filter::ALL {
        let knobs = Effect::new(*f).knobs.len();
        for at in [None, Some(0.0), Some(0.5), Some(1.0)] {
            let mut e = Effect::new(*f);
            if let Some(at) = at {
                e.knobs = vec![at; knobs];
                e.knobs[knobs - 1] = 1.0;
            }
            for (whole, from) in [(true, &sheet), (false, &layer)] {
                let mut p = from.clone();
                apply(&mut p, std::slice::from_ref(&e), &lens(&d, 1.0, whole));
                for q in p.data().as_chunks::<4>().0 {
                    assert!(q[..3].iter().all(|v| *v <= q[3]), "{f:?} {at:?}");
                    assert!(!whole || q[3] == 255, "{f:?} opens the sheet at {at:?}");
                }
            }
        }
    }
}

#[test]
fn an_effect_that_is_off_or_not_mixed_in_changes_nothing() {
    let d = drawing();
    let sheet = still(&d);
    for f in Filter::ALL {
        let off = Effect { off: true, ..Effect::new(*f) };
        let mut none = Effect::new(*f);
        *none.knobs.last_mut().unwrap() = 0.0;
        let mut p = sheet.clone();
        apply(&mut p, &[off, none], &lens(&d, 1.0, true));
        assert!(apart(&p, &sheet) <= 1, "{f:?}");
    }
}

#[test]
fn every_filter_and_look_shows() {
    let d = drawing();
    let bare = View { paper: None, ..view(&d) };
    let layer = Stage::still(&d, &bare, SIZE[0], SIZE[1]).unwrap();
    for f in Filter::ALL {
        let mut p = layer.clone();
        let mut e = Effect::new(*f);
        if *f == Filter::Glitch {
            // Chance may leave so small a sheet alone.
            e = e.with(&[100.0, 12.0]);
        }
        apply(&mut p, &[e], &lens(&d, 1.0, false));
        assert!(apart(&p, &layer) > 8, "{f:?}");
    }
    let sheet = still(&d);
    for look in LOOKS {
        let mut p = sheet.clone();
        apply(&mut p, &look.effects(), &lens(&d, 1.0, true));
        assert!(apart(&p, &sheet) > 30, "{}", look.name);
    }
}

#[test]
fn a_filter_looks_the_same_at_two_scales() {
    let d = drawing();
    let mean = |p: &Pixmap| {
        let n = f64::from(p.width() * p.height());
        [0, 1, 2]
            .map(|c| p.data().iter().skip(c).step_by(4).map(|v| f64::from(*v)).sum::<f64>() / n)
    };
    for f in Filter::ALL {
        let [a, b] = [1.0_f32, 2.0].map(|scale| {
            let v = View::sheet(d.paper, scale);
            let [w, h] = SIZE.map(|v| v * scale as u32);
            let mut p = Stage::still(&d, &v, w, h).unwrap();
            apply(&mut p, &[Effect::new(*f)], &lens(&d, scale, true));
            mean(&p)
        });
        let far = a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(far < 12.0, "{f:?}: {a:?} and {b:?}");
    }
}

#[test]
fn a_group_that_does_nothing_changes_nothing() {
    let mut d = drawing();
    let before = still(&d);
    d.groups.push(group(1));
    d.layers[1].group = Some(1);
    d.layers[2].group = Some(1);
    assert_eq!(still(&d).data(), before.data());
    d.groups[0].visible = false;
    let hidden = still(&d);
    d.groups[0].visible = true;
    d.layers[1].visible = false;
    d.layers[2].visible = false;
    assert_eq!(still(&d).data(), hidden.data());
}

#[test]
fn a_group_fades_as_one_picture() {
    let mut d = drawing();
    d.groups.push(Group { opacity: 0.5, ..group(1) });
    d.layers[1].group = Some(1);
    d.layers[2].group = Some(1);
    let as_one = still(&d);
    // One by one, the lower layer would show through the upper one.
    let mut each = d.clone();
    each.groups.clear();
    each.layers.iter_mut().for_each(|l| l.group = None);
    each.layers[1].opacity = 0.5;
    each.layers[2].opacity = 0.5;
    assert!(apart(&still(&each), &as_one) > 10);
}

#[test]
fn layers_of_a_group_stay_together() {
    let mut d = drawing();
    d.layers.push(Layer::new("Layer 4"));
    d.groups.extend([group(7), group(9)]);
    d.active = 1;
    d.layers[0].group = Some(7);
    d.layers[2].group = Some(7);
    d.layers[3].group = Some(5);
    d.tidy_groups();
    let names: Vec<&str> = d.layers.iter().map(|l| &l.name[..]).collect();
    assert_eq!(names, ["Layer 2", "Layer 1", "Layer 3", "Layer 4"]);
    assert_eq!(d.layers[d.active].name, "Layer 2");
    assert_eq!(d.members(7), [1, 2]);
    // Unknown groups and empty ones are forgotten.
    assert_eq!(d.layers[3].group, None);
    assert_eq!(d.groups.len(), 1);
}

/// Effects everywhere, some that live.
fn filtered() -> Drawing {
    let mut d = drawing();
    d.groups.push(Group {
        opacity: 0.8,
        effects: vec![number(&[], Effect::new(Filter::Halftone))],
        ..group(1)
    });
    d.layers[1].group = Some(1);
    d.layers[2].group = Some(1);
    d.layers[0].effects = vec![number(&[], Effect::new(Filter::Wave))];
    d.layers[2].effects = vec![number(&[], Effect::new(Filter::Glitch))];
    d.effects = vec![number(&[], Effect::new(Filter::Vignette))];
    d
}

#[test]
fn the_film_the_still_and_the_sheet_on_screen_agree() {
    let mut d = filtered();
    d.clock = Clock { now: 1.0, length: 4.0 };
    assert!(d.moves(), "a glitch never rests");
    let expected = still(&d);
    let copy = Arc::new(d.clone());
    let film = Stage::new(copy.clone(), view(&d), SIZE[0], SIZE[1], true).unwrap();
    assert!(apart(&film.frame(d.clock, None), &expected) <= 2);
    let mut plates = Plates::default();
    for active in 0..3 {
        let d = Arc::new(Drawing { active, ..d.clone() });
        let rest = Stage::resting(d, view(&copy), SIZE[0], SIZE[1], &mut plates).unwrap();
        assert!(apart(&rest.frame(copy.clock, None), &expected) <= 2, "{active}");
    }
    // A mark under the hand is what it will be once it is there.
    let rest = Stage::resting(copy.clone(), view(&d), SIZE[0], SIZE[1], &mut plates).unwrap();
    let new = mark([20, 120, 60], 100.0);
    let wet = rest.frame(d.clock, Some(&new));
    d.draw(new);
    assert!(apart(&wet, &still(&d)) <= 2);
}

#[test]
fn only_what_lives_changes_as_the_film_goes() {
    let d = Arc::new(filtered());
    let stage = Stage::new(d.clone(), view(&d), SIZE[0], SIZE[1], false).unwrap();
    let at = |now| stage.frame(Clock { now, length: 4.0 }, None);
    assert!(apart(&at(0.0), &at(1.3)) > 30);
    let mut d = (*d).clone();
    d.layers[2].effects.clear();
    assert!(!d.moves());
    let stage = Stage::new(Arc::new(d.clone()), view(&d), SIZE[0], SIZE[1], false).unwrap();
    let at = |now| stage.frame(Clock { now, length: 4.0 }, None);
    assert_eq!(at(0.0).data(), at(1.3).data());
}

#[test]
fn a_line_turns_the_knob_of_an_effect() {
    let mut d = drawing();
    let e = number(&[], Effect::new(Filter::Exposure));
    let target = Target::Effect { id: e.id, filter: Filter::Exposure, knob: 0 };
    d.layers[0].effects = vec![e];
    let rest = d.layers[0].rest(target);
    assert!((target.knob().value(rest) - 0.5).abs() < 0.01);
    d.layers[0].lanes = vec![Lane { target, points: vec![(0.0, 0.0), (4.0, 1.0)] }];
    d.plays = true;
    assert!(d.moves() && !d.layers[0].is_stirred());
    let light = |now: f32| {
        let e = &d.layers[0].effects_at(now)[0];
        e.value(0)
    };
    assert!((light(0.0) + 3.0).abs() < 0.01 && (light(4.0) - 3.0).abs() < 0.01);
    let stage = Stage::new(Arc::new(d.clone()), view(&d), SIZE[0], SIZE[1], false).unwrap();
    let sum = |now| {
        let p = stage.frame(Clock { now, length: 4.0 }, None);
        p.data().iter().map(|v| u64::from(*v)).sum::<u64>()
    };
    assert!(sum(0.1) < sum(2.0) && sum(2.0) < sum(3.9));
}
