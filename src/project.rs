//! Drawings as files.
//!
//! A `.nigredo` file is JSON. It holds the gestures and what was done with them
//! rather than the shapes, so everything can still be changed once it is open.
//! The names of its fields are those of the files that people have, so they stay:
//! what is added later needs a default, and what is unknown is skipped.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::dial::{self, Dial};
use crate::drawing::{Clock, Drawing};
use crate::effect::{Effect, number};
use crate::geometry::{Bounds, Placement, Point, pt};
use crate::layer::{Blend, Group, Layer, Placed};
use crate::live::Scene;
use crate::mark::{Again, Colour, Import, Mark, Sample, Settings};
use crate::media::Media;
use crate::patch::Patch;
use crate::timeline::{Clip, Lane, repair_lanes};

/// Grows when older versions could no longer read the files.
const VERSION: u32 = 3;
pub const EXTENSION: &str = "nigredo";

/// Everything that a file brings back.
#[derive(Clone, Debug)]
pub struct Project {
    /// Without its music, which has to be read first.
    pub drawing: Drawing,
    /// The part of the plane that the sheet shows.
    pub place: Bounds,
    pub sheet: Option<Paper>,
    pub cue: Option<Cue>,
    pub hand: Hand,
    /// From the oldest.
    pub versions: Vec<Version>,
}

/// The drawing as it was once, under a name.
#[derive(Clone, Debug)]
pub struct Version {
    pub name: String,
    /// In seconds since 1970.
    pub time: u64,
    /// Someone asked for it. The others are not saved.
    pub kept: bool,
    pub drawing: Arc<Drawing>,
}

impl PartialEq for Version {
    /// A version never changes, so its address tells it from the others.
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name && self.kept == o.kept && Arc::ptr_eq(&self.drawing, &o.drawing)
    }
}

/// The format of the sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paper {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub density: u32,
}

/// Which music, and what part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    /// `None` for the groove that comes with the program.
    pub track: Option<PathBuf>,
    /// Where the loop begins, in seconds.
    pub from: f32,
    pub tempo: f32,
    /// How many bars are looped, or 0 for all of them.
    pub bars: u32,
}

/// What the hand was holding.
#[derive(Clone, Debug)]
pub struct Hand {
    pub settings: Settings,
    pub colour: Colour,
    /// The patches of the rack. There is always at least one.
    pub patches: Vec<Stand>,
    /// Which of them is in the hand.
    pub at: usize,
    /// Whether the patch draws, rather than the toolbar.
    pub playing: bool,
}

/// A patch in the rack.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stand {
    /// What its marks know it by.
    pub id: u32,
    /// `None` when it goes by what it does.
    pub name: Option<String>,
    pub patch: Arc<Patch>,
}

impl Default for Hand {
    fn default() -> Self {
        let settings = Settings::default();
        Self { settings, colour: [0; 3], patches: vec![Stand::default()], at: 0, playing: false }
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    /// Says what the file is, and its version.
    nigredo: u32,
    seed: u64,
    paper: Colour,
    #[serde(default)]
    active: usize,
    layers: Vec<FileLayer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scenes: Vec<Scene>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dials: Vec<Dial>,
    /// Those of the whole sheet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lanes: Vec<Lane>,
    /// The patches of the marks. Most marks share theirs with others.
    #[serde(default)]
    patches: Vec<Patch>,
    /// The pictures and the videos of the marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    media: Vec<FileMedia>,
    /// Left, top, right, bottom.
    place: [f32; 4],
    #[serde(default)]
    sheet: Option<Paper>,
    /// Seconds of the loop.
    #[serde(default = "usual_length")]
    length: f32,
    #[serde(default)]
    music: Option<FileCue>,
    #[serde(default)]
    hand: Option<FileHand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    versions: Vec<FileVersion>,
    /// The marks that only versions have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    former: Vec<FileMark>,
}

#[derive(Serialize, Deserialize)]
struct FileVersion {
    name: String,
    #[serde(default)]
    time: u64,
    seed: u64,
    paper: Colour,
    #[serde(default)]
    active: usize,
    layers: Vec<FileLayer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scenes: Vec<Scene>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dials: Vec<Dial>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lanes: Vec<Lane>,
}

fn usual_length() -> f32 {
    Clock::default().length
}

fn full() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct FileLayer {
    name: String,
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default)]
    locked: bool,
    #[serde(default = "full")]
    opacity: f32,
    #[serde(default)]
    blend: Blend,
    #[serde(default)]
    marks: Vec<FileMark>,
    /// In a version, the places of its marks: among those of the drawing, from the
    /// lowest layer, then among the former ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shared: Vec<usize>,
    /// When it is in the film, or nothing for all the time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clips: Option<Vec<Clip>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lanes: Vec<Lane>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inner: Vec<Lane>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<u32>,
    #[serde(default)]
    id: u32,
}

