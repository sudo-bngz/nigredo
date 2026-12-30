//! Builds the user guide, with pictures and films drawn by nigredo itself.
//! `cargo run --release --example guide -- target/guide`
//!
//! The pages are in `guide/pages`. In them, `{{art:name|caption}}` is a picture
//! made here, `{{shot:name|caption}}` a screenshot from `docs`, `{{film:name|caption}}`
//! a recording from `docs/live`, and the lists of tools, modules and presets are
//! written from what the program knows of itself.

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use nigredo::effect::{self, LOOKS, number as number_of};
use nigredo::export::{Area, Format, Motion, Options};
use nigredo::geometry::{Bounds, Point, pt};
use nigredo::patch::{Family, Group, Kind, PRESETS, Preset};
use nigredo::project::{Hand, Paper, Project};
use nigredo::track::{Excerpt, Track};
use nigredo::{
    Clip, Clock, Colour, Drawing, Effect, Filter, Ink, Lane, Layer, Mark, Mirror, Patch, Sample,
    Settings, Side, Target, Tool, Transition, Way, export,
};

type Failure = Box<dyn std::error::Error + Send + Sync>;

const PAGES: [(&str, &str); 14] = [
    ("index", "Start"),
    ("examples", "Examples"),
    ("draw", "Draw"),
    ("layers", "Layers"),
    ("import", "Import"),
    ("effects", "Effects"),
    ("patch", "Patch"),
    ("motion", "Motion"),
    ("arrange", "Arrange"),
    ("first-set", "Play live"),
    ("live", "Live"),
    ("music", "Music"),
    ("export", "Export"),
    ("presets", "Presets"),
];

const TOOLS: [(Tool, &str); 10] = [
    (Tool::Shape, "f"),
    (Tool::Speed, "v"),
    (Tool::Ink, "i"),
    (Tool::Blot, "b"),
    (Tool::Shard, "s"),
    (Tool::Type, "l"),
    (Tool::Web, "w"),
    (Tool::Roots, "g"),
    (Tool::Bristle, "u"),
    (Tool::Mic, "a"),
];

const BLACK: Colour = [0, 0, 0];

const NIGHT: Colour = [16, 17, 24];
const BONE: Colour = [236, 230, 218];

/// A picture or a film of the guide.
struct Art {
    drawing: Drawing,
    /// The sheet, in points.
    sheet: (f32, f32),
    /// Pixels for a point.
    scale: f32,
    /// How long the film is, in seconds, or `None` for a still picture.
    film: Option<f32>,
}

fn art(sheet: (f32, f32), marks: Vec<Mark>) -> Art {
    let mut drawing = Drawing::with_seed(7);
    marks.into_iter().for_each(|m| drawing.draw(m));
    Art { drawing, sheet, scale: 2.0, film: None }
}

impl Art {
    fn seed(mut self, seed: u64) -> Self {
        self.drawing.seed = seed;
        self
    }

    fn paper(mut self, paper: Colour) -> Self {
        self.drawing.paper = paper;
        self
    }

    fn film(mut self, seconds: f32) -> Self {
        self.film = Some(seconds);
        self.scale = 1.5;
        self.drawing.clock = Clock { now: 0.0, length: seconds };
        self
    }

    /// Plays this many bars of the groove.
    fn music(self, groove: &Arc<Track>, bars: f32) -> Self {
        let mut art = self.film(bars * 240.0 / groove.tempo);
        art.drawing.excerpt = Some(Excerpt { track: groove.clone(), from: 0.0, every: None });
        art
    }
}

/// A gesture: where the hand is at each moment, from 0 to 1.
fn gesture(seconds: f32, at: impl Fn(f32) -> Point) -> Vec<Sample> {
    (0..=140)
        .map(|i| {
            let t = i as f32 / 140.0;
            // The pen lands and lifts softly.
            let pressure = Some((t * PI).sin().max(0.05).sqrt() * 0.8);
            // A slow tremolo stands in for the microphone.
            let sound = (t * 40.0).sin().abs() * (t * PI).sin();
            Sample { at: at(t), time: t * seconds, pressure, sound }
        })
        .collect()
}

