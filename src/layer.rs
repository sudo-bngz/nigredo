//! Layers, and how they are laid on one another.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tiny_skia::{BlendMode, Pixmap, PixmapMut, PixmapPaint, PixmapRef, Transform};

use crate::mark::{Ink, Mark};
use crate::raster;
use crate::timeline::{Clip, Lane};

/// How a layer mixes with what is under it. The names are those of image editors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Difference,
}

impl Blend {
    pub const ALL: [Self; 7] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::Difference,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
            Self::Darken => "Darken",
            Self::Lighten => "Lighten",
            Self::Difference => "Difference",
        }
    }

    fn mode(self) -> BlendMode {
        match self {
            Self::Normal => BlendMode::SourceOver,
            Self::Multiply => BlendMode::Multiply,
            Self::Screen => BlendMode::Screen,
            Self::Overlay => BlendMode::Overlay,
            Self::Darken => BlendMode::Darken,
            Self::Lighten => BlendMode::Lighten,
            Self::Difference => BlendMode::Difference,
        }
    }
}

/// A mark in its layer.
#[derive(Clone, Debug)]
pub struct Placed {
    /// What chance knows the mark by. It never changes, so that removing or
    /// moving other marks leaves this one as it is. It grows with time.
    pub id: usize,
    /// The patch it was made with, among those of the rack, for it to follow.
    pub maker: Option<u32>,
    /// Shared, for the history to cost little.
    pub mark: Arc<Mark>,
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    /// Keeps the hand away.
    pub locked: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub marks: Vec<Placed>,
    /// When it is in the film, in order, or `None` for all the time.
    pub clips: Option<Vec<Clip>>,
    /// What moves in it as the film goes.
    pub lanes: Vec<Lane>,
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            blend: Blend::Normal,
            marks: Vec::new(),
            clips: None,
            lanes: Vec::new(),
        }
    }

    /// Whether some of it was drawn with the paper. This erases the layer, and
    /// shows what is under it.
    pub fn erases(&self) -> bool {
        self.marks.iter().any(|p| p.mark.settings.ink == Ink::Paper)
    }

    /// Whether drawing its marks straight on what is under it gives the same.
    pub fn is_plain(&self) -> bool {
        self.opacity >= 1.0 && self.blend == Blend::Normal
    }
}

/// Lays some rows of a picture over the same rows of another one.
pub fn lay(
    onto: &mut Pixmap,
    from: &Pixmap,
    opacity: f32,
    blend: Blend,
    rows: std::ops::Range<usize>,
) {
    let width = onto.width();
    let row = width as usize * 4;
    if rows.is_empty() || (from.width(), from.height()) != (width, onto.height()) {
        return;
    }
    let paint = PixmapPaint { opacity, blend_mode: blend.mode(), ..PixmapPaint::default() };
    let work = |onto: &mut [u8], from: &[u8]| {
        if blend == Blend::Normal {
            return raster::lay(onto, from, opacity);
        }
        let high = (onto.len() / row) as u32;
        if let (Some(mut onto), Some(from)) =
            (PixmapMut::from_bytes(onto, width, high), PixmapRef::from_bytes(from, width, high))
        {
            onto.draw_pixmap(0, 0, from, &paint, Transform::identity(), None);
        }
    };
    let area = rows.start * row..rows.end * row;
    let (onto, from) = (&mut onto.data_mut()[area.clone()], &from.data()[area]);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let band = rows.len().div_ceil(cores * 2).max(64) * row;
    if onto.len() <= band {
        return work(onto, from);
    }
    let bands = Mutex::new(onto.chunks_mut(band).zip(from.chunks(band)));
    let hand = || {
        loop {
            let next = bands.lock().ok().and_then(|mut b| b.next());
            let Some((onto, from)) = next else { break };
            work(onto, from);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..cores {
            scope.spawn(hand);
        }
        hand();
    });
}
