use nigredo::geometry::{Station, pt, simplify, space_evenly};
use nigredo::{Drawing, Ink, Mark, Mirror, Sample, Settings, Shape, Tool, export, render};

const TOOLS: [Tool; 10] = [
    Tool::Shape,
    Tool::Speed,
    Tool::Ink,
    Tool::Blot,
    Tool::Shard,
    Tool::Type,
    Tool::Web,
    Tool::Roots,
    Tool::Bristle,
    Tool::Mic,
];
const WHITE: [u8; 3] = [255; 3];

fn loop_mark(tool: Tool, samples: usize) -> Mark {
    let samples = (0..samples)
        .map(|i| {
            let a = i as f32 * 0.05;
            Sample {
                at: pt(100.0 + a.cos() * 50.0, 100.0 + a.sin() * 50.0),
                time: i as f32 * 0.01,
                pressure: Some(0.5),
                sound: 0.4,
            }
        })
        .collect();
    let settings = Settings { tool, chaos: 0.6, ..Settings::default() };
    Mark { settings, samples, centre: pt(150.0, 150.0) }
}

fn shapes(mark: &Mark, seed: u64) -> Vec<Shape> {
    mark.expand(seed, 0)
}

#[test]
fn a_seed_decides_everything() {
    for tool in TOOLS {
        let mark = loop_mark(tool, 80);
        assert_eq!(shapes(&mark, 1), shapes(&mark, 1), "{tool:?}");
        assert_ne!(shapes(&mark, 1), shapes(&mark, 2), "{tool:?}");
        assert_ne!(mark.expand(1, 0), mark.expand(1, 1), "{tool:?}");
    }
}

#[test]
fn what_is_drawn_holds_still_while_the_hand_moves_on() {
    for tool in [Tool::Blot, Tool::Shard, Tool::Type, Tool::Web] {
        let (short, long) = (loop_mark(tool, 120), loop_mark(tool, 160));
        let (short, long) = (shapes(&short, 3), shapes(&long, 3));
        // The tip may still move: smoothing reaches one sample back, and the
        // last knot of a web may be half tied.
        let settled = short.len() - 2;
        assert!(settled > 3 && long.len() > short.len(), "{tool:?}");
        assert_eq!(short[..settled], long[..settled], "{tool:?}");
    }
}

#[test]
fn a_single_tap_never_fails() {
    for tool in TOOLS {
        // One point has no inside and no length: only stamps can leave a trace.
        let stamps = matches!(tool, Tool::Ink | Tool::Blot | Tool::Shard | Tool::Type);
        assert_eq!(!shapes(&loop_mark(tool, 1), 1).is_empty(), stamps, "{tool:?}");
        assert!(loop_mark(tool, 0).expand(1, 0).is_empty(), "{tool:?}");
    }
}

#[test]
fn mirrors_reflect_around_the_centre() {
    let mut mark = loop_mark(Tool::Ink, 40);
    mark.settings.mirror = Mirror::Both;
    let all = shapes(&mark, 1);
    assert_eq!(all.len(), 4);
    let first = |s: &Shape| s.contours[0].points[0];
    let (a, d) = (first(&all[0]), first(&all[3]));
    assert!((a.x + d.x - 300.0).abs() < 1e-3 && (a.y + d.y - 300.0).abs() < 1e-3);
}

#[test]
fn an_ink_line_has_no_holes_where_it_overlaps() {
    let mut mark = loop_mark(Tool::Ink, 200);
    mark.settings.chaos = 0.0;
    mark.settings.size = 40.0;
    let mut pixmap = render::paper(200, 200, WHITE).unwrap();
    render::draw(&mut pixmap, &shapes(&mark, 1), WHITE, 1.0);
    for i in 0..60 {
        let a = i as f32 * 0.1;
        let (x, y) = (100.0 + a.cos() * 50.0, 100.0 + a.sin() * 50.0);
        assert_eq!(pixmap.pixel(x as u32, y as u32).unwrap().red(), 0, "hole at {x},{y}");
    }
    assert_eq!(pixmap.pixel(100, 100).unwrap().red(), 255);
}

