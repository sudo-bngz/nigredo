use std::sync::Arc;

use nigredo::geometry::pt;
use nigredo::patch::{Cable, Family, Group, Input, Kind, PRESETS, Preset};
use nigredo::track::{Excerpt, Track};
use nigredo::{Clock, Ink, Mark, Mirror, Patch, Sample, Scene, Settings, Shape, Tool};

fn mark(patch: Patch) -> Mark {
    let samples = (0..120)
        .map(|i| Sample {
            at: pt(100.0 + i as f32 * 3.0, 200.0 + (i as f32 * 0.1).sin() * 40.0),
            time: 5.0 + i as f32 * 0.01,
            pressure: Some(0.5),
            sound: 0.3,
        })
        .collect();
    Mark {
        settings: Settings { ink: Ink::Colour([40, 90, 160]), ..Settings::default() },
        patch: Some(Arc::new(patch)),
        samples,
        centre: pt(300.0, 200.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn shapes(patch: &Patch) -> Vec<Shape> {
    mark(patch.clone()).expand(3, 0)
}

/// Hand, a tool, sheet.
fn simple(kind: Kind) -> (Patch, u32) {
    let mut p = Patch::default();
    p.add(Kind::Hand);
    p.add(Kind::Sheet);
    let id = p.insert(kind);
    (p, id)
}

#[test]
fn every_module_plugs_itself_in_and_draws() {
    for kind in Kind::ALL {
        let (mut p, _) = simple(Kind::Roots);
        let before = shapes(&p);
        assert!(!before.is_empty());
        match kind.spec().group {
            Group::Ends => continue,
            Group::Create => p = simple(kind).0,
            Group::Affect => drop(p.insert(kind)),
            // A control changes nothing until it turns a knob.
            Group::Control => {
                p.insert(kind);
                assert_eq!(shapes(&p), before, "{kind:?}");
            }
        }
        let after = shapes(&p);
        assert!(!after.is_empty(), "{kind:?}");
        let sound = |s: &Shape| {
            s.contours.iter().flat_map(|c| &c.points).all(|p| p.x.is_finite() && p.y.is_finite())
        };
        assert!(after.iter().all(sound), "{kind:?}");
    }
}

#[test]
fn every_control_turns_a_knob() {
    let controls = Kind::ALL.into_iter().filter(|k| k.spec().group == Group::Control);
    // A track needs music: it has tests of its own.
    for kind in controls.filter(|k| *k != Kind::Track) {
        let (mut p, tool) = simple(Kind::Blot);
        let still = shapes(&p);
        let id = p.add(kind);
        if kind == Kind::Combine {
            let lfo = p.add(Kind::Lfo);
            assert!(p.connect((lfo, 0), (id, Input::Port(0)), 1.0));
        }
        assert!(p.connect((id, 0), (tool, Input::Knob(0)), 0.5), "{kind:?}");
        let moved = shapes(&p);
        assert_ne!(still, moved, "{kind:?}");
        // The number of blots stays: a control changes them, not the trail.
        assert_eq!(still.len(), moved.len(), "{kind:?}");
        p.module_mut(id).unwrap().off = true;
        assert_eq!(shapes(&p), still, "{kind:?} is still heard when off");
    }
}

#[test]
fn cables_take_one_signal_and_never_loop() {
    let (mut p, roots) = simple(Kind::Roots);
    let (hand, sheet) = (p.find(Kind::Hand).unwrap(), p.find(Kind::Sheet).unwrap());
    let a = p.insert(Kind::Echo);
    let b = p.insert(Kind::Glitch);
    assert!(!p.accepts((hand, 0), (sheet, Input::Port(0))), "a gesture is not ink");
    assert!(!p.accepts((hand, 1), (a, Input::Port(0))), "a control is not ink");
    assert!(p.accepts((hand, 1), (a, Input::Knob(0))));
    assert!(!p.accepts((b, 0), (a, Input::Port(0))), "a loop");
    assert!(!p.accepts((a, 0), (a, Input::Port(0))), "a loop onto itself");
    assert!(!p.accepts((a, 7), (b, Input::Port(0))) && !p.accepts((99, 0), (b, Input::Port(0))));
    // One cable for each input: the new one takes the place of the old one.
    assert!(p.connect((roots, 0), (b, Input::Port(0)), 1.0));
    assert_eq!(p.cables.iter().filter(|c| c.to == (b, Input::Port(0))).count(), 1);
}

#[test]
fn modules_go_in_and_out_of_the_chain() {
    let (mut p, _) = simple(Kind::Ink);
    let alone = shapes(&p);
    let echo = p.insert(Kind::Echo);
    assert_eq!(shapes(&p).len(), alone.len() * 5);
    p.module_mut(echo).unwrap().off = true;
    assert_eq!(shapes(&p), alone);
    p.remove(echo);
    assert_eq!(shapes(&p), alone, "the ink goes on without it");

    // A second tool brings a mixer, a third takes its next channel.
    p.insert(Kind::Mirror);
    p.insert(Kind::Blot);
    let mixer = p.find(Kind::Mixer).unwrap();
    p.insert(Kind::Web);
    assert_eq!(p.modules.iter().filter(|m| m.kind == Kind::Mixer).count(), 1);
    assert_eq!(p.cables.iter().filter(|c| c.to.0 == mixer).count(), 3);
    // The mirror comes after the mixer, so it reflects them all.
    let into = p.cable_to((p.find(Kind::Mirror).unwrap(), Input::Port(0))).unwrap();
    assert_eq!(into.from.0, mixer);
}

#[test]
fn the_toolbar_is_a_patch() {
    let settings = Settings {
        tool: Tool::Shard,
        size: 31.0,
        chaos: 0.6,
        mirror: Mirror::Both,
        folds: 3,
        echoes: 2,
        drift: 0.5,
        fade: 0.7,
        bend: 0.3,
        glitch: 0.2,
        sound: 0.8,
        ink: Ink::Colour([40, 90, 160]),
        ..Settings::default()
    };
    let by_patch = Mark { settings, ..mark(Patch::from_settings(&settings)) };
    let by_toolbar = Mark { patch: None, ..by_patch.clone() };
    let made = by_toolbar.expand(3, 0);
    assert_eq!(made, by_patch.expand(3, 0));
    assert_eq!(made.len() % (4 * 3 * 3), 0);
}

#[test]
fn a_growing_gesture_leaves_what_is_drawn_alone() {
    // Chance everywhere, and a second tool that grows at the same time.
    let (mut p, _) = simple(Kind::Blot);
    p.insert(Kind::Shard);
    p.insert(Kind::Switcher);
    let chance = p.add(Kind::Chance);
    let vca = p.insert(Kind::Vca);
    p.connect((chance, 0), (vca, Input::Knob(0)), -0.5);
    let whole = mark(p);
    let mut part = whole.clone();
    part.samples.truncate(80);
    let (whole, part) = (whole.expand(3, 0), part.expand(3, 0));
    let kept = part.iter().filter(|s| whole.contains(s)).count();
    assert!(whole.len() > part.len() && part.len() > 20);
    // Only the tip of each tool may still move.
    assert!(kept + 4 >= part.len(), "{kept} of {}", part.len());
}

#[test]
fn presets_and_files_survive_the_trip() {
    let groove = Excerpt { track: Arc::new(Track::groove()), from: 0.0, every: None };
    for Preset { name, make, family, .. } in PRESETS {
        let p = make();
        assert!(!shapes(&p).is_empty(), "{name}");
        assert_eq!(Patch::from_file(&p.to_file()).unwrap(), p, "{name}");
        assert_eq!(p.uses(Kind::Track), matches!(family, Family::Music | Family::Rave), "{name}");
        if !matches!(family, Family::Motion | Family::Music | Family::Rave) {
            continue;
        }
        let mark = mark(p);
        let at = |now| {
            let clock = Clock { now, length: 8.0 };
            mark.expand_at(Scene { seed: 3, clock, excerpt: Some(&groove), plays: false }, 0)
        };
        assert_ne!(at(0.02), at(0.4), "{name} does not move");
        if *family == Family::Motion {
            // The end of the loop is its beginning, but for a breath.
            assert_eq!(at(0.0).len(), at(7.9999).len(), "{name} jumps");
        }
    }
    let mut names: Vec<_> = PRESETS.iter().map(|p| p.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), PRESETS.len());
}

#[test]
fn a_damaged_file_is_repaired() {
    assert!(Patch::from_file("{ not a patch").is_err());
    let (mut p, blot) = simple(Kind::Blot);
    let gradient = p.insert(Kind::Gradient);
    let sheet = p.find(Kind::Sheet).unwrap();
    p.module_mut(blot).unwrap().knobs = vec![7.0];
    p.module_mut(gradient).unwrap().switches = vec![200];
    // A loop, a jack that does not exist, and an end that is missing.
    p.cables.push(Cable { from: (gradient, 0), to: (gradient, Input::Port(0)), amount: 1.0 });
    p.cables.push(Cable { from: (42, 0), to: (blot, Input::Knob(9)), amount: 1.0 });
    p.modules.retain(|m| m.id != sheet);
    let p = Patch::from_file(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(p.find(Kind::Sheet).is_some());
    assert_eq!(p.module(blot).unwrap().knobs.len(), 3);
    assert_eq!(p.module(blot).unwrap().knobs[0], 1.0);
    assert_eq!(p.module(gradient).unwrap().switches, [0]);
    assert!(p.cables.iter().all(|c| c.from.0 != 42 && c.from.0 != c.to.0));
    shapes(&p);
}
