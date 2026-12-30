//! Nigredo: a sketching instrument for the shapeless first stage of an idea.
//!
//! A drawing is a seed plus a list of [`Mark`]s. A mark keeps the *gesture* and
//! the settings it was made with, never the resulting outline: [`Mark::expand`]
//! turns it into shapes, drawing its chance from the seed. The same seed gives
//! the same drawing, and a new seed gives the same gestures a different body.

mod affects;
pub mod chance;
pub mod clock;
pub mod dial;
pub mod drawing;
pub mod effect;
pub mod export;
pub mod film;
pub mod flood;
pub mod geometry;
pub mod layer;
pub mod listen;
pub mod live;
pub mod mark;
pub mod media;
pub mod packed;
pub mod patch;
pub mod pen;
pub mod project;
mod raster;
pub mod render;
pub mod set;
pub mod timeline;
mod tools;
pub mod track;

pub use drawing::{Clock, Drawing, Scene};
pub use effect::{Effect, Filter};
pub use layer::{Blend, Group, Layer, Placed};
pub use mark::{Again, Colour, Ink, Mark, Mirror, ROUND, Sample, Settings, Shape, Tool};
pub use patch::Patch;
pub use timeline::{Clip, Lane, Side, Target, Transition, Way};