#[test]
fn shapes_stay_inside_their_bounds() {
    for tool in TOOLS {
        for line in [None, Some(6.0)] {
            let mut mark = loop_mark(tool, 80);
            mark.settings.line = line;
            for s in shapes(&mark, 5) {
                let b = s.bounds().unwrap();
                let mut pixmap = render::paper(200, 200, WHITE).unwrap();
                render::draw(&mut pixmap, std::slice::from_ref(&s), WHITE, 1.0);
                for (i, p) in pixmap.pixels().iter().enumerate() {
                    let (x, y) = ((i % 200) as f32, (i / 200) as f32);
                    let inside = x + 1.0 >= b.x0 && x <= b.x1 && y + 1.0 >= b.y0 && y <= b.y1;
                    assert!(inside || p.red() == 255, "{tool:?} spills at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn stations_are_evenly_spaced_across_corners() {
    let trail =
        [(0.0, 0.0), (7.0, 0.0), (7.0, 8.0)].map(|(x, y)| Station { at: pt(x, y), weight: 1.0 });
    let at: Vec<_> = space_evenly(&trail, 5.0).iter().map(|s| (s.at.x, s.at.y)).collect();
    assert_eq!(at, [(0.0, 0.0), (5.0, 0.0), (7.0, 3.0), (7.0, 8.0)]);
}

#[test]
fn simplifying_keeps_a_change_of_width() {
    let line = |w: f32| {
        [(0.0, 0.5), (5.0, w), (10.0, 0.5)].map(|(x, weight)| Station { at: pt(x, 0.0), weight })
    };
    assert_eq!(simplify(&line(0.5), 10.0, 0.1).len(), 2);
    assert_eq!(simplify(&line(1.0), 10.0, 0.1).len(), 3);
}

#[test]
fn exports_are_complete_and_never_overwrite() {
    let mut drawing = Drawing::with_seed(42);
    let mut mark = loop_mark(Tool::Blot, 40);
    mark.settings.ink = Ink::Paper;
    drawing.marks.push(mark);
    let svg = export::svg(&drawing, (200.0, 100.0));
    assert!(svg.contains("viewBox=\"0 0 200 100\"") && svg.contains("seed 42"));
    assert_eq!(svg.matches("<path").count(), drawing.shapes().count());
    assert!(!svg.contains("NaN") && !svg.contains("inf"));

    let dir = std::env::temp_dir().join(format!("nigredo-test-{}", std::process::id()));
    let a = export::save(&drawing, (200.0, 100.0), &dir).unwrap();
    let b = export::save(&drawing, (200.0, 100.0), &dir).unwrap();
    assert_ne!(a, b);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_line_is_left_open_and_a_filled_shape_is_closed() {
    for tool in [Tool::Shape, Tool::Speed, Tool::Mic] {
        let mut mark = loop_mark(tool, 40);
        assert!(shapes(&mark, 1)[0].contours[0].closed);
        mark.settings.line = Some(2.0);
        assert!(!shapes(&mark, 1)[0].contours[0].closed);
    }
}

#[test]
fn a_faster_hand_throws_further() {
    // Straight to the right: the throw only adds to the width.
    let reach = |step: f32| {
        let mut mark = loop_mark(Tool::Speed, 40);
        mark.settings.chaos = 0.0;
        for (i, s) in mark.samples.iter_mut().enumerate() {
            s.at = pt(i as f32 * 5.0, (i % 2) as f32);
            s.time = i as f32 * step;
        }
        shapes(&mark, 1)[0].bounds().unwrap().x1
    };
    assert!(reach(0.01) > reach(0.04) + 15.0);
}

#[test]
fn colour_drift_changes_colours_and_nothing_else() {
    let mut mark = loop_mark(Tool::Blot, 80);
    mark.settings.ink = Ink::Colour([120, 160, 90]);
    let plain = shapes(&mark, 1);
    mark.settings.drift = 0.5;
    let drifted = shapes(&mark, 1);
    assert!(plain.iter().zip(&drifted).all(|(a, b)| a.contours == b.contours));
    assert!(plain.iter().zip(&drifted).any(|(a, b)| a.ink != b.ink));
}

#[test]
fn paper_ink_follows_the_paper() {
    let mut drawing = Drawing::with_seed(1);
    let mut mark = loop_mark(Tool::Ink, 40);
    mark.settings.ink = Ink::Paper;
    drawing.marks.push(mark);
    drawing.paper = [1, 2, 3];
    assert_eq!(export::svg(&drawing, (200.0, 200.0)).matches("#010203").count(), 2);
}

#[test]
fn sound_swells_the_line_and_silence_thins_it() {
    let width = |sound: f32| {
        let mut mark = loop_mark(Tool::Ink, 2);
        mark.settings.sound = 1.0;
        mark.settings.chaos = 0.0;
        mark.samples.iter_mut().for_each(|s| s.sound = sound);
        let b = shapes(&mark, 1)[0].bounds().unwrap();
        b.x1 - b.x0
    };
    assert!(width(0.0) < 5.0 && width(0.9) > 15.0);
}

#[test]
fn folds_echoes_and_mirrors_multiply() {
    let mut mark = loop_mark(Tool::Shape, 40);
    mark.settings.mirror = Mirror::Both;
    mark.settings.folds = 3;
    mark.settings.echoes = 2;
    let all = shapes(&mark, 1);
    assert_eq!(all.len(), 4 * 3 * 3);
    // The mark itself comes after its echoes, at full strength and in place.
    mark.settings = Settings { mirror: Mirror::Off, folds: 1, echoes: 0, ..mark.settings };
    let (alone, kept) = (&shapes(&mark, 1)[0], &all[24]);
    assert_eq!(kept.opacity, 1.0);
    let (a, b) = (alone.contours[0].points[5], kept.contours[0].points[5]);
    assert!(a.distance(b) < 1e-3);
}

#[test]
fn a_glitch_slides_slices_and_keeps_heights() {
    for tool in TOOLS {
        let mut mark = loop_mark(tool, 80);
        let plain = shapes(&mark, 4);
        mark.settings.glitch = 1.0;
        let cut = shapes(&mark, 4);
        assert_eq!(plain.len(), cut.len());
        assert_ne!(plain, cut, "{tool:?}");
        for c in cut.iter().flat_map(|s| &s.contours) {
            assert!(!c.smooth && c.points.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        }
        let height = |s: &Shape| {
            let b = s.bounds().unwrap();
            b.y1 - b.y0
        };
        assert!(plain.iter().zip(&cut).all(|(a, b)| height(b) <= height(a) + 0.1), "{tool:?}");
    }
}

#[test]
fn a_fade_reaches_the_svg() {
    let mut drawing = Drawing::with_seed(1);
    let mut mark = loop_mark(Tool::Blot, 40);
    mark.settings.fade = 0.8;
    drawing.marks.push(mark);
    let svg = export::svg(&drawing, (200.0, 200.0));
    assert_eq!(svg.matches("<linearGradient").count(), drawing.shapes().count());
    assert!(svg.contains("fill=\"url(#f0)\""));
}

#[test]
fn drawing_in_bands_leaves_no_seam() {
    // One tall shape, large enough in points to be drawn in parallel.
    let mut mark = loop_mark(Tool::Ink, 200);
    mark.settings.chaos = 0.0;
    mark.settings.size = 40.0;
    mark.settings.opacity = 0.5;
    let shapes = shapes(&mark, 1);
    let mut pixmap = render::paper(400, 400, WHITE).unwrap();
    render::draw(&mut pixmap, &shapes, WHITE, 2.0);
    // Straight down the left side of the ring, across the bands at 128 and 192.
    let column: Vec<u8> = (190..=210).map(|y| pixmap.pixel(100, y).unwrap().red()).collect();
    assert!(column.iter().all(|&v| v == column[0] && v < 200), "{column:?}");
}