#[derive(Serialize, Deserialize)]
struct FileMark {
    id: usize,
    /// The patch of the rack that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    maker: Option<u32>,
    settings: Settings,
    /// Its place among the patches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    patch: Option<usize>,
    centre: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    again: Option<Again>,
    /// Where it was moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Placement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    twin: Option<usize>,
    /// The place of its picture among those of the file, and whether it goes with the
    /// loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    import: Option<(usize, bool)>,
    /// Across, down, time, pressure and sound of each reading.
    samples: Vec<(f32, f32, f32, Option<f32>, f32)>,
}

#[derive(Serialize, Deserialize)]
struct FileCue {
    /// From the folder of the file, so that both can move together.
    #[serde(default)]
    near: Option<PathBuf>,
    /// From the root of the disk.
    #[serde(default)]
    path: Option<PathBuf>,
    from: f32,
    tempo: f32,
    bars: u32,
}

#[derive(Serialize, Deserialize)]
struct FileHand {
    settings: Settings,
    colour: Colour,
    /// The one in the hand: all that the first versions knew.
    #[serde(default)]
    patch: Option<usize>,
    #[serde(default)]
    rack: Vec<FileStand>,
    #[serde(default)]
    at: usize,
    #[serde(default)]
    playing: bool,
}

#[derive(Serialize, Deserialize)]
struct FileStand {
    id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    patch: usize,
}

/// A picture or a video that marks hold.
#[derive(Serialize, Deserialize)]
struct FileMedia {
    name: String,
    /// From the folder of the file, then from the root of the disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    near: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
    size: (u32, u32),
    #[serde(default)]
    seconds: f32,
    /// The file itself, if it is not too large.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<String>,
}

fn write_media(m: &Media, folder: Option<&Path>) -> FileMedia {
    FileMedia {
        name: m.name.clone(),
        near: m.path.as_deref().zip(folder).and_then(|(p, f)| near(p, f)),
        path: m.path.clone(),
        size: m.size,
        seconds: m.seconds,
        data: m.text().map(str::to_owned),
    }
}

fn read_media(m: FileMedia, folder: Option<&Path>) -> Media {
    use base64::Engine as _;
    let bytes = m.data.and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok());
    let path = found(m.near, m.path, folder);
    Media::known(m.name, path, bytes, m.size, m.seconds)
}

/// Where a file is now. From the file first: it may have moved with what it needs.
/// Then where it was, then under the same name in the folder of the file.
fn found(near: Option<PathBuf>, path: Option<PathBuf>, folder: Option<&Path>) -> Option<PathBuf> {
    let from_here = near.zip(folder).map(|(near, f)| straight(&f.join(near)));
    let name = path.as_deref().and_then(Path::file_name);
    let beside = name.zip(folder).map(|(name, f)| f.join(name));
    let all = [from_here, path.clone(), beside];
    all.into_iter().flatten().find(|p| p.is_file()).or(path)
}