fn bow(centre: Point, size: f32) -> Vec<Sample> {
    gesture(1.6, |t| {
        let x = (t * 5.0 - 0.7).sin() * 0.8;
        pt(centre.x + x * size, centre.y + (1.45 * t - 0.75) * size)
    })
}

fn wave(centre: Point, width: f32, height: f32) -> Vec<Sample> {
    gesture(2.0, |t| {
        let y = (t * TAU * 1.25).sin() * height;
        pt(centre.x + (t - 0.5) * width, centre.y + y)
    })
}

fn by_hand(settings: Settings, samples: Vec<Sample>, centre: Point) -> Mark {
    Mark {
        settings,
        patch: None,
        samples,
        centre,
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn patched(patch: Patch, ink: Colour, samples: Vec<Sample>, centre: Point) -> Mark {
    let settings = Settings { ink: Ink::Colour(ink), ..Settings::default() };
    Mark {
        settings,
        patch: Some(Arc::new(patch)),
        samples,
        centre,
        again: None,
        place: None,
        twin: None,
        import: None,
    }
}

fn preset(name: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no preset {name}"))
}

fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// These say more on a long line than on a bow.
const LONG: [&str; 16] = [
    "Quill",
    "Barbed wire",
    "Etching",
    "Thorns",
    "Ticker",
    "Ransom note",
    "Bad fax",
    "Fuse",
    "Snake",
    "Broken signal",
    "Needle",
    "Equalizer",
    "Speaking letters",
    "Dropout",
    "Lava lamp",
    "Hi-hat dust",
];

fn preset_art(p: &Preset, groove: &Arc<Track>) -> Art {
    let c = pt(200.0, 200.0);
    let samples = if LONG.contains(&p.name) { wave(c, 300.0, 55.0) } else { bow(c, 95.0) };
    let made = art((400.0, 400.0), vec![patched((p.make)(), BLACK, samples, c)]);
    match p.family {
        Family::Music => made.music(groove, 2.0),
        Family::Rave => made.paper([12, 6, 22]).music(groove, 2.0),
        Family::Motion => made.film(6.0),
        _ => made,
    }
}

fn plain(tool: Tool) -> Settings {
    Settings { tool, size: 24.0, chaos: 0.4, ..Settings::default() }
}

fn line(s: Settings) -> Settings {
    Settings { line: Some(1.6), ..s }
}

/// The drawing of an affect: what it does, and to which tool.
fn affect_settings(name: &str) -> Option<Settings> {
    Some(match name {
        "mirror" => Settings { mirror: Mirror::LeftRight, ..plain(Tool::Blot) },
        "kaleidoscope" => Settings { folds: 7, size: 10.0, ..plain(Tool::Ink) },
        "echo" => Settings { echoes: 6, ..line(plain(Tool::Shape)) },
        "displace" => Settings { bend: 0.6, ..plain(Tool::Bristle) },
        "glitch" => Settings { glitch: 0.5, ..plain(Tool::Shape) },
        "gradient" => Settings { fade: 1.0, ..plain(Tool::Blot) },
        "color-switcher" => {
            Settings { drift: 0.8, ink: Ink::Colour([40, 110, 190]), ..plain(Tool::Shard) }
        }
        "sound" => Settings { sound: 1.0, size: 30.0, chaos: 0.1, ..plain(Tool::Ink) },
        _ => return None,
    })
}

/// What the filters are shown on: something with many colours.
fn bouquet() -> Art {
    let c = pt(240.0, 160.0);
    let sway = |y: f32, bend: f32| {
        gesture(1.5, move |t| pt(60.0 + t * 360.0, y + (t * bend).sin() * 55.0))
    };
    let made = |name: &str, ink, y, bend| patched((preset(name).make)(), ink, sway(y, bend), c);
    let marks = vec![
        made("Cathedral", [40, 60, 150], 150.0, 7.0),
        made("Coral", [206, 78, 66], 190.0, 6.0),
        made("Splatter", [230, 170, 40], 100.0, 5.0),
    ];
    art((480.0, 320.0), marks).seed(12).paper([250, 247, 240])
}

/// A filter on the sheet, or on the ink when it needs that.
fn filtered(filter: Filter) -> Art {
    let mut made = bouquet();
    let d = &mut made.drawing;
    let list = if filter.needs_layer() { &mut d.layers[0].effects } else { &mut d.effects };
    list.push(Effect::new(filter));
    made
}

/// A knob of a filter that follows a line.
fn turned() -> Art {
    let mut made = bouquet().film(6.0);
    let layer = &mut made.drawing.layers[0];
    let dots = number_of(&[], Effect::new(Filter::Halftone).with(&[3.0, 30.0, 80.0, 100.0]));
    let target = Target::Effect { id: dots.id, filter: Filter::Halftone, knob: 0 };
    layer.effects = vec![dots];
    let at = |v: f32| target.knob().position(v);
    let points = vec![(0.0, at(2.2)), (3.0, at(24.0)), (6.0, at(2.2))];
    layer.lanes = vec![Lane { target, points }];
    made
}

/// The three steps of the creature.
fn creature(step: usize) -> Art {
    let c = pt(200.0, 200.0);
    let mirrored = |tool, size, chaos| Settings {
        tool,
        size,
        chaos,
        mirror: Mirror::LeftRight,
        ..Settings::default()
    };
    let arc = |x: f32, y: f32, wide: f32, high: f32, turns: f32| {
        gesture(1.2, move |t| {
            let a = t * turns * TAU;
            pt(x + wide * a.sin(), y + high * (1.0 - a.cos()) / 2.0)
        })
    };
    let mut marks = vec![
        by_hand(mirrored(Tool::Blot, 30.0, 0.6), arc(185.0, 105.0, 30.0, 170.0, 0.5), c),
        by_hand(mirrored(Tool::Shape, 16.0, 0.6), arc(185.0, 90.0, 62.0, 90.0, 0.55), c),
    ];
    if step > 1 {
        marks.push(by_hand(
            mirrored(Tool::Bristle, 26.0, 0.6),
            gesture(1.0, |t| pt(160.0 - 95.0 * t, 200.0 + 110.0 * t * t - 60.0 * (t * PI).sin())),
            c,
        ));
        marks.push(by_hand(
            mirrored(Tool::Roots, 12.0, 0.5),
            gesture(0.8, |t| pt(178.0 - 55.0 * t, 100.0 - 60.0 * (t * PI * 0.6).sin())),
            c,
        ));
    }
    if step > 2 {
        let eye = Settings { ink: Ink::Paper, ..mirrored(Tool::Shape, 3.0, 0.1) };
        marks.push(by_hand(eye, arc(168.0, 132.0, 9.0, 13.0, 1.0), c));
        let pupil = Settings { ink: Ink::Colour([206, 78, 66]), ..mirrored(Tool::Blot, 3.0, 0.1) };
        marks.push(by_hand(pupil, gesture(0.1, |t| pt(168.0 + t * 2.0, 139.0)), c));
    }
    art((400.0, 400.0), marks).seed(11)
}

/// The steps of the plant that breathes, as the text builds it.
fn plant(step: usize) -> Art {
    use nigredo::patch::Input;
    let c = pt(200.0, 200.0);
    let mut p = Patch::default();
    p.add(Kind::Hand);
    p.add(Kind::Sheet);
    let roots = p.insert(Kind::Roots);
    let set = |p: &mut Patch, id: u32, name: &str, value: f32| {
        let m = p.module_mut(id).expect("in the patch");
        let i = m.kind.spec().knobs.iter().position(|k| k.name == name).expect("a knob");
        m.knobs[i] = m.kind.spec().knobs[i].position(value);
    };
    set(&mut p, roots, "Size", 14.0);
    if step > 1 {
        let lfo = p.add(Kind::Lfo);
        p.module_mut(lfo).expect("in the patch").switches[1] = 2;
        set(&mut p, lfo, "Rate", 1.2);
        p.connect((lfo, 0), (roots, Input::Knob(0)), 0.25);
        if step > 2 {
            let colour = p.insert(Kind::Colour);
            set(&mut p, colour, "Hue", 150.0);
            p.connect((lfo, 0), (colour, Input::Knob(0)), 0.12);
            p.insert(Kind::Kaleidoscope);
        }
    }
    let samples = if step > 2 { bow(c, 95.0) } else { wave(c, 260.0, 45.0) };
    let made = art((400.0, 400.0), vec![patched(p, BLACK, samples, c)]);
    if step > 1 { made.film(6.0) } else { made }
}

fn clip(groove: &Arc<Track>, step: usize) -> Art {
    let c = pt(180.0, 320.0);
    let put = |name: &str, ink, samples| patched((preset(name).make)(), ink, samples, c);
    let mut marks = vec![put("Vinyl", BONE, bow(c, 105.0))];
    if step > 1 {
        marks.insert(0, put("Club lights", BONE, bow(c, 150.0)));
    }
    if step > 2 {
        marks.push(put("Hi-hat dust", BONE, wave(pt(180.0, 560.0), 300.0, 30.0)));
        marks.push(put("Needle", BONE, wave(pt(180.0, 90.0), 300.0, 24.0)));
    }
    art((360.0, 640.0), marks).paper(NIGHT).music(groove, if step > 2 { 4.0 } else { 2.0 })
}

/// One layer that comes and goes in this way.
fn transition(way: Way) -> Art {
    let c = pt(150.0, 150.0);
    let mut made = art((300.0, 300.0), vec![by_hand(plain(Tool::Roots), bow(c, 95.0), c)]);
    let t = Transition { way, seconds: 1.0, side: Side::Right };
    made.drawing.layers[0].clips = Some(vec![Clip { enter: t, leave: t, ..Clip::new(0.2, 3.4) }]);
    made.film(3.6)
}

/// Three layers, one after the other, and a knob that follows a line.
fn arranged() -> Art {
    let c = pt(400.0, 225.0);
    let put = |name: &str, samples| patched((preset(name).make)(), BONE, samples, c);
    let mut made = art((800.0, 450.0), vec![put("Mycelium", wave(c, 560.0, 90.0))]).paper(NIGHT);
    let d = &mut made.drawing;
    for mark in [put("Rosette", bow(c, 120.0)), put("Coral", wave(c, 620.0, 70.0))] {
        d.layers.push(Layer::new("Next"));
        d.active += 1;
        d.draw(mark);
    }
    let by = |way| Transition { way, seconds: 1.0, side: Side::Right };
    let clip = |from, to, enter, leave| {
        Some(vec![Clip { enter: by(enter), leave: by(leave), ..Clip::new(from, to) }])
    };
    d.layers[0].clips = clip(0.0, 4.0, Way::Draw, Way::Wipe);
    d.layers[1].clips = clip(3.0, 7.0, Way::Wipe, Way::Iris);
    d.layers[2].clips = clip(6.0, 10.0, Way::Iris, Way::Dissolve);
    let turn = |v: f32| Target::Turn.knob().position(v);
    d.layers[1].lanes =
        vec![Lane { target: Target::Turn, points: vec![(3.0, turn(-60.0)), (7.0, turn(120.0))] }];
    made.film(10.0)
}

fn sleeve() -> Art {
    let c = pt(310.0, 310.0);
    let put = |name: &str, ink, samples| patched((preset(name).make)(), ink, samples, c);
    let marks = vec![
        put("Cathedral", BONE, bow(pt(310.0, 300.0), 190.0)),
        put("Rosette", [206, 78, 66], bow(pt(320.0, 310.0), 120.0)),
        put("Spirograph", BONE, bow(pt(340.0, 310.0), 200.0)),
    ];
    art((620.0, 620.0), marks).paper(NIGHT).seed(3)
}

fn hero(groove: &Arc<Track>) -> Art {
    let c = pt(600.0, 230.0);
    let put = |name: &str, samples| patched((preset(name).make)(), BLACK, samples, c);
    let marks = vec![
        put("Subwoofer", wave(pt(600.0, 230.0), 900.0, 70.0)),
        put("Fuse", wave(pt(600.0, 235.0), 1020.0, 60.0)),
        put("Four on the floor", wave(pt(600.0, 230.0), 700.0, 90.0)),
    ];
    let mut art = art((1200.0, 460.0), marks).music(groove, 2.0);
    art.scale = 1.4;
    art
}

fn make(name: &str, groove: &Arc<Track>) -> Option<Art> {
    if let Some(p) = PRESETS.iter().find(|p| name == format!("preset-{}", slug(p.name))) {
        return Some(preset_art(p, groove));
    }
    let c = pt(150.0, 150.0);
    if let Some(tool) = name.strip_prefix("tool-") {
        let (tool, _) = TOOLS.into_iter().find(|(t, _)| slug(t.kind().spec().name) == tool)?;
        let settings = match tool {
            Tool::Speed | Tool::Mic => line(plain(tool)),
            _ => plain(tool),
        };
        return Some(art((300.0, 300.0), vec![by_hand(settings, bow(c, 100.0), c)]));
    }
    if let Some(affect) = name.strip_prefix("affect-") {
        let settings = affect_settings(affect)?;
        let samples = if settings.folds > 1 { bow(pt(170.0, 150.0), 60.0) } else { bow(c, 95.0) };
        return Some(art((300.0, 300.0), vec![by_hand(settings, samples, c)]));
    }
    if let Some(look) = name.strip_prefix("look-") {
        let look = LOOKS.iter().find(|l| slug(l.name) == look)?;
        let mut made = bouquet();
        made.drawing.effects = look.effects();
        return Some(made);
    }
    if let Some(filter) = name.strip_prefix("filter-") {
        return Filter::ALL.iter().find(|f| slug(f.spec().name) == filter).map(|f| filtered(*f));
    }
    if let Some(way) = name.strip_prefix("way-") {
        return Way::ALL.into_iter().find(|w| slug(w.name()) == way).map(transition);
    }
    Some(match name {
        "arranged" => arranged(),
        "hero" => hero(groove),
        "effect-line" => turned(),
        "creature-1" => creature(1),
        "creature-2" => creature(2),
        "creature-3" => creature(3),
        "plant-1" => plant(1),
        "plant-2" => plant(2),
        "plant-3" => plant(3),
        "clip-1" => clip(groove, 1),
        "clip-2" => clip(groove, 2),
        "clip-3" => clip(groove, 3),
        "sleeve" => sleeve(),
        _ => return None,
    })
}

/// Writes the files of a picture: a still one, and the film if it moves.
fn render(name: &str, art: &Art, out: &Path) -> Result<(), Failure> {
    let even = |v: f32| (v / 2.0).round() as u32 * 2;
    let (width, height) = (even(art.sheet.0 * art.scale), even(art.sheet.1 * art.scale));
    let source = export::area(&art.drawing, art.sheet, Area::Sheet);
    let save = |options: &Options, extension: &str| -> Result<(), Failure> {
        let bytes = export::encode(&art.drawing, source, options, &mut |_| true)
            .map_err(|e| format!("{name}: {e:?}"))?;
        Ok(fs::write(out.join(format!("{name}.{extension}")), bytes)?)
    };
    let base = Options { width, height, ..Options::default() };
    save(&Options { format: Format::WebP, quality: 88, ..base.clone() }, "webp")?;
    if let Some(seconds) = art.film {
        let motion = Motion::Loop { seconds, rate: 30 };
        save(&Options { format: Format::Mp4, quality: 74, motion, ..base }, "mp4")?;
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

fn figure(name: &str, caption: &str, art: &Art) -> String {
    let (w, h) = art.sheet;
    let alt = escape(caption);
    let media = if art.film.is_some() {
        // Without a sound button there would be no way to hear it.
        let sound = art.drawing.excerpt.is_some();
        let button = if sound { "<button type=\"button\">Play the sound</button>" } else { "" };
        format!(
            "<div class=\"film\"><video src=\"art/{name}.mp4\" poster=\"art/{name}.webp\" \
             width=\"{w}\" height=\"{h}\" loop muted playsinline preload=\"none\" \
             aria-label=\"{alt}\"></video>{button}</div>"
        )
    } else {
        format!(
            "<img src=\"art/{name}.webp\" width=\"{w}\" height=\"{h}\" alt=\"{alt}\" \
             loading=\"lazy\">"
        )
    };
    let caption = if caption.is_empty() {
        String::new()
    } else {
        format!("<figcaption>{caption}</figcaption>")
    };
    format!("<figure>{media}{caption}</figure>")
}

fn number(v: f32) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// What every module has on its panel, as a table.
fn modules(group: Group) -> String {
    let mut html = String::from(
        "<div class=\"wide\"><table><thead><tr><th>Module</th><th>Knobs</th><th>Switches</th>\
         <th>Outputs</th></tr></thead><tbody>",
    );
    for kind in Kind::ALL.into_iter().filter(|k| k.spec().group == group) {
        let spec = kind.spec();
        let knobs: Vec<String> = spec
            .knobs
            .iter()
            .map(|k| {
                let range = format!("{}&nbsp;to&nbsp;{}", number(k.low), number(k.high));
                let jack =
                    if k.jack { "<i class=\"jack\" title=\"takes a cable\"></i>" } else { "" };
                format!("<span class=\"knob\">{jack}{} <small>{range}</small></span>", k.name)
            })
            .collect();
        let switches: Vec<String> = spec.switches.iter().map(|s| s.options.join(", ")).collect();
        let outputs: Vec<&str> = spec.outputs.iter().map(|p| p.name).collect();
        let _ = write!(
            html,
            "<tr><th scope=\"row\">{}<small>{}</small></th><td>{}</td><td>{}</td><td>{}</td></tr>",
            spec.name,
            spec.about,
            knobs.join(" "),
            switches.join("<br>"),
            outputs.join(", "),
        );
    }
    html + "</tbody></table></div>"
}

struct Guide {
    groove: Arc<Track>,
    arts: BTreeMap<String, Art>,
}

impl Guide {
    fn art(&mut self, name: &str, caption: &str) -> Result<String, Failure> {
        let art = make(name, &self.groove).ok_or_else(|| format!("no art called {name}"))?;
        let html = figure(name, caption, &art);
        self.arts.insert(name.to_owned(), art);
        Ok(html)
    }

    fn fill(&mut self, tag: &str) -> Result<String, Failure> {
        let (what, rest) = tag.split_once(':').unwrap_or((tag, ""));
        let (name, caption) = rest.split_once('|').unwrap_or((rest, ""));
        match what {
            "art" => self.art(name, caption),
            "shot" => Ok(format!(
                "<figure class=\"wide\"><img src=\"shots/{name}.png\" width=\"1200\" height=\"800\" \
                 alt=\"{}\" loading=\"lazy\"><figcaption>{caption}</figcaption></figure>",
                escape(caption)
            )),
            "film" => Ok(format!(
                "<figure class=\"wide\"><video src=\"live/{name}.mp4\" width=\"1200\" height=\"880\" \
                 aria-label=\"{}\" muted loop playsinline controls preload=\"metadata\"></video>\
                 <figcaption>{caption}</figcaption></figure>",
                escape(caption)
            )),
            "tools" => {
                let mut html = String::from("<div class=\"grid\">");
                for (tool, key) in TOOLS {
                    let spec = tool.kind().spec();
                    let caption =
                        format!("<b>{}</b> <kbd>{key}</kbd><br>{}", spec.name, spec.about);
                    html += &self.art(&format!("tool-{}", slug(spec.name)), &caption)?;
                }
                Ok(html + "</div>")
            }
            "affects" => {
                let mut html = String::from("<div class=\"grid\">");
                for (kind, key) in [
                    (Kind::Mirror, "m"),
                    (Kind::Kaleidoscope, "k"),
                    (Kind::Echo, "p"),
                    (Kind::Displace, "j"),
                    (Kind::Glitch, "q"),
                    (Kind::Gradient, "y"),
                    (Kind::Switcher, "c"),
                    (Kind::Sound, "n"),
                ] {
                    let spec = kind.spec();
                    let caption =
                        format!("<b>{}</b> <kbd>{key}</kbd><br>{}", spec.name, spec.about);
                    html += &self.art(&format!("affect-{}", slug(spec.name)), &caption)?;
                }
                Ok(html + "</div>")
            }
            "ways" => {
                let mut html = String::from("<div class=\"grid\">");
                for way in Way::ALL.into_iter().filter(|w| *w != Way::Cut) {
                    let caption = format!("<b>{}</b><br>{}", way.name(), way.about());
                    html += &self.art(&format!("way-{}", slug(way.name())), &caption)?;
                }
                Ok(html + "</div>")
            }
            "modules" => match name {
                "control" => Ok(modules(Group::Control)),
                "affect" => Ok(modules(Group::Affect)),
                "create" => Ok(modules(Group::Create)),
                _ => Err(format!("no group called {name}").into()),
            },
            "filters" => Ok(Filter::ALL.len().to_string()),
            "looks" => {
                let mut html = String::from("<div class=\"grid\">");
                for look in LOOKS {
                    let caption = format!("<b>{}</b><br>{}", look.name, look.about);
                    html += &self.art(&format!("look-{}", slug(look.name)), &caption)?;
                }
                Ok(html + "</div>")
            }
            "effects" => {
                let mut html = String::new();
                for family in effect::Family::ALL {
                    let id = slug(family.name());
                    let _ =
                        write!(html, "<h2 id=\"{id}\">{}</h2><div class=\"grid\">", family.name());
                    for f in Filter::ALL.iter().filter(|f| f.spec().family == family) {
                        let spec = f.spec();
                        let caption = format!("<b>{}</b><br>{}", spec.name, spec.about);
                        html += &self.art(&format!("filter-{}", slug(spec.name)), &caption)?;
                    }
                    html += "</div>";
                }
                Ok(html)
            }
            "count" => Ok(PRESETS.len().to_string()),
            "gallery" => {
                let mut html = String::new();
                for family in Family::ALL {
                    let id = slug(family.name());
                    let _ =
                        write!(html, "<h2 id=\"{id}\">{}</h2><div class=\"grid\">", family.name());
                    for p in PRESETS.iter().filter(|p| p.family == family) {
                        let caption = format!("<b>{}</b><br>{}", p.name, p.about);
                        html += &self.art(&format!("preset-{}", slug(p.name)), &caption)?;
                    }
                    html += "</div>";
                }
                Ok(html)
            }
            _ => Err(format!("unknown tag {tag}").into()),
        }
    }

    fn page(&mut self, id: &str) -> Result<String, Failure> {
        let text = fs::read_to_string(format!("guide/pages/{id}.html"))?;
        // The first line is the title, the second what the page is about.
        let (title, rest) = text.split_once('\n').ok_or("a page without a title")?;
        let (about, mut body) = rest.split_once('\n').ok_or("a page without a description")?;
        let mut html = String::new();
        while let Some((before, after)) = body.split_once("{{") {
            let (tag, after) = after.split_once("}}").ok_or("a tag that does not end")?;
            html += before;
            html += &self.fill(tag)?;
            body = after;
        }
        html += body;
        let mut nav = String::new();
        for (page, name) in PAGES {
            let here = if page == id { " aria-current=\"page\"" } else { "" };
            let _ = write!(nav, "<a href=\"{page}.html\"{here}>{name}<i></i></a>");
        }
        let place = PAGES.iter().position(|(p, _)| *p == id).unwrap_or(0);
        let next = PAGES.get(place + 1).map_or(String::new(), |(page, name)| {
            format!("<p class=\"next\">Next: <a href=\"{page}.html\">{name}</a></p>")
        });
        let frame = fs::read_to_string("guide/frame.html")?;
        Ok(frame
            .replace("{title}", title)
            .replace("{about}", &escape(about))
            .replace("{nav}", &nav)
            .replace("{next}", &next)
            .replace("{body}", &html))
    }
}

/// The drawing that the first steps of the live view are made with.
fn first_set() -> Project {
    const SHEET: (f32, f32) = (960.0, 540.0);
    let c = pt(480.0, 270.0);
    let made = |name: &str, ink, samples| patched((preset(name).make)(), ink, samples, c);
    let across = gesture(2.0, |t| pt(90.0 + t * 780.0, 270.0 + (t * 9.0).sin() * 130.0));
    let sun = [pt(600.0, 60.0), pt(840.0, 300.0)];
    let sun = sun.into_iter().enumerate().map(|(i, at)| Sample {
        at,
        time: i as f32 * 0.4,
        pressure: None,
        sound: 0.0,
    });
    let red =
        Settings { tool: Tool::Ellipse, ink: Ink::Colour([222, 72, 50]), ..Settings::default() };
    let pen = Settings {
        tool: Tool::Ink,
        ink: Ink::Colour([28, 58, 150]),
        size: 16.0,
        ..Settings::default()
    };
    let mut d = Drawing::with_seed(5);
    d.paper = [246, 241, 230];
    d.clock = Clock { now: 0.0, length: 8.0 };
    d.layers.clear();
    // The first pad is the layer on top.
    for (name, mark) in [
        ("My hand", None),
        ("Sun", Some(by_hand(red, sun.collect(), c))),
        ("Snake", Some(made("Snake", [28, 58, 96], across))),
        ("Flower", Some(made("Carousel", [232, 164, 36], bow(c, 150.0)))),
    ] {
        d.layers.push(Layer::new(name));
        d.active = d.layers.len() - 1;
        mark.into_iter().for_each(|m| d.draw(m));
    }
    d.active = 0;
    d.number_layers();
    Project {
        drawing: d,
        place: Bounds { x0: 0.0, y0: 0.0, x1: SHEET.0, y1: SHEET.1 },
        sheet: Some(Paper { name: "Screen".into(), width: 1920, height: 1080, density: 72 }),
        cue: None,
        hand: Hand { settings: pen, colour: [28, 58, 150], ..Hand::default() },
        versions: Vec::new(),
    }
}

fn main() -> Result<(), Failure> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/guide".into()));
    for folder in ["art", "shots", "live"] {
        fs::create_dir_all(out.join(folder))?;
    }
    let mut guide = Guide { groove: Arc::new(Track::groove()), arts: BTreeMap::new() };
    for (id, _) in PAGES {
        fs::write(out.join(format!("{id}.html")), guide.page(id)?)?;
    }
    for file in ["style.css", "guide.js", "icon.svg", "ubuntu-font-licence.txt"] {
        fs::copy(format!("guide/{file}"), out.join(file))?;
    }
    fs::write(out.join("first-set.nigredo"), first_set().to_text(None))?;
    fs::write(out.join("ubuntu-light.ttf"), epaint_default_fonts::UBUNTU_LIGHT)?;
    for entry in fs::read_dir("docs/live")? {
        let entry = entry?;
        fs::copy(entry.path(), out.join("live").join(entry.file_name()))?;
    }
    for entry in fs::read_dir("docs")? {
        let path = entry?.path();
        if let (Some(name), Some("png")) =
            (path.file_name(), path.extension().and_then(|e| e.to_str()))
        {
            fs::copy(&path, out.join("shots").join(name))?;
        }
    }
    // Each picture takes a core, and the films take some seconds.
    let count = guide.arts.len();
    let queue = Mutex::new(guide.arts.into_iter());
    let folder = out.join("art");
    let workers = std::thread::available_parallelism().map_or(2, usize::from);
    std::thread::scope(|scope| {
        let work = || -> Result<(), Failure> {
            loop {
                let next = queue.lock().map_err(|_| "another picture failed")?.next();
                let Some((name, art)) = next else { return Ok(()) };
                render(&name, &art, &folder)?;
            }
        };
        let hands: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        hands.into_iter().try_for_each(|h| h.join().map_err(|_| "a picture could not be drawn")?)
    })?;
    println!("{} pages and {count} pictures in {}", PAGES.len(), out.display());
    Ok(())
}
