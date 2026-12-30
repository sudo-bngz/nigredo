use std::sync::Arc;

use nigredo::export::{self, Area, Format, Motion, Options};
use nigredo::film::Stage;
use nigredo::geometry::pt;
use nigredo::render::View;
use nigredo::{Blend, Clock, Drawing, Ink, Layer, Mark, Sample, Settings, Tool};

const RED: [u8; 3] = [200, 0, 0];
const BLUE: [u8; 3] = [0, 0, 200];

/// A thick band across the sheet.
fn band(ink: Ink, y: f32, start: f32) -> Mark {
    let samples = (0..60)
        .map(|i| Sample {
            at: pt(10.0 + i as f32 * 3.0, y),
            time: start + i as f32 * 0.01,
            pressure: Some(0.6),
            sound: 0.0,
        })
        .collect();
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

/// A red band, and a layer above with a blue one that crosses it.
fn two() -> Drawing {
    let mut d = Drawing::with_seed(9);
    d.draw(band(Ink::Colour(RED), 90.0, 0.0));
    d.layers.push(Layer::new("Top"));
    d.active = 1;
    d.draw(band(Ink::Colour(BLUE), 110.0, 1.0));
    d
}

fn picture(d: &Drawing) -> tiny_skia::Pixmap {
    Stage::still(d, &View::sheet(d.paper, 1.0), 200, 200).unwrap()
}

/// The colour in the middle, where both bands are.
fn middle(d: &Drawing) -> [u8; 3] {
    let p = picture(d).pixel(100, 100).unwrap();
    [p.red(), p.green(), p.blue()]
}

#[test]
fn layers_lie_on_one_another() {
    let mut d = two();
    assert_eq!(middle(&d), BLUE);
    d.layers[1].visible = false;
    assert_eq!(middle(&d), RED);
    assert_eq!(d.shapes().count(), 1);
    d.layers[1].visible = true;
    d.layers.swap(0, 1);
    assert_eq!(middle(&d), RED);
    d.layers.swap(0, 1);
    d.layers[1].opacity = 0.5;
    let [r, _, b] = middle(&d);
    assert!((95..105).contains(&r) && (95..105).contains(&b), "{r} {b}");
    d.layers[1].opacity = 1.0;
    for (blend, expected) in [
        (Blend::Multiply, [0, 0, 0]),
        (Blend::Screen, [200, 0, 200]),
        (Blend::Lighten, [200, 0, 200]),
        (Blend::Darken, [0, 0, 0]),
        (Blend::Difference, [200, 0, 200]),
    ] {
        d.layers[1].blend = blend;
        let found = middle(&d);
        assert!(found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 3), "{blend:?} {found:?}");
    }
}

#[test]
fn paper_ink_only_erases_its_own_layer() {
    let mut d = two();
    d.draw(band(Ink::Paper, 110.0, 2.0));
    assert_eq!(middle(&d), RED);
    // On the first layer it shows the paper.
    d.active = 0;
    d.draw(band(Ink::Paper, 90.0, 3.0));
    assert_eq!(middle(&d), [255; 3]);
}

#[test]
fn a_mark_stays_itself_when_others_go() {
    let mut d = Drawing::with_seed(9);
    let wild = |y| Mark {
        settings: Settings { tool: Tool::Blot, size: 20.0, chaos: 1.0, ..Settings::default() },
        ..band(Ink::Paper, y, 0.0)
    };
    (0..3).for_each(|i| d.draw(wild(50.0 + i as f32 * 40.0)));
    let last = |d: &Drawing| {
        let p = d.placed().last().unwrap();
        p.mark.expand_at(d.scene(d.clock), p.id)
    };
    let before = last(&d);
    d.layers[0].marks.remove(0);
    assert_eq!(last(&d), before);
    // A copy of a layer is the same drawing.
    let copy = d.layers[0].clone();
    d.layers.push(copy);
    assert_eq!(last(&d), before);
    assert_eq!(d.next_id(), 3);
}