/// Gives each patch and each picture a place in the file, once.
#[derive(Default)]
struct Shelf(Vec<Arc<Patch>>, Vec<Arc<Media>>);

impl Shelf {
    fn place(&mut self, patch: &Arc<Patch>) -> usize {
        let same = |p: &Arc<Patch>| Arc::ptr_eq(p, patch) || p == patch;
        // The last ones are the most likely.
        self.0.iter().rposition(same).unwrap_or_else(|| {
            self.0.push(patch.clone());
            self.0.len() - 1
        })
    }

    fn media(&mut self, media: &Arc<Media>) -> usize {
        self.1.iter().position(|m| Arc::ptr_eq(m, media)).unwrap_or_else(|| {
            self.1.push(media.clone());
            self.1.len() - 1
        })
    }
}

impl Project {
    /// The text of the file, for this folder.
    pub fn to_text(&self, folder: Option<&Path>) -> String {
        let d = &self.drawing;
        let mut shelf = Shelf::default();
        let layers = d
            .layers
            .iter()
            .map(|l| FileLayer {
                marks: l.marks.iter().map(|p| write_mark(p, &mut shelf)).collect(),
                ..write_layer(l)
            })
            .collect();
        // Versions have most of their marks in common.
        let key = |p: &Placed| (Arc::as_ptr(&p.mark), p.id, p.maker);
        let mut places: std::collections::HashMap<_, usize> = std::collections::HashMap::new();
        for (i, p) in d.placed().enumerate() {
            places.entry(key(p)).or_insert(i);
        }
        let (mut former, count) = (Vec::new(), d.placed().count());
        let mut versions = Vec::new();
        for v in self.versions.iter().filter(|v| v.kept) {
            let mut layers = Vec::new();
            for l in &v.drawing.layers {
                let mut shared = Vec::with_capacity(l.marks.len());
                for p in &l.marks {
                    shared.push(*places.entry(key(p)).or_insert_with(|| {
                        former.push(write_mark(p, &mut shelf));
                        count + former.len() - 1
                    }));
                }
                layers.push(FileLayer { shared, ..write_layer(l) });
            }
            versions.push(FileVersion {
                name: v.name.clone(),
                time: v.time,
                seed: v.drawing.seed,
                paper: v.drawing.paper,
                active: v.drawing.active,
                layers,
                groups: v.drawing.groups.clone(),
                scenes: v.drawing.scenes.clone(),
                dials: written_dials(&v.drawing),
                effects: v.drawing.effects.clone(),
                lanes: v.drawing.lanes.clone(),
            });
        }
        let hand = FileHand {
            settings: self.hand.settings,
            colour: self.hand.colour,
            patch: self.hand.patches.get(self.hand.at).map(|s| shelf.place(&s.patch)),
            rack: (self.hand.patches.iter())
                .map(|s| FileStand { id: s.id, name: s.name.clone(), patch: shelf.place(&s.patch) })
                .collect(),
            at: self.hand.at,
            playing: self.hand.playing,
        };
        let music = self.cue.as_ref().map(|c| FileCue {
            near: c.track.as_deref().zip(folder).and_then(|(t, f)| near(t, f)),
            path: c.track.clone(),
            from: c.from,
            tempo: c.tempo,
            bars: c.bars,
        });
        let b = self.place;
        let file = File {
            // Those that do not need it can be opened by the versions before.
            nigredo: if shelf.1.is_empty() { VERSION - 1 } else { VERSION },
            seed: d.seed,
            paper: d.paper,
            active: d.active,
            layers,
            groups: d.groups.clone(),
            scenes: d.scenes.clone(),
            dials: written_dials(d),
            effects: d.effects.clone(),
            lanes: d.lanes.clone(),
            patches: shelf.0.iter().map(|p| (**p).clone()).collect(),
            media: shelf.1.iter().map(|m| write_media(m, folder)).collect(),
            place: [b.x0, b.y0, b.x1, b.y1],
            sheet: self.sheet.clone(),
            length: d.clock.length,
            music,
            hand: Some(hand),
            versions,
            former,
        };
        serde_json::to_string(&file).unwrap_or_default()
    }

