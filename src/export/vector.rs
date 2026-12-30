//! Writes outlines rather than pixels.

use std::fmt::Write as _;

use svg2pdf::usvg;

use super::{Error, Options};
use crate::drawing::Drawing;
use crate::geometry::{Step, pt};
use crate::layer::{Blend, Group, Placed};
use crate::mark::{Colour, Ink, Shape};
use crate::render::View;

/// Each layer is a group with its name, its opacity and its blend mode.
pub fn svg(drawing: &Drawing, view: &View, o: &Options) -> String {
    let (x, y) = (view.origin.x, view.origin.y);
    let (w, h) = (o.width as f32 / view.scale, o.height as f32 / view.scale);
    let area = format!("x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"");
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" \
         width=\"{}\" height=\"{}\" \
         viewBox=\"{x} {y} {w} {h}\">\n<desc>nigredo, seed {}</desc>\n",
        o.width, o.height, drawing.seed
    );
    if let Some(paper) = view.paper {
        // Writing to a String cannot fail.
        let _ = writeln!(out, "<rect {area} fill=\"{}\"/>", hex(paper));
    }
    let mut pen = Pen::default();
    let middle = pt(x + w / 2.0, y + h / 2.0);
    let mut group: Option<&Group> = None;
    for (i, layer) in drawing.visible().enumerate() {
        // A moment of the film, where the layer may be elsewhere, or away.
        let pose = if drawing.plays { layer.pose(drawing.clock.now) } else { None };
        if drawing.plays && pose.is_none() {
            continue;
        }
        let opacity = pose.map_or(layer.opacity, |p| p.opacity);
        let place = pose.and_then(|p| Some((p.placement(middle, (w, h))?, p.size)));
        let expand = |p: &Placed| {
            let shapes = drawing.expand(layer, p).into_iter();
            shapes.map(move |s| place.map_or_else(|| s.clone(), |(at, size)| s.placed(&at, size)))
        };
        // On paper alone, paper ink is only a colour. Elsewhere it has to open
        // the layer, which takes masks.
        let covers = i == 0
            && layer.is_plain()
            && drawing.group_of(layer).is_none_or(Group::is_plain)
            && view.paper.is_some();
        let mut body = String::new();
        for marks in layer.marks.chunk_by(|a, b| erases(a) == erases(b)) {
            let shapes = || marks.iter().flat_map(expand);
            if covers || !erases(&marks[0]) {
                for shape in shapes() {
                    pen.draw(&mut body, &shape, &hex(shape.ink.on(drawing.paper)));
                }
                continue;
            }
            pen.count += 1;
            let mask = pen.count;
            let mut opened = format!(
                "<mask id=\"m{mask}\" maskUnits=\"userSpaceOnUse\" {area}>\
                 <rect {area} fill=\"#ffffff\"/>\n"
            );
            for shape in shapes() {
                pen.draw(&mut opened, &shape, "#000000");
            }
            body = format!("{opened}</mask>\n<g mask=\"url(#m{mask})\">\n{body}</g>\n");
        }
        let name = escaped(&layer.name);
        let look = look_of(opacity, layer.blend);
        let mine = drawing.group_of(layer);
        if group.map(|g| g.id) != mine.map(|g| g.id) {
            out.push_str(if group.is_some() { "</g>\n" } else { "" });
            if let Some(g) = mine {
                let look = look_of(g.opacity, g.blend);
                let _ = writeln!(
                    out,
                    "<g inkscape:groupmode=\"layer\" inkscape:label=\"{}\"{look}>",
                    escaped(&g.name)
                );
            }
            group = mine;
        }
        let _ = write!(
            out,
            "<g id=\"layer{}\" inkscape:groupmode=\"layer\" inkscape:label=\"{name}\"{look}>\n\
             {body}</g>\n",
            i + 1
        );
    }
    out.push_str(if group.is_some() { "</g>\n" } else { "" });
    out.push_str("</svg>\n");
    out
}

fn escaped(name: &str) -> String {
    name.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

fn look_of(opacity: f32, blend: Blend) -> String {
    let mut look = String::new();
    if opacity < 1.0 {
        // Writing to a String cannot fail.
        let _ = write!(look, " opacity=\"{opacity:.2}\"");
    }
    if blend != Blend::Normal {
        let mode = blend.name().to_lowercase();
        let _ = write!(look, " style=\"mix-blend-mode:{mode}\"");
    }
    look
}

fn erases(p: &Placed) -> bool {
    p.mark.settings.ink == Ink::Paper
}

/// Gives a number to what others refer to.
#[derive(Default)]
struct Pen {
    count: usize,
}

impl Pen {
    fn draw(&mut self, out: &mut String, shape: &Shape, solid: &str) {
        if let Some(p) = &shape.picture
            && let Some(picture) = p.media.picture(p.frame)
            && let Some([a, b, _, d]) = shape.contours.first().and_then(|c| c.points.first_chunk())
        {
            let (w, h) = (picture.whole().width(), picture.whole().height());
            let across = |p: f32, q: f32| (q - p) / w as f32;
            let down = |p: f32, q: f32| (q - p) / h as f32;
            let _ = writeln!(
                out,
                "<image width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" \
                 opacity=\"{:.2}\" transform=\"matrix({} {} {} {} {:.2} {:.2})\" \
                 href=\"{}\"/>",
                shape.opacity,
                across(a.x, b.x),
                across(a.y, b.y),
                down(a.x, d.x),
                down(a.y, d.y),
                a.x,
                a.y,
                inside(picture.whole())
            );
            return;
        }
        let colour = match shape.fade {
            Some(f) => {
                self.count += 1;
                let id = self.count;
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
            None => solid.to_owned(),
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
}

/// A picture as a part of the text.
fn inside(picture: &tiny_skia::Pixmap) -> String {
    use base64::Engine as _;
    let clear = picture.pixels().iter().any(|p| p.alpha() < 255);
    let mut jpeg = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut jpeg, 92);
    let size = u16::try_from(picture.width()).ok().zip(u16::try_from(picture.height()).ok());
    let photo = size.filter(|_| !clear).is_some_and(|(w, h)| {
        encoder.encode(picture.data(), w, h, jpeg_encoder::ColorType::Rgba).is_ok()
    });
    let (kind, data) =
        if photo { ("jpeg", jpeg) } else { ("png", picture.encode_png().unwrap_or_default()) };
    let data = base64::engine::general_purpose::STANDARD.encode(data);
    format!("data:image/{kind};base64,{data}")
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
