//! Draws every preset with the same gesture, at one moment of the film.
//! `cargo run --release --example presets -- docs/presets.png`

use std::f32::consts::PI;
use std::sync::Arc;

use nigredo::export::{Area, Options};
use nigredo::geometry::pt;
use nigredo::patch::PRESETS;
use nigredo::track::{Excerpt, Track};
use nigredo::{Clock, Drawing, Mark, Sample, Settings, export};

const CELL: f32 = 300.0;
const COLUMNS: usize = 8;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "presets.png".into());
    let now = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.05);
    let groove = Track::groove();
    let mut drawing = Drawing::with_seed(7);
    drawing.clock = Clock { now, length: groove.seconds() };
    drawing.excerpt = Some(Excerpt { track: Arc::new(groove), from: 0.0, every: None });
    for (i, preset) in PRESETS.iter().enumerate() {
        let cell = |i: usize| i as f32 * CELL + CELL / 2.0;
        let centre = pt(cell(i % COLUMNS), cell(i / COLUMNS));
        let samples = (0..=100)
            .map(|i| {
                let t = i as f32 / 100.0;
                let at = pt(centre.x + (t * 5.0 - 0.7).sin() * 80.0, centre.y - 75.0 + 140.0 * t);
                let pressure = Some((t * PI).sin().max(0.05));
                Sample { at, time: t * 1.6, pressure, sound: 0.0 }
            })
            .collect();
        let patch = Some(Arc::new((preset.make)()));
        drawing.draw(Mark {
            settings: Settings::default(),
            patch,
            samples,
            centre,
            again: None,
            place: None,
            twin: None,
            import: None,
        });
    }
    let sheet = (COLUMNS as f32 * CELL, PRESETS.len().div_ceil(COLUMNS) as f32 * CELL);
    let (width, height) = (sheet.0 as u32 * 2 / 3, sheet.1 as u32 * 2 / 3);
    let options = Options { width, height, ..Options::default() };
    let source = export::area(&drawing, sheet, Area::Sheet);
    let bytes = export::encode(&drawing, source, &options, &mut |_| true)
        .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    std::fs::write(out, bytes)
}
