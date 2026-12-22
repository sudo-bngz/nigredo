//! Draws the tools with made-up gestures.
//! `cargo run --release --example sheet -- 7 docs/sheet.png`

use nigredo::geometry::pt;
use nigredo::{Drawing, Mark, Mirror, Sample, Settings, Tool, export};

fn gesture(steps: usize, at: impl Fn(f32) -> (f32, f32)) -> Vec<Sample> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let (x, y) = at(t);
            // The pen lands and lifts softly.
            let pressure = Some((t * std::f32::consts::PI).sin().max(0.05));
            Sample { at: pt(x, y), time: t, pressure }
        })
        .collect()
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let seed = args.next().and_then(|s| s.parse().ok()).unwrap_or(7);
    let out = args.next().unwrap_or_else(|| "sheet.png".into());

    let mut drawing = Drawing::with_seed(seed);
    let mut add = |tool, size, chaos, mirror, centre, samples| {
        let settings = Settings { tool, size, chaos, mirror, ..Settings::default() };
        drawing.marks.push(Mark { settings, samples, centre });
    };

    let c = pt(150.0, 200.0);
    for k in 0..4 {
        let y = 90.0 + 70.0 * k as f32;
        let wave = gesture(60, |t| (40.0 + 220.0 * t, y + (t * 9.0 + k as f32).sin() * 24.0));
        add(Tool::Ink, 22.0, 0.25 * k as f32, Mirror::Off, c, wave);
    }
    let c = pt(450.0, 200.0);
    let side = gesture(80, |t| {
        let a = t * std::f32::consts::PI;
        (450.0 + a.sin() * (50.0 + 45.0 * (a * 5.0).cos()), 200.0 - a.cos() * 130.0)
    });
    add(Tool::Shape, 30.0, 0.5, Mirror::LeftRight, c, side);
    let c = pt(750.0, 200.0);
    let arc = gesture(60, |t| (660.0 + 180.0 * t, 250.0 - (t * 3.1).sin() * 100.0));
    add(Tool::Blot, 26.0, 0.7, Mirror::Off, c, arc);
    let c = pt(1050.0, 200.0);
    let limb = gesture(60, |t| (1050.0 + 90.0 * (t * 3.0).sin(), 80.0 + 230.0 * t));
    add(Tool::Shard, 22.0, 0.6, Mirror::LeftRight, c, limb);

    let c = pt(1350.0, 200.0);
    let whirl = gesture(60, |t| {
        let a = t * 12.0;
        (1350.0 + a.cos() * 60.0 * t, 200.0 + a.sin() * 90.0 * t)
    });
    add(Tool::Speed, 24.0, 0.3, Mirror::Off, c, whirl);

    std::fs::write(out, export::png(&drawing, (1500.0, 400.0))?)
}