#[test]
fn a_film_and_a_replay_know_the_layers() {
    let mut d = two();
    // One that moves, in the middle, and something for every kind of plate.
    d.layers.insert(1, Layer::new("Moves"));
    d.active = 1;
    let bent = Settings { bend: 0.4, ..band(Ink::Paper, 0.0, 0.0).settings };
    let green = Ink::Colour([0, 160, 60]);
    d.draw(Mark { settings: Settings { ink: green, ..bent }, ..band(green, 100.0, 2.0) });
    d.layers[1].blend = Blend::Multiply;
    d.layers[2].opacity = 0.7;
    d.draw(band(Ink::Paper, 60.0, 3.0));
    let view = View::sheet(d.paper, 1.0);
    let clock = Clock { now: 1.3, length: 4.0 };
    let whole = Stage::still(&Drawing { clock, ..d.clone() }, &view, 200, 200).unwrap();
    for (live, active) in [(false, 0), (true, 0), (true, 1), (true, 2)] {
        let d = Arc::new(Drawing { active, ..d.clone() });
        let frame = Stage::new(d, view, 200, 200, live).unwrap().frame(clock, None);
        let far = frame.data().iter().zip(whole.data()).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far.unwrap() < 4, "live {live}, active {active}: {far:?}");
    }
    // The replay ends on the finished drawing.
    d.layers[1].visible = false;
    let still = picture(&d);
    for alive in [false, true] {
        let motion = Motion::Replay { seconds: 1.0, rate: 5, hold: 1.0, alive };
        let o =
            Options { format: Format::Gif, width: 200, height: 200, motion, ..Options::default() };
        let source = export::area(&d, (200.0, 200.0), Area::Sheet);
        let bytes = export::encode(&d, source, &o, &mut |_| true).unwrap();
        let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap();
        let frames = image::AnimationDecoder::into_frames(decoder).collect_frames().unwrap();
        let last = frames.last().unwrap().buffer();
        let far = last.as_raw().iter().zip(still.data()).filter(|(a, b)| a.abs_diff(**b) > 24);
        assert!(far.count() < 400, "alive {alive}");
    }
}

#[test]
fn outlines_keep_the_layers() {
    let mut d = two();
    d.layers[1].name = "Eyes & <mouth>".into();
    d.layers[1].opacity = 0.5;
    d.layers[1].blend = Blend::Multiply;
    d.draw(band(Ink::Paper, 110.0, 2.0));
    d.layers.push(Layer { visible: false, ..Layer::new("Hidden") });
    let source = export::area(&d, (200.0, 200.0), Area::Sheet);
    let made = |format| {
        let o = Options { format, width: 200, height: 200, ..Options::default() };
        export::encode(&d, source, &o, &mut |_| true).unwrap()
    };
    let svg = String::from_utf8(made(Format::Svg)).unwrap();
    assert!(
        svg.contains("inkscape:label=\"Eyes &amp; &lt;mouth>\" opacity=\"0.50\""),
        "{svg:.900}"
    );
    assert!(svg.contains("mix-blend-mode:multiply") && !svg.contains("Hidden"));
    assert_eq!(svg.matches("<mask").count(), 1);
    assert!(made(Format::Pdf).starts_with(b"%PDF-"));
}

#[test]
fn a_mark_is_found_under_the_point() {
    let mut d = two();
    d.draw(band(Ink::Paper, 170.0, 2.0));
    let found = |x, y| {
        let hit = |p: &&nigredo::Placed| d.touches(&d.layers[0], p, pt(x, y));
        d.placed().filter(hit).map(|p| p.id).collect::<Vec<_>>()
    };
    assert_eq!(found(100.0, 100.0), [0, 1]);
    assert_eq!(found(100.0, 75.0), [0]);
    // Paper ink is a mark too, though it has no colour of its own.
    assert_eq!(found(100.0, 170.0), [2]);
    assert!(found(100.0, 20.0).is_empty());
    let b = d.bounds(&d.layers[0], d.placed().next().unwrap()).unwrap();
    assert!(b.x0 < 15.0 && b.x1 > 180.0 && b.y0 < 90.0 && b.y1 > 90.0);
}