    /// Reads such a text. What cannot be right in it is put right.
    pub fn from_text(text: &str, folder: Option<&Path>) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Stamp {
            nigredo: u32,
        }
        let stamp: Stamp =
            serde_json::from_str(text).map_err(|_| "this is not a nigredo file".to_owned())?;
        if stamp.nigredo > VERSION {
            return Err("it was made with a newer version of nigredo".into());
        }
        let file: File = serde_json::from_str(text).map_err(|e| format!("it is damaged: {e}"))?;
        let patches: Vec<Arc<Patch>> =
            file.patches.into_iter().map(|p| Arc::new(p.repaired())).collect();
        let media = file.media.into_iter().map(|m| Arc::new(read_media(m, folder)));
        let shelf = Shelf(patches, media.collect());
        let patch = |i: Option<usize>| i.and_then(|i| shelf.0.get(i)).cloned();
        let layers: Vec<Layer> =
            file.layers.into_iter().map(|l| read_layer(l, &shelf, &[])).collect();
        let mut marks: Vec<Placed> = layers.iter().flat_map(|l| l.marks.iter().cloned()).collect();
        if !file.versions.is_empty() {
            marks.extend(file.former.into_iter().map(|m| read_mark(m, &shelf)));
        }
        let clock = Clock { now: 0.0, length: within(file.length, 0.5, 36_000.0, usual_length()) };
        let version = |v: FileVersion| {
            let layers = v.layers.into_iter().map(|l| read_layer(l, &shelf, &marks)).collect();
            let still = Drawing {
                solo: Vec::new(),
                seed: v.seed,
                paper: v.paper,
                active: v.active,
                layers,
                groups: v.groups,
                scenes: v.scenes,
                dials: dial::repaired(v.dials),
                effects: v.effects,
                lanes: v.lanes,
                clock,
                excerpt: None,
                plays: false,
            };
            let drawing = Arc::new(repaired_drawing(still));
            Version { name: v.name, time: v.time, kept: true, drawing }
        };
        let versions = file.versions.into_iter().map(version).collect();
        let [x0, y0, x1, y1] = file.place.map(|v| within(v, -1e6, 1e6, 0.0));
        let place = if x1 - x0 >= 1.0 && y1 - y0 >= 1.0 {
            Bounds { x0, y0, x1, y1 }
        } else {
            Bounds { x0: 0.0, y0: 0.0, x1: 1200.0, y1: 740.0 }
        };
        let sheet = file.sheet.map(|s| Paper {
            width: s.width.clamp(1, crate::export::LONGEST_SIDE),
            height: s.height.clamp(1, crate::export::LONGEST_SIDE),
            density: s.density.clamp(1, 2400),
            ..s
        });
        let cue = file.music.map(|m| Cue {
            track: found(m.near, m.path, folder),
            from: within(m.from, 0.0, 1e6, 0.0),
            tempo: within(m.tempo, 40.0, 240.0, 120.0),
            bars: m.bars.min(512),
        });
        let hand = file.hand.map_or_else(Hand::default, |h| {
            let mut ids = std::collections::HashSet::new();
            let stands = h.rack.into_iter().filter(|s| ids.insert(s.id)).filter_map(|s| {
                Some(Stand { id: s.id, name: s.name, patch: patch(Some(s.patch))? })
            });
            let mut patches: Vec<Stand> = stands.collect();
            if patches.is_empty() {
                let patch = patch(h.patch).unwrap_or_default();
                patches.push(Stand { patch, ..Stand::default() });
            }
            Hand {
                settings: repaired(h.settings),
                colour: h.colour,
                at: h.at.min(patches.len() - 1),
                patches,
                playing: h.playing,
            }
        });
        let drawing = repaired_drawing(Drawing {
            solo: Vec::new(),
            groups: file.groups,
            scenes: file.scenes,
            dials: dial::repaired(file.dials),
            effects: file.effects,
            lanes: file.lanes,
            seed: file.seed,
            paper: file.paper,
            active: file.active,
            layers,
            clock,
            excerpt: None,
            plays: false,
        });
        Ok(Self { drawing, place, sheet, cue, hand, versions })
    }

    /// Writes the file. An older one is only replaced once this one is complete.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let whole = std::path::absolute(path).map_err(|e| e.to_string())?;
        replace(path, &self.to_text(whole.parent()))
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidData => "this is not a nigredo file".to_owned(),
            _ => e.to_string(),
        })?;
        let whole = std::path::absolute(path).map_err(|e| e.to_string())?;
        Self::from_text(&text, whole.parent())
    }
}

