use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use crate::drawing::Drawing;
use crate::geometry::Step;
use crate::mark::Colour;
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
    let mut pixmap = render::paper(pixels(width), pixels(height), drawing.paper)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the canvas is empty"))?;
    let shapes: Vec<_> = drawing.shapes().collect();
    render::draw(&mut pixmap, &shapes, drawing.paper, PNG_SCALE);
    pixmap.encode_png().map_err(io::Error::other)
}

pub fn svg(drawing: &Drawing, (width, height): (f32, f32)) -> String {
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\">\n<desc>nigredo, seed {}</desc>\n\
         <rect width=\"100%\" height=\"100%\" fill=\"{}\"/>\n",
        drawing.seed,
        hex(drawing.paper)
    );
    for (id, shape) in drawing.shapes().enumerate() {
        let solid = hex(shape.ink.on(drawing.paper));
        // Writing to a String cannot fail.
        let colour = match shape.fade {
            Some(f) => {
                let _ = writeln!(
                    out,
                    "<linearGradient id=\"f{id}\" gradientUnits=\"userSpaceOnUse\" \
                     x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\">\
                     <stop stop-color=\"{solid}\"/>\
                     <stop offset=\"1\" stop-color=\"{solid}\" stop-opacity=\"{:.2}\"/>\
                     </linearGradient>",
                    f.from.x, f.from.y, f.to.x, f.to.y, f.rest
                );
                format!("url(#f{id})")
            }
            None => solid,
        };
        out.push_str("<path d=\"");
        for step in shape.contours.iter().flat_map(|c| c.steps()) {
            let _ = match step {
                Step::Move(p) => write!(out, "M{:.1} {:.1}", p.x, p.y),
                Step::Line(p) => write!(out, "L{:.1} {:.1}", p.x, p.y),
                Step::Curve(c, p) => write!(out, "Q{:.1} {:.1} {:.1} {:.1}", c.x, c.y, p.x, p.y),
                Step::Close => write!(out, "Z"),
            };
        }
        let _ = match shape.line {
            Some(w) => write!(
                out,
                "\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"{w:.2}\" \
                 stroke-linecap=\"round\" stroke-linejoin=\"round\""
            ),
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

fn hex([r, g, b]: Colour) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
