//! Writes outlines rather than pixels.

use std::fmt::Write as _;

use svg2pdf::usvg;

use super::{Error, Options};
use crate::drawing::Drawing;
use crate::geometry::Step;
use crate::mark::Colour;
use crate::render::View;

/// Paper ink stays the colour of the paper on a transparent ground: outlines
/// have no simple way to erase one another.
pub fn svg(drawing: &Drawing, view: &View, o: &Options) -> String {
    let (x, y) = (view.origin.x, view.origin.y);
    let (w, h) = (o.width as f32 / view.scale, o.height as f32 / view.scale);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" \
         viewBox=\"{x} {y} {w} {h}\">\n<desc>nigredo, seed {}</desc>\n",
        o.width, o.height, drawing.seed
    );
    if let Some(paper) = view.paper {
        // Writing to a String cannot fail.
        let _ = writeln!(
            out,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{}\"/>",
            hex(paper)
        );
    }
    for (id, shape) in drawing.shapes().enumerate() {
        let solid = hex(shape.ink.on(drawing.paper));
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

pub fn pdf(drawing: &Drawing, view: &View, o: &Options) -> Result<Vec<u8>, Error> {
    let tree = usvg::Tree::from_str(&svg(drawing, view, o), &usvg::Options::default())
        .map_err(Error::from)?;
    let page = svg2pdf::PageOptions { dpi: o.density.max(1) as f32 };
    svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), page).map_err(Error::from)
}
