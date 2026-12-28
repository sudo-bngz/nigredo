//! The files of the drawings: which one is open, whether it is up to date, the
//! recent ones, and what is kept aside in case the program stops badly.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nigredo::dial::{DIALS, Dial};
use nigredo::live::Scene;
use nigredo::project::{EXTENSION, Project, Stand, Version, replace};
use nigredo::track::Track;
use nigredo::{Colour, Drawing, Effect, Group, Layer};

use crate::sheet::Sheet;
use crate::surface::same;

/// How often the drawing is kept aside, when it changes.
const PACE: Duration = Duration::from_secs(10);
const RECENT: usize = 8;
/// How many versions that nobody asked for are kept.
const ASIDE: usize = 3;

/// What a file would hold, as far as the question "save it?" goes. The marks are
/// shared with the drawing, so this costs little to keep and to compare.
#[derive(Clone)]
pub struct Print {
    pub versions: Vec<Version>,
    pub layers: Vec<Layer>,
    pub groups: Vec<Group>,
    pub scenes: Vec<Scene>,
    pub dials: [Dial; DIALS],
    pub effects: Vec<Effect>,
    pub patches: Vec<Stand>,
    pub seed: u64,
    pub paper: Colour,
    pub sheet: Option<Sheet>,
    pub track: Option<(Arc<Track>, f32)>,
    /// The tempo, the bars and the length of the loop.
    pub beat: (f32, u32, f32),
}

impl PartialEq for Print {
    fn eq(&self, o: &Self) -> bool {
        let track = |p: &Self| p.track.as_ref().map(|(t, from)| (Arc::as_ptr(t), *from));
        let layer = |(a, b): (&Layer, &Layer)| {
            let look = |l: &Layer| (l.visible, l.locked, l.opacity, l.blend, l.group);
            let time = a.clips == b.clips && a.lanes == b.lanes && a.effects == b.effects;
            a.name == b.name && look(a) == look(b) && time && same(&a.marks, &b.marks)
        };
        (self.seed, self.paper, self.sheet, self.beat) == (o.seed, o.paper, o.sheet, o.beat)
            && self.versions == o.versions
            && self.dials == o.dials
            && self.patches == o.patches
            && self.groups == o.groups
            && self.scenes == o.scenes
            && self.effects == o.effects
            && track(self) == track(o)
            && self.layers.len() == o.layers.len()
            && self.layers.iter().zip(&o.layers).all(layer)
    }
}

/// One drawing of this session. Clearing the sheet begins another, and undo can
/// go back to the first: each keeps its own file.
#[derive(Default)]
struct Doc {
    path: Option<PathBuf>,
    saved: Option<Print>,
    versions: Vec<Version>,
}

pub struct Files {
    docs: Vec<Doc>,
    now: usize,
    pub recent: Vec<PathBuf>,
    /// Where the program keeps its own files.
    home: Option<PathBuf>,
    /// Held for as long as the program runs: it tells the others that the
    /// drawing kept under this name still has somebody.
    lock: Option<(File, PathBuf)>,
    aside: Option<Print>,
    /// The next start has something to bring back.
    left: bool,
    last: Instant,
}

impl Files {
    pub fn new() -> Self {
        let home = dirs::data_dir().map(|d| d.join("nigredo"));
        let recent = home.as_ref().and_then(|h| std::fs::read(h.join("recent.json")).ok());
        Self {
            docs: vec![Doc::default()],
            now: 0,
            recent: recent.and_then(|r| serde_json::from_slice(&r).ok()).unwrap_or_default(),
            lock: home.as_ref().and_then(|h| own_lock(h)),
            home,
            aside: None,
            left: false,
            last: Instant::now(),
        }
    }

    /// Which drawing of the session this is, for undo to come back to it.
    pub fn which(&self) -> usize {
        self.now
    }

    pub fn back_to(&mut self, which: usize) {
        self.now = which.min(self.docs.len() - 1);
    }

    /// From the oldest.
    pub fn versions(&self) -> &[Version] {
        &self.docs[self.now].versions
    }

    pub fn put_versions(&mut self, versions: Vec<Version>) {
        self.docs[self.now].versions = versions;
    }

    /// Returns its place.
    pub fn keep_version(&mut self, drawing: Arc<Drawing>) -> usize {
        let all = &mut self.docs[self.now].versions;
        let taken = |n: &usize| all.iter().any(|v| v.name == format!("Version {n}"));
        let n = (1..).find(|n| !taken(n)).unwrap_or(1);
        all.push(Version { name: format!("Version {n}"), time: seconds(), kept: true, drawing });
        all.len() - 1
    }

    /// Sets aside the end of steps that others take the place of.
    pub fn set_aside(&mut self, steps: usize, drawing: Arc<Drawing>) {
        let all = &mut self.docs[self.now].versions;
        let name = format!("Set aside, {steps} steps");
        all.push(Version { name, time: seconds(), kept: false, drawing });
        if all.iter().filter(|v| !v.kept).count() > ASIDE
            && let Some(k) = all.iter().position(|v| !v.kept)
        {
            all.remove(k);
        }
    }

    pub fn rename_version(&mut self, k: usize, name: String) {
        if let Some(v) = self.docs[self.now].versions.get_mut(k) {
            (v.name, v.kept) = (name, true);
        }
    }

    pub fn remove_version(&mut self, k: usize) {
        let all = &mut self.docs[self.now].versions;
        if k < all.len() {
            all.remove(k);
        }
    }