/// Writes a text beside the file, then puts it in its place, so that a full disk
/// or a power cut never leaves half a file.
pub fn replace(path: &Path, text: &str) -> Result<(), String> {
    // Through a link, the file it leads to is the one to replace.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut name = path.file_name().ok_or("it has no name")?.to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let draft = path.with_file_name(name);
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&draft)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&draft, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&draft);
        e.to_string()
    })
}

/// The way from a folder to a file, if they are on the same disk.
fn near(file: &Path, folder: &Path) -> Option<PathBuf> {
    let (file, folder): (Vec<Component>, Vec<Component>) =
        (file.components().collect(), folder.components().collect());
    let shared = file.iter().zip(&folder).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return None;
    }
    let up = std::iter::repeat_n(Component::ParentDir, folder.len() - shared);
    Some(up.chain(file[shared..].iter().copied()).collect())
}

/// The same path without going up and down again.
fn straight(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn write_mark(p: &Placed, shelf: &mut Shelf) -> FileMark {
    let m = &p.mark;
    FileMark {
        id: p.id,
        maker: p.maker,
        settings: m.settings,
        patch: m.patch.as_ref().map(|p| shelf.place(p)),
        centre: [m.centre.x, m.centre.y],
        again: m.again,
        place: m.place,
        twin: m.twin,
        import: m.import.as_ref().map(|i| (shelf.media(&i.media), i.fits)),
        samples: m.samples.iter().map(|s| (s.at.x, s.at.y, s.time, s.pressure, s.sound)).collect(),
    }
}

fn read_mark(m: FileMark, shelf: &Shelf) -> Placed {
    let far = 1e5;
    let samples = m
        .samples
        .into_iter()
        .filter(|(x, y, time, ..)| x.abs() < far && y.abs() < far && time.is_finite())
        .map(|(x, y, time, pressure, sound)| Sample {
            at: pt(x, y),
            time,
            pressure: pressure.map(|p| within(p, 0.0, 1.0, 0.5)),
            sound: within(sound, 0.0, 1.0, 0.0),
        })
        .collect();
    let [x, y] = m.centre.map(|v| within(v, -far, far, 0.0));
    let mark = Mark {
        settings: repaired(m.settings),
        patch: m.patch.and_then(|i| shelf.0.get(i)).cloned(),
        import: m
            .import
            .and_then(|(i, fits)| Some(Import { media: shelf.1.get(i)?.clone(), fits })),
        samples,
        centre: Point { x, y },
        again: m.again.map(repaired_again),
        place: m.place.filter(Placement::is_sane),
        twin: m.twin,
    };
    // Leaves room for the marks to come.
    Placed { id: m.id.min(usize::MAX / 2), maker: m.maker, mark: Arc::new(mark) }
}

fn repaired_again(a: Again) -> Again {
    Again {
        at: within(a.at, 0.0, 1.0, 0.0),
        pace: within(a.pace, 1e-4, 100.0, 0.1),
        times: a.times.clamp(1, 64),
        fades: a.fades.map(|f| within(f, 0.0, 1.0, 0.1)),
        pass: a.pass,
    }
}

/// A layer without its marks.
fn write_layer(l: &Layer) -> FileLayer {
    FileLayer {
        name: l.name.clone(),
        visible: l.visible,
        locked: l.locked,
        opacity: l.opacity,
        blend: l.blend,
        marks: Vec::new(),
        shared: Vec::new(),
        clips: l.clips.clone(),
        lanes: l.lanes.clone(),
        inner: l.inner.clone(),
        effects: l.effects.clone(),
        group: l.group,
        id: l.id,
    }
}

/// `all` has the marks that the layers of the versions tell by their places.
fn read_layer(l: FileLayer, shelf: &Shelf, all: &[Placed]) -> Layer {
    let own = l.marks.into_iter().map(|m| read_mark(m, shelf));
    let shared = l.shared.into_iter().filter_map(|i| all.get(i).cloned());
    Layer {
        name: l.name,
        visible: l.visible,
        locked: l.locked,
        opacity: l.opacity,
        blend: l.blend,
        marks: own.chain(shared).collect(),
        clips: l.clips,
        lanes: l.lanes,
        inner: l.inner,
        effects: l.effects,
        group: l.group,
        id: l.id,
    }
}

/// Puts right what cannot be right in a drawing that was read.
fn repaired_drawing(mut d: Drawing) -> Drawing {
    if d.layers.is_empty() {
        d.layers.push(Layer::new("Layer 1"));
    }
    for l in &mut d.layers {
        l.opacity = within(l.opacity, 0.0, 1.0, 1.0);
        l.effects = repaired_effects(std::mem::take(&mut l.effects));
        l.repair_time();
    }
    let mut seen = std::collections::HashSet::new();
    d.groups.retain(|g| seen.insert(g.id));
    for g in &mut d.groups {
        g.opacity = within(g.opacity, 0.0, 1.0, 1.0);
        g.effects = repaired_effects(std::mem::take(&mut g.effects));
    }
    d.effects = repaired_effects(std::mem::take(&mut d.effects));
    repair_lanes(&mut d.lanes);
    d.active = d.active.min(d.layers.len() - 1);
    d.tidy_groups();
    d.number_layers();
    d
}

/// Nothing, when no knob moves anything.
fn written_dials(d: &Drawing) -> Vec<Dial> {
    let some = d.dials.iter().any(|k| *k != Dial::default());
    if some { d.dials.to_vec() } else { Vec::new() }
}

fn repaired_effects(mut list: Vec<Effect>) -> Vec<Effect> {
    list.iter_mut().for_each(Effect::repair);
    // Lines know an effect by its number: two cannot share one.
    let mut seen = std::collections::HashSet::new();
    for i in 0..list.len() {
        if !seen.insert(list[i].id) {
            list[i] = number(&list, list[i].clone());
            seen.insert(list[i].id);
        }
    }
    list
}

/// Bounds a value that comes from outside, or takes another when it is none.
fn within(v: f32, low: f32, high: f32, rest: f32) -> f32 {
    if v.is_finite() { v.clamp(low, high) } else { rest }
}

/// Settings that the toolbar could have given.
fn repaired(s: Settings) -> Settings {
    let usual = Settings::default();
    let share = |v: f32, rest: f32| within(v, 0.0, 1.0, rest);
    Settings {
        size: within(s.size, 1.0, 200.0, usual.size),
        chaos: share(s.chaos, usual.chaos),
        opacity: share(s.opacity, usual.opacity),
        line: s.line.map(|w| within(w, 0.1, 200.0, 2.0)),
        drift: share(s.drift, 0.0),
        folds: s.folds.clamp(1, 16),
        echoes: s.echoes.min(8),
        bend: share(s.bend, 0.0),
        glitch: share(s.glitch, 0.0),
        fade: share(s.fade, 0.0),
        sound: share(s.sound, 0.0),
        round: share(s.round, 0.0),
        sides: s.sides.clamp(3, crate::mark::ROUND),
        ..s
    }
}
