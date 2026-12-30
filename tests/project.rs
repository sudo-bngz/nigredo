use std::path::{Path, PathBuf};
use std::sync::Arc;

use nigredo::Target;
use nigredo::dial::{Follow, Link};
use nigredo::effect::{Effect, Filter, number};
use nigredo::film::Stage;
use nigredo::geometry::{Bounds, Placement, pt};
use nigredo::live::{Pad, Scene};
use nigredo::patch::PRESETS;
use nigredo::project::{Cue, Hand, Paper, Project, Stand, Version};
use nigredo::render::View;
use nigredo::track::Part;
use nigredo::{
    Again, Blend, Clock, Drawing, Group, Ink, Layer, Mark, Patch, Sample, Settings, Tool,
};

fn mark(tool: Tool, patch: Option<Arc<Patch>>, y: f32) -> Mark {
    let samples = (0..70)
        .map(|i| Sample {
            at: pt(30.1 + i as f32 * 3.3, y + (i as f32 * 0.17).sin() * 21.7),
            time: 1234.567 + i as f32 * 0.0123,
            pressure: (i % 3 > 0).then_some(0.1 + i as f32 / 100.0),
            sound: i as f32 / 77.0,
        })
        .collect();
    let settings = Settings { tool, size: 17.3, chaos: 0.7, folds: 3, ..Settings::default() };
    Mark {
        settings,
        patch,
        samples,
        centre: pt(150.5, 99.25),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn project() -> Project {
    let shared = Arc::new((PRESETS[0].make)());
    let mut d = Drawing::with_seed(u64::MAX - 12_345);
    d.paper = [12, 200, 7];
    d.draw(mark(Tool::Roots, None, 60.0));
    d.draw(mark(Tool::Ink, Some(shared.clone()), 90.0));
    d.layers.push(Layer { opacity: 0.35, blend: Blend::Multiply, ..Layer::new("Yeux \"é\"") });
    d.active = 1;
    d.draw(mark(Tool::Blot, Some(shared.clone()), 120.0));
    let paper = Mark {
        settings: Settings { ink: Ink::Paper, ..Settings::default() },
        ..mark(Tool::Shape, None, 110.0)
    };
    d.draw(paper);
    d.layers.push(Layer { visible: false, locked: true, ..Layer::new("Hidden") });
    // The numbers of the marks are not always in a row.
    d.layers[0].marks.remove(0);
    d.layers[1].marks[0].maker = Some(7);
    d.clock = Clock { now: 0.0, length: 7.742 };
    let again = Again { at: 0.25, pace: 0.1, times: 4, fades: Some(0.2), pass: 3 };
    Arc::make_mut(&mut d.layers[0].marks[0].mark).again = Some(again);
    let turned = Placement::new(pt(9.3, 4.1), 1.37, 0.6, (true, false)).shifted(-3.3, 8.8);
    let moved = Arc::make_mut(&mut d.layers[1].marks[1].mark);
    (moved.place, moved.twin) = (Some(turned), Some(5));
    d.number_layers();
    d.scenes = vec![Scene { name: "Intro".into(), pads: vec![Pad::Layer(2), Pad::Group(9)] }];
    d.dials[2].links = vec![Link { from: 0.8, ..Link::new(Some(Pad::Layer(2)), Target::Size) }];
    d.dials[2].follows = Some(Follow { part: Part::Bass, reach: -0.3 });
    Project {
        drawing: d,
        place: Bounds { x0: -20.5, y0: 3.0, x1: 691.0, y1: 1268.25 },
        sheet: Some(Paper { name: "Reel".into(), width: 1080, height: 1920, density: 72 }),
        cue: None,
        versions: Vec::new(),
        hand: Hand {
            patches: vec![
                Stand { id: 7, name: Some("Veines".into()), patch: shared },
                Stand { id: 3, name: None, patch: Arc::new((PRESETS[9].make)()) },
            ],
            at: 1,
            playing: true,
            colour: [1, 2, 3],
            ..Hand::default()
        },
    }
}

fn picture(d: &Drawing) -> Vec<u8> {
    let view = View::sheet(d.paper, 1.0);
    Stage::still(d, &view, 300, 200).unwrap().data().to_vec()
}

#[test]
fn a_file_brings_the_same_drawing_back() {
    let p = project();
    let text = p.to_text(None);
    let back = Project::from_text(&text, None).unwrap();
    let (a, b) = (&p.drawing, &back.drawing);
    assert_eq!((a.seed, a.paper, a.active, a.clock), (b.seed, b.paper, b.active, b.clock));
    for (a, b) in a.layers.iter().zip(&b.layers) {
        assert_eq!((&a.name, a.visible, a.locked), (&b.name, b.visible, b.locked));
        assert_eq!((a.opacity, a.blend, a.marks.len()), (b.opacity, b.blend, b.marks.len()));
        for (a, b) in a.marks.iter().zip(&b.marks) {
            assert_eq!((a.id, a.maker, a.mark.settings), (b.id, b.maker, b.mark.settings));
            // To the last bit: chance would make something else of any other.
            assert_eq!((&a.mark.samples, a.mark.centre), (&b.mark.samples, b.mark.centre));
            assert_eq!(a.mark.again, b.mark.again);
            assert_eq!((a.mark.place, a.mark.twin), (b.mark.place, b.mark.twin));
            assert_eq!(a.mark.patch, b.mark.patch);
        }
    }
    assert_eq!(a.dials, b.dials);
    assert_eq!(picture(a), picture(b));
    assert_eq!((back.place, &back.sheet), (p.place, &p.sheet));
    assert_eq!((back.hand.playing, back.hand.colour), (true, [1, 2, 3]));
    assert_eq!((&back.hand.patches, back.hand.at), (&p.hand.patches, 1));
    // The patch that is shared is written once, and shared again.
    assert_eq!(text.matches("\"modules\"").count(), 2);
    let marked = b.layers[0].marks[0].mark.patch.as_ref().unwrap();
    assert!(Arc::ptr_eq(marked, &back.hand.patches[0].patch));
    // Saving what was opened gives the same file.
    assert_eq!(back.to_text(None), text);
}

fn cue_of(bars: u32) -> Cue {
    Cue { track: None, from: 12.5, tempo: 124.0, bars }
}

#[test]
fn music_is_found_where_it_went() {
    let root = std::env::temp_dir().join(format!("nigredo-project-{}", std::process::id()));
    let (old, new) = (root.join("old"), root.join("new"));
    std::fs::create_dir_all(old.join("music")).unwrap();
    std::fs::create_dir_all(old.join("video")).unwrap();
    let track = old.join("music/track.wav");
    std::fs::write(&track, "x").unwrap();
    let cue = Cue { track: Some(track.clone()), ..cue_of(8) };
    let p = Project { cue: Some(cue.clone()), ..project() };
    let file = old.join("video/clip.nigredo");
    p.save(&file).unwrap();
    assert_eq!(Project::open(&file).unwrap().cue, Some(cue));
    // Both move together.
    std::fs::rename(&old, &new).unwrap();
    let found = Project::open(&new.join("video/clip.nigredo")).unwrap().cue.unwrap();
    let found = std::fs::canonicalize(found.track.unwrap()).unwrap();
    assert_eq!(found, std::fs::canonicalize(new.join("music/track.wav")).unwrap());
    // Without its track, the file still says which one it was.
    std::fs::remove_file(new.join("music/track.wav")).unwrap();
    let lost = Project::open(&new.join("video/clip.nigredo")).unwrap().cue.unwrap();
    assert_eq!((lost.track, lost.bars), (Some(track.clone()), 8));
    // Saved so, then put beside the file, it is found again.
    let p = Project { cue: Some(Cue { track: Some(track.clone()), ..cue_of(8) }), ..project() };
    p.save(&new.join("video/clip.nigredo")).unwrap();
    std::fs::write(new.join("video/track.wav"), "x").unwrap();
    let found = Project::open(&new.join("video/clip.nigredo")).unwrap().cue.unwrap();
    assert_eq!(found.track, Some(new.join("video/track.wav")));
    std::fs::remove_file(new.join("video/track.wav")).unwrap();
    // Nothing else is left behind.
    assert_eq!(std::fs::read_dir(new.join("video")).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bad_files_are_refused_or_repaired() {
    for text in ["", "{}", "[1, 2]", "{\"nigredo\": 1}", "{\"nigredo\": \"a\"}"] {
        assert!(Project::from_text(text, None).is_err(), "{text}");
    }
    let newer = Project::from_text("{\"nigredo\": 99}", None).unwrap_err();
    assert!(newer.contains("newer"), "{newer}");
    assert!(Project::open(Path::new("/nowhere/at/all.nigredo")).is_err());

    // A file of the first version, which knew one patch.
    let first = r#"{"nigredo":1,"seed":4,"paper":[9,9,9],"layers":[],"place":[0,0,9,9],"patches":[
        {"modules":[{"id":0,"kind":"Hand","off":false,"knobs":[],"switches":[]}],"cables":[]}],
        "hand":{"settings":{},"colour":[5,5,5],"patch":0,"playing":true}}"#;
    let hand = Project::from_text(first, None).unwrap().hand;
    assert!(hand.patches.len() == 1 && hand.at == 0 && hand.playing);

    // The least there can be.
    let least = r#"{"nigredo":1,"seed":4,"paper":[9,9,9],"layers":[],"place":[0,0,0,0]}"#;
    let p = Project::from_text(least, None).unwrap();
    assert!(p.drawing.layers.len() == 1 && p.drawing.is_empty() && p.place.x1 > 100.0);

    // Values that would freeze the program, and a patch that is not there.
    let wild = r#"{"nigredo":1,"seed":4,"paper":[9,9,9],"active":7,"length":0,"later":true,
        "place":[0,0,300,200],"layers":[{"name":"a","opacity":9,"marks":[{"id":3,"patch":5,
        "centre":[1e30,0],"settings":{"tool":"Web","size":1e9,"folds":4000000,"echoes":900000},
        "samples":[[10,10,0,null,0],[1e20,5,1,0.5,0],[90,60,1,7,0]]}]}]}"#;
    let p = Project::from_text(wild, None).unwrap();
    let layer = &p.drawing.layers[0];
    let mark = &layer.marks[0].mark;
    assert_eq!((layer.opacity, p.drawing.active, mark.samples.len()), (1.0, 0, 2));
    assert!(mark.settings.size <= 200.0 && mark.settings.folds <= 16 && mark.settings.echoes <= 8);
    assert!(mark.patch.is_none() && p.drawing.clock.length >= 0.5);
    picture(&p.drawing);
}

#[test]
fn a_failed_save_leaves_the_file_as_it_was() {
    let dir = std::env::temp_dir().join(format!("nigredo-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("a.nigredo");
    let p = project();
    p.save(&file).unwrap();
    p.save(&file).unwrap();
    assert!(p.save(&dir.join("missing/a.nigredo")).is_err());
    // A folder cannot be replaced by a file.
    std::fs::create_dir(dir.join("b.nigredo")).unwrap();
    assert!(p.save(&dir.join("b.nigredo")).is_err());
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_keeps_the_times_of_the_layers() {
    use nigredo::{Clip, Lane, Side, Target, Transition, Way};
    let mut p = project();
    let enter = Transition { way: Way::Wipe, seconds: 0.5, side: Side::Up };
    let clips = vec![Clip { enter, ..Clip::new(0.5, 2.0) }, Clip::new(3.0, 4.0)];
    let knob = Target::Knob { kind: nigredo::patch::Kind::Ink, nth: 0, knob: 1 };
    p.drawing.layers[0].clips = Some(clips.clone());
    p.drawing.layers[1].lanes = vec![
        Lane { target: knob, points: vec![(0.0, 0.25), (1.0, 1.0)] },
        Lane { target: Target::Opacity, points: vec![(2.0, 0.5)] },
    ];
    let text = p.to_text(None);
    let back = Project::from_text(&text, None).unwrap().drawing;
    assert_eq!(back.layers[0].clips, Some(clips));
    assert_eq!(back.layers[1].lanes, p.drawing.layers[1].lanes);
    assert_eq!(back.layers[2].clips, None);
    // What cannot be is put right.
    let odd = text.replace("\"to\":2.0", "\"to\":3.5").replace("[1.0,1.0]", "[1.0,9.0]");
    assert_ne!(odd, text);
    let odd = Project::from_text(&odd, None).unwrap().drawing;
    assert_eq!(odd.layers[0].clips.as_ref().unwrap().len(), 1);
    assert_eq!(odd.layers[1].lanes[0].points[1], (1.0, 1.0));
}

#[test]
fn groups_and_effects_come_back_and_are_repaired() {
    let mut p = project();
    let d = &mut p.drawing;
    let glow = number(&[], Effect::new(Filter::Bloom).with(&[70.0, 12.0]));
    let group = Group {
        id: 4,
        name: "Sky".into(),
        visible: false,
        folded: true,
        opacity: 0.5,
        blend: Blend::Screen,
        effects: vec![glow.clone()],
    };
    d.groups = vec![group.clone()];
    d.effects = vec![Effect { off: true, ..glow.clone() }];
    d.layers[0].group = Some(4);
    d.layers[0].effects = vec![glow.clone()];
    let text = p.to_text(None);
    let back = Project::from_text(&text, None).unwrap().drawing;
    assert_eq!(back.groups, [group]);
    assert_eq!(back.effects, p.drawing.effects);
    assert_eq!(back.layers[0].effects, [glow]);
    assert_eq!(back.layers[0].group, Some(4));

    // What a hand may have broken in the file.
    let mut file: serde_json::Value = serde_json::from_str(&text).unwrap();
    let list = &mut file["layers"][0]["effects"];
    list[0]["knobs"] = serde_json::json!([9.0]);
    let twin = list[0].clone();
    list.as_array_mut().unwrap().push(twin);
    file["layers"][0]["group"] = 77.into();
    let back = Project::from_text(&file.to_string(), None).unwrap().drawing;
    let list = &back.layers[0].effects;
    assert_ne!(list[0].id, list[1].id);
    assert_eq!(list[0].knobs.len(), 4);
    assert_eq!(list[0].knobs[0], 1.0);
    assert_eq!(back.layers[0].group, None);
    assert!(back.groups.is_empty());
}

#[test]
fn versions_come_back_and_share_their_marks() {
    let mut p = project();
    let before = Arc::new(p.drawing.clone());
    // One mark goes, one comes, one changes, and the layers change places.
    let d = &mut p.drawing;
    let gone = d.layers[1].marks.remove(1);
    d.draw(mark(Tool::Web, None, 40.0));
    Arc::make_mut(&mut d.layers[0].marks[0].mark).settings.size = 5.0;
    d.layers.swap(0, 1);
    let version = |name: &str, kept, drawing| Version { name: name.into(), time: 9, kept, drawing };
    p.versions = vec![
        version("Before", true, before.clone()),
        version("Aside", false, before.clone()),
        version("After", true, Arc::new(p.drawing.clone())),
    ];
    let text = p.to_text(None);
    let back = Project::from_text(&text, None).unwrap();
    let names: Vec<&str> = back.versions.iter().map(|v| &v.name[..]).collect();
    assert_eq!(names, ["Before", "After"], "what nobody asked for is not saved");
    let then = &back.versions[0].drawing;
    assert_eq!((then.seed, then.paper, then.active), (before.seed, before.paper, before.active));
    assert!(before.layers.iter().zip(&then.layers).all(|(a, b)| {
        let ids = |l: &Layer| l.marks.iter().map(|p| (p.id, p.maker)).collect::<Vec<_>>();
        ids(a) == ids(b) && a.name == b.name && a.opacity == b.opacity
    }));
    assert_eq!(then.layers[1].marks[1].id, gone.id);
    assert_eq!(then.layers[0].marks[0].mark.settings.size, 17.3);
    // The same marks are the same in memory too, and only written once.
    let now = &back.drawing.layers[0].marks[0].mark;
    assert!(Arc::ptr_eq(now, &then.layers[1].marks[0].mark));
    let file: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file["former"].as_array().unwrap().len(), 2);

    // A file that lost some of them still opens.
    let mut file = file;
    file.as_object_mut().unwrap().remove("former");
    assert_eq!(Project::from_text(&file.to_string(), None).unwrap().versions.len(), 2);
}
