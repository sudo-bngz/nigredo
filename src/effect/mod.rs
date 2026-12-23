//! What can be done to a picture once it is drawn: its colours, and filters.
//!
//! A layer, a group and the whole sheet each have a list of effects, from the
//! first to the last. Sizes are in points of the sheet, so that a picture looks
//! the same whatever its resolution.

mod canvas;
mod looks;
mod run;
mod spec;

use serde::{Deserialize, Serialize};

pub use looks::{LOOKS, Look};
pub use run::{Lens, apply};
pub use spec::{Family, Filter, Spec};

use crate::patch::{Curve, Knob};

/// How much of the effect there is: the last knob of all of them.
pub const MIX: Knob =
    Knob { name: "Mix", low: 0.0, high: 100.0, rest: 100.0, curve: Curve::Linear, jack: true };

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    /// What the lines of the arrangement know it by.
    pub id: u32,
    pub filter: Filter,
    #[serde(default)]
    pub off: bool,
    /// The positions of its knobs, from 0 to 1, and that of the mix.
    pub knobs: Vec<f32>,
}

impl Effect {
    pub fn new(filter: Filter) -> Self {
        let rest = |k: &Knob| k.position(k.rest);
        let knobs = filter.spec().knobs.iter().map(rest).chain([1.0]).collect();
        Self { id: 0, filter, off: false, knobs }
    }

    /// The same with these values, in the order of its knobs.
    pub fn with(mut self, values: &[f32]) -> Self {
        for (i, v) in values.iter().enumerate() {
            if let (Some(k), Some(at)) = (self.filter.knob(i), self.knobs.get_mut(i)) {
                *at = k.position(*v);
            }
        }
        self
    }

    pub fn value(&self, i: usize) -> f32 {
        let knob = self.filter.knob(i).unwrap_or(&MIX);
        knob.value(self.knobs.get(i).copied().unwrap_or(knob.position(knob.rest)))
    }

    /// Whether it changes by itself as the film goes.
    pub fn lives(&self) -> bool {
        let speed = |k: &Knob| matches!(k.name, "Rate" | "Speed");
        let at = self.filter.spec().knobs.iter().position(speed);
        !self.off && at.is_some_and(|i| self.value(i).abs() > 0.01)
    }

    /// Makes what a file says safe.
    pub fn repair(&mut self) {
        let usual = Self::new(self.filter).knobs;
        let said = std::mem::take(&mut self.knobs);
        self.knobs = usual;
        for (at, v) in self.knobs.iter_mut().zip(said) {
            if v.is_finite() {
                *at = v.clamp(0.0, 1.0);
            }
        }
    }
}

/// Gives an effect a number that no other has in this list.
pub fn number(list: &[Effect], mut effect: Effect) -> Effect {
    effect.id = list.iter().map(|e| e.id + 1).max().unwrap_or(1);
    effect
}
