//! How long the frames of heavy films take, preset by preset.
//!
//! `cargo run --release --example speed [marks]`. The last column stands for the
//! pictures: a change that only saves time leaves it as it was.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use nigredo::film::{Stage, expand};
use nigredo::geometry::pt;
use nigredo::layer::Layer;
use nigredo::patch::{PRESETS, Patch};
use nigredo::render::View;
use nigredo::{Clock, Drawing, Ink, Mark, Sample, Settings};

const SIZE: [u32; 2] = [2400, 1500];

const CLOCKS: [Clock; 3] = [
    Clock { now: 0.7, length: 8.0 },
    Clock { now: 2.9, length: 8.0 },
    Clock { now: 5.3, length: 8.0 },
];

fn main() {
    let count = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(30);
    let only = std::env::args().nth(2);
    println!("{:<20}{:>9}{:>9}{:>11}{:>11}  picture", "", "shapes", "points", "shapes", "frame");
    let find = |name: &str| PRESETS.iter().find(|p| p.name == name).map(|p| Arc::new((p.make)()));
    let mut all = Vec::new();
    for preset in PRESETS {
        let patch = Arc::new((preset.make)());
        if patch.moves() && only.as_deref().is_none_or(|o| o == preset.name) {
            all.push(time(preset.name, (0..count).map(|_| patch.clone()).collect(), false));
        }
    }
    if only.is_none() {
        println!("mean {:.1} ms", all.iter().sum::<f64>() / all.len() as f64);
        // Something that moves under many that are still, and in layers.
        if let (Some(moving), Some(still)) = (find("Snake"), find("Cathedral")) {
            let marks = |n: usize| -> Vec<_> {
                (0..count)
                    .map(|i| if i % n == 0 { moving.clone() } else { still.clone() })
                    .collect()
            };
            time("One under others", marks(count), false);
            time("One in ten", marks(10), false);
            time("In four layers", marks(10), true);
        }
    }
}

/// Films these marks and prints how long a frame takes, in milliseconds.
fn time(name: &str, patches: Vec<Arc<Patch>>, layers: bool) -> f64 {
    let mut drawing = Drawing::with_seed(7);
    let each = patches.len().div_ceil(4);
    for (i, patch) in patches.into_iter().enumerate() {
        if layers && i > 0 && i % each == 0 {
            drawing.layers.push(Layer { opacity: 0.8, ..Layer::new("Another") });
            drawing.active += 1;
        }
        drawing.draw(mark(i, patch));
    }
    let drawing = Arc::new(drawing);
    let marks: Vec<_> = drawing.placed().cloned().collect();
    let start = Instant::now();
    let shapes = CLOCKS.map(|c| expand(&drawing, &marks, c));
    let expanded = start.elapsed().as_secs_f64() / 3.0 * 1e3;
    let points: usize = shapes[0].iter().flat_map(|s| &s.contours).map(|c| c.points.len()).sum();

    let view = View::sheet(drawing.paper, 2.0);
    let Some(stage) = Stage::new(drawing, view, SIZE[0], SIZE[1], true) else {
        return 0.0;
    };
    let start = Instant::now();
    let frames = CLOCKS.map(|c| stage.frame(c, None));
    let whole = start.elapsed().as_secs_f64() / 3.0 * 1e3;
    let mut hasher = DefaultHasher::new();
    frames.iter().for_each(|f| f.data().hash(&mut hasher));
    let (count, picture) = (shapes[0].len(), hasher.finish());
    println!("{name:<20}{count:>9}{points:>9}{expanded:>9.1}ms{whole:>9.1}ms  {picture:016x}");
    whole
}

/// A wave of the hand, each at another place.
fn mark(i: usize, patch: Arc<Patch>) -> Mark {
    let (x, y) = (60.0 + (i * 211 % 800) as f32, 80.0 + (i * 137 % 580) as f32);
    let samples = (0..60)
        .map(|k| {
            let t = k as f32 / 60.0;
            Sample {
                at: pt(x + t * 300.0, y + (t * 9.0 + i as f32).sin() * 50.0),
                time: t,
                pressure: None,
                sound: 0.4,
            }
        })
        .collect();
    let ink = Ink::Colour([(i * 37 % 256) as u8, 40, 120]);
    let settings = Settings { ink, size: 24.0, opacity: 0.8, ..Settings::default() };
    Mark {
        settings,
        patch: Some(patch),
        samples,
        centre: pt(600.0, 375.0),
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}
