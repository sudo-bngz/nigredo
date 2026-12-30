//! Draws the tools with made-up gestures.
//! `cargo run --release --example sheet -- 7 docs/sheet.png`

use nigredo::export::{Area, Options};
use nigredo::geometry::pt;
use nigredo::{Drawing, Mark, Sample, Settings, Tool, export};

fn gesture(steps: usize, at: impl Fn(f32) -> (f32, f32)) -> Vec<Sample> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let (x, y) = at(t);
            // The pen lands and lifts softly.
            let pressure = Some((t * std::f32::consts::PI).sin().max(0.05));
            // A slow tremolo stands in for the microphone.
            let sound = (t * 40.0).sin().abs() * (t * std::f32::consts::PI).sin();
            Sample { at: pt(x, y), time: t, pressure, sound }
        })
        .collect()
}

/// One cell of the sheet.
const CELL: f32 = 300.0;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let seed = args.next().and_then(|s| s.parse().ok()).unwrap_or(7);
    let out = args.next().unwrap_or_else(|| "sheet.png".into());

    let plain = Settings { size: 24.0, chaos: 0.45, ..Settings::default() };
    let tool = |tool| Settings { tool, ..plain };
    let line = |s: Settings| Settings { line: Some(1.6), ..s };
    // Two rows of tools, then a row of affects.
    let cells = [
        tool(Tool::Shape),
        line(tool(Tool::Speed)),
        tool(Tool::Ink),
        tool(Tool::Blot),
        tool(Tool::Shard),
        tool(Tool::Type),
        tool(Tool::Web),
        tool(Tool::Roots),
        tool(Tool::Bristle),
        line(tool(Tool::Mic)),
        Settings { folds: 6, size: 10.0, ..tool(Tool::Ink) },
        Settings { echoes: 6, ..line(tool(Tool::Shape)) },
        Settings { bend: 0.6, ..tool(Tool::Bristle) },
        Settings { glitch: 0.5, ..tool(Tool::Shape) },
        Settings { fade: 1.0, ..tool(Tool::Blot) },
    ];

    let mut drawing = Drawing::with_seed(seed);
    for (i, settings) in cells.into_iter().enumerate() {
        let centre = pt((i % 5) as f32 * CELL + 150.0, (i / 5) as f32 * CELL + 150.0);
        // A folded mark covers the whole cell, so its gesture stays on one side.
        let (wide, shift) = if settings.folds > 1 { (0.45, 45.0) } else { (1.0, 0.0) };
        let samples = gesture(90, |t| {
            let a = t * 5.2 - 0.6;
            let x = a.sin() * 85.0 * wide + shift;
            (centre.x + x, centre.y - 95.0 * wide + 190.0 * wide * t + (a * 2.0).cos() * 18.0)
        });
        drawing.draw(Mark {
            settings,
            patch: None,
            samples,
            centre,
            again: None,
            place: None,
            twin: None,
            import: None,
        });
    }
    let sheet = (5.0 * CELL, 3.0 * CELL);
    let options = Options { width: 3000, height: 1800, ..Options::default() };
    let source = export::area(&drawing, sheet, Area::Sheet);
    let png = export::encode(&drawing, source, &options, &mut |_| true)
        .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    std::fs::write(out, png)
}
