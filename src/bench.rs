//! The patches of the rack, side by side. One is in the hand, and the marks that
//! each has made stay linked to it.

use std::sync::Arc;

use nigredo::Patch;
use nigredo::patch::{Group, Module};
use nigredo::project::Stand;

pub struct Bench {
    stands: Vec<Stand>,
    at: usize,
    /// The one in the hand came from the toolbar, and nobody touched it since.
    pub fresh: bool,
    /// Whether turning a knob changes all the marks of the patch, or only one.
    pub all: bool,
    /// The last one that was removed, for undo.
    removed: Option<(usize, Stand)>,
}

impl Default for Bench {
    fn default() -> Self {
        Self { stands: vec![Stand::default()], at: 0, fresh: true, all: false, removed: None }
    }
}

impl Bench {
    pub fn of(mut stands: Vec<Stand>, at: usize) -> Self {
        if stands.is_empty() {
            stands.push(Stand::default());
        }
        // A drawing that never used the rack has an empty one.
        let fresh = stands.len() == 1 && draws(&stands[0].patch).next().is_none();
        Self { at: at.min(stands.len() - 1), stands, fresh, ..Self::default() }
    }

    pub fn stands(&self) -> &[Stand] {
        &self.stands
    }

    pub fn at(&self) -> usize {
        self.at
    }

    /// The number of the one in the hand, which its marks know it by.
    pub fn id(&self) -> u32 {
        self.stands[self.at].id
    }

    pub fn patch(&self) -> &Arc<Patch> {
        &self.stands[self.at].patch
    }

    pub fn put(&mut self, patch: Arc<Patch>) {
        self.stands[self.at].patch = patch;
        self.fresh = false;
        self.removed = None;
    }

    pub fn choose(&mut self, i: usize) {
        if i < self.stands.len() && i != self.at {
            self.at = i;
            self.fresh = false;
        }
    }

    pub fn find(&self, same: impl Fn(&Stand) -> bool) -> Option<usize> {
        self.stands.iter().position(same)
    }

    /// Adds a patch beside the one in the hand, and takes it.
    pub fn add(&mut self, patch: Arc<Patch>, name: Option<String>) {
        let removed = self.removed.iter().map(|(_, s)| s.id);
        let id = self.stands.iter().map(|s| s.id).chain(removed).max().map_or(0, |id| id + 1);
        self.at += 1;
        self.stands.insert(self.at, Stand { id, name, patch });
        self.fresh = false;
    }

    /// The last one stays: there is always something to draw with.
    pub fn remove(&mut self, i: usize) {
        if self.stands.len() > 1 && i < self.stands.len() {
            self.removed = Some((i, self.stands.remove(i)));
            if self.at > i || self.at == self.stands.len() {
                self.at -= 1;
            }
            self.fresh = false;
        }
    }

    pub fn can_restore(&self) -> bool {
        self.removed.is_some()
    }

    /// Brings back the one that was just removed.
    pub fn restore(&mut self) -> bool {
        let Some((i, stand)) = self.removed.take() else {
            return false;
        };
        self.at = i.min(self.stands.len());
        self.stands.insert(self.at, stand);
        true
    }

    /// An empty name gives it back the one of what it does.
    pub fn rename(&mut self, i: usize, name: &str) {
        if let Some(stand) = self.stands.get_mut(i) {
            stand.name = Some(name.trim().to_owned()).filter(|n| !n.is_empty());
        }
    }

    /// What they are called, each in its own way.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for stand in &self.stands {
            let name = stand.name.clone().unwrap_or_else(|| describe(&stand.patch));
            let taken = |n: &str| names.iter().any(|other| other == n);
            let free = (2..).map(|n| format!("{name} {n}")).find(|n| !taken(n));
            names.push(if taken(&name) { free.unwrap_or(name) } else { name });
        }
        names
    }
}

fn draws(patch: &Patch) -> impl Iterator<Item = &Module> {
    patch.modules.iter().filter(|m| m.kind.spec().group == Group::Create)
}

/// The tools of a patch, which say best what it draws.
fn describe(patch: &Patch) -> String {
    let mut names: Vec<&str> = Vec::new();
    for m in draws(patch).filter(|m| !m.off) {
        let name = m.kind.spec().name;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    match names[..] {
        [] => "Empty".into(),
        [one] => one.into(),
        [one, two] => format!("{one} + {two}"),
        [one, ..] => format!("{one} + {}", names.len() - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_keep_their_numbers_and_come_back() {
        let mut b = Bench::default();
        let made = |i: usize| Arc::new((nigredo::patch::PRESETS[i].make)());
        b.put(made(0));
        b.add(made(1), Some("Mine".into()));
        b.add(made(1), Some("Mine".into()));
        assert_eq!((b.at(), b.id()), (2, 2));
        assert_eq!(b.names()[1..], ["Mine", "Mine 2"]);
        b.choose(0);
        b.add(made(2), None);
        // In its place beside the first, with a number of its own.
        let ids = |b: &Bench| b.stands().iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!((b.at(), ids(&b)), (1, vec![0, 3, 1, 2]));
        b.remove(3);
        assert_eq!((b.at(), ids(&b)), (1, vec![0, 3, 1]));
        b.add(made(0), None);
        assert_eq!(b.id(), 4, "the number of the removed one is not taken");
        b.remove(0);
        assert!((b.at(), ids(&b)) == (1, vec![3, 4, 1]) && b.restore() && !b.restore());
        assert_eq!((b.at(), ids(&b)), (0, vec![0, 3, 4, 1]));
        b.rename(0, "  ");
        assert_eq!(b.names()[0], "Ink + Dry Brush");
        assert!(
            Bench::of(vec![Stand::default()], 4).fresh && !Bench::of(b.stands().into(), 1).fresh
        );
        (0..9).for_each(|_| b.remove(0));
        assert_eq!(b.stands().len(), 1);
    }
}