    /// Begins a drawing that has no file yet.
    pub fn begin(&mut self) {
        let doc = &self.docs[self.now];
        let fresh = doc.path.is_none() && doc.saved.is_none() && doc.versions.is_empty();
        if !fresh {
            self.docs.push(Doc::default());
            self.now = self.docs.len() - 1;
        }
    }

    /// Takes a drawing that was just read from this file.
    pub fn opened(&mut self, path: Option<PathBuf>, print: Option<Print>) {
        let versions = std::mem::take(&mut self.docs[self.now].versions);
        self.docs = vec![Doc { path, saved: print, versions }];
        self.now = 0;
        self.remember();
    }

    pub fn saved(&mut self, path: PathBuf, print: Print) {
        let doc = &mut self.docs[self.now];
        (doc.path, doc.saved) = (Some(path), Some(print));
        self.remember();
        self.forget_aside();
    }

    pub fn path(&self) -> Option<&Path> {
        self.docs[self.now].path.as_deref()
    }

    /// The name of the file without its folder and its end.
    pub fn name(&self) -> Option<String> {
        self.path()?.file_stem().map(|n| n.to_string_lossy().into_owned())
    }

    /// Whether something would be lost without saving.
    pub fn is_changed(&self, now: &Print) -> bool {
        match &self.docs[self.now].saved {
            Some(saved) => saved != now,
            None => now.layers.iter().any(|l| !l.marks.is_empty()) || !now.versions.is_empty(),
        }
    }

    /// Follows changes that are not the person's, such as a track that arrives.
    pub fn take_as_saved(&mut self, print: Print) {
        self.docs[self.now].saved = Some(print);
    }

    fn remember(&mut self) {
        let Some(path) = self.path().map(Path::to_owned) else {
            return;
        };
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT);
        // Only a convenience: without it, the files are still there.
        if let Some(home) = &self.home
            && let Ok(text) = serde_json::to_string(&self.recent)
        {
            let _ = std::fs::create_dir_all(home);
            let _ = replace(&home.join("recent.json"), &text);
        }
    }

    pub fn dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new().add_filter("Nigredo drawing", &[EXTENSION]);
        let folder = self.path().or(self.recent.first().map(PathBuf::as_path));
        match folder.and_then(Path::parent).filter(|f| f.is_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    /// In how long the drawing has to be kept aside, if it has to.
    pub fn wait(&self, now: &Print) -> Option<Duration> {
        let kept = !self.is_changed(now) || self.aside.as_ref() == Some(now);
        (!kept).then(|| PACE.saturating_sub(self.last.elapsed()) + Duration::from_millis(50))
    }

    /// Keeps the drawing aside without waiting.
    pub fn hurry(&mut self) {
        self.last = self.last.checked_sub(PACE * 2).unwrap_or(self.last);
    }

    /// Whether it is time to keep the drawing aside.
    pub fn is_due(&self) -> bool {
        self.last.elapsed() > PACE
    }

    /// Keeps the drawing aside, away from its file: only a crash brings it back.
    pub fn keep_aside(&mut self, now: &Print, project: Project) {
        self.last = Instant::now();
        let Some((_, lock)) = &self.lock else {
            return;
        };
        if !self.is_changed(now) {
            self.forget_aside();
        } else if self.aside.as_ref() != Some(now) {
            self.aside = Some(now.clone());
            let path = lock.with_extension(EXTENSION);
            // Away from the hand: a large drawing takes a moment.
            std::thread::spawn(move || replace(&path, &project.to_text(None)));
        }
    }

    /// Keeps the drawing for the next start, now that the program ends.
    pub fn leave_aside(&mut self, project: &Project) {
        if let Some((_, lock)) = &self.lock {
            let path = lock.with_extension(EXTENSION);
            self.left = replace(&path, &project.to_text(None)).is_ok();
        }
    }

    pub fn forget_aside(&mut self) {
        self.aside = None;
        if let Some((_, lock)) = &self.lock {
            let _ = std::fs::remove_file(lock.with_extension(EXTENSION));
        }
    }

    /// A drawing left by a program that did not end well.
    pub fn lost(&self) -> Option<PathBuf> {
        let folder = self.home.as_ref()?.join("aside");
        let mine = self.lock.as_ref().map(|(_, path)| path.with_extension(EXTENSION));
        let mut left: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == EXTENSION) && Some(p) != mine.as_ref())
            // Unless its program still runs.
            .filter(|p| match File::open(p.with_extension("lock")) {
                Ok(lock) => !matches!(lock.try_lock(), Err(TryLockError::WouldBlock)),
                Err(_) => true,
            })
            .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
        left.sort();
        left.pop().map(|(_, path)| path)
    }

    /// Removes such a drawing, once it was opened or refused.
    pub fn discard(path: &Path) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("lock"));
    }
}

impl Drop for Files {
    /// When the program ends well, nothing has to be brought back.
    fn drop(&mut self) {
        if let Some((_, lock)) = self.lock.as_ref().filter(|_| !self.left) {
            Self::discard(&lock.with_extension(EXTENSION));
        }
    }
}

/// Now, in seconds since 1970.
pub fn seconds() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs())
}

fn own_lock(home: &Path) -> Option<(File, PathBuf)> {
    let folder = home.join("aside");
    std::fs::create_dir_all(&folder).ok()?;
    // A number of a process comes back one day, so the time is in the name too.
    let time = std::time::UNIX_EPOCH.elapsed().ok()?.as_secs();
    let path = folder.join(format!("{time}-{}.lock", std::process::id()));
    let file = File::create(&path).ok()?;
    file.try_lock().ok()?;
    Some((file, path))
}
