use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use crate::drawing::Drawing;
use crate::render;

/// Pixels per point in exported PNG files.
const PNG_SCALE: f32 = 2.0;

/// Writes the drawing as SVG and PNG, never over an existing file.
/// Returns the shared path without its extension.
pub fn save(drawing: &Drawing, size: (f32, f32), dir: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = format!("nigredo-{stamp}-{}", drawing.seed);
    let stem = (1..)
        .map(|n| dir.join(if n == 1 { name.clone() } else { format!("{name}-{n}") }))
        .find(|p| !p.with_extension("svg").exists() && !p.with_extension("png").exists())
        .expect("an unbounded range always has a free name");
    std::fs::write(stem.with_extension("svg"), svg(drawing, size))?;
    std::fs::write(stem.with_extension("png"), png(drawing, size)?)?;
    Ok(stem)
}

pub fn png(drawing: &Drawing, (width, height): (f32, f32)) -> io::Result<Vec<u8>> {
    let pixels = |v: f32| (v * PNG_SCALE).round() as u32;
    let mut pixmap = render::paper(pixels(width), pixels(height))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the canvas is empty"))?;
    for shape in drawing.shapes() {
        render::draw(&mut pixmap, &shape, PNG_SCALE);
    }
    pixmap.encode_png().map_err(io::Error::other)
}

pub fn svg(drawing: &Drawing, (width, height): (f32, f32)) -> String {
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\">\n<desc>nigredo, seed {}</desc>\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\n",
        drawing.seed
    );
    for shape in drawing.shapes() {
        out.push_str("<path d=\"");
        for c in &shape.contours {
            let Some((&last, &first)) = c.points.last().zip(c.points.first()) else {
                continue;
            };
            // Writing to a String cannot fail.
            if c.smooth {
                let start = last.lerp(first, 0.5);
                let _ = write!(out, "M{:.1} {:.1}", start.x, start.y);
                for (i, p) in c.points.iter().enumerate() {
                    let end = p.lerp(c.points[(i + 1) % c.points.len()], 0.5);
                    let _ = write!(out, "Q{:.1} {:.1} {:.1} {:.1}", p.x, p.y, end.x, end.y);
                }
            } else {
                let _ = write!(out, "M{:.1} {:.1}", first.x, first.y);
                for p in &c.points[1..] {
                    let _ = write!(out, "L{:.1} {:.1}", p.x, p.y);
                }
            }
            out.push('Z');
        }
        let l = shape.ink.level();
        let colour = format!("#{l:02x}{l:02x}{l:02x}");
        let _ = match shape.outline {
            Some(w) => write!(out, "\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"{w}\""),
            None => write!(out, "\" fill=\"{colour}\""),
        };
        if shape.opacity < 1.0 {
            let _ = write!(out, " opacity=\"{:.2}\"", shape.opacity);
        }
        out.push_str("/>\n");
    }
    out.push_str("</svg>\n");
    out
}
