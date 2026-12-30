//! Takes the pictures and the videos of others into the drawing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{Context, Ui};
use nigredo::geometry::{Bounds, pt};
use nigredo::mark::Import;
use nigredo::media::{self, LONGEST, Media, PICTURES, SOUNDS, VIDEOS};
use nigredo::project::EXTENSION;
use nigredo::{Mark, Placed, Sample, Settings};

use crate::app::{App, Next};
use crate::icons;

/// What is read in the background, one file after the other.
#[derive(Default)]
pub struct Importer {
    jobs: Vec<Job>,
}

struct Job {
    done: Receiver<Done>,
    /// The files that are left, and how far the first of them is, in thousandths.
    left: Vec<String>,
    far: Arc<AtomicU32>,
}

enum Done {
    /// A file that was asked for.
    New(PathBuf, Result<Box<Media>, String>),
    /// One that the drawing knew already.
    Known(Arc<Media>, Result<(), String>),
}

enum Task {
    New(PathBuf),
    Known(Arc<Media>),
}

impl Task {
    fn name(&self) -> String {
        match self {
            Self::New(path) => path.file_name().unwrap_or_default().to_string_lossy().into(),
            Self::Known(media) => media.name.clone(),
        }
    }
}

impl Importer {
    fn begin(&mut self, ctx: &Context, tasks: Vec<Task>) {
        if tasks.is_empty() {
            return;
        }
        let (send, done) = channel();
        let far = Arc::new(AtomicU32::new(0));
        let left = tasks.iter().map(Task::name).collect();
        let (ctx, told) = (ctx.clone(), far.clone());
        std::thread::spawn(move || {
            for task in tasks {
                told.store(0, Ordering::Relaxed);
                let mut report = |share: f32| {
                    let now = (share * 1000.0) as u32;
                    if told.swap(now, Ordering::Relaxed) / 10 != now / 10 {
                        ctx.request_repaint();
                    }
                    true
                };
                let one = match task {
                    Task::New(path) => {
                        let read = Media::read(&path, &mut report);
                        Done::New(path, read.map(Box::new))
                    }
                    Task::Known(media) => {
                        let read = media.load(&mut report);
                        Done::Known(media, read)
                    }
                };
                if send.send(one).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        self.jobs.push(Job { done, left, far });
    }

    /// What is being read, for the person who waits.
    pub fn says(&self) -> Option<String> {
        let job = self.jobs.first()?;
        let far = job.far.load(Ordering::Relaxed) / 10;
        let name = job.left.first()?;
        let more = self.jobs.iter().map(|j| j.left.len()).sum::<usize>() - 1;
        let more = if more > 0 { format!(", then {more} more") } else { String::new() };
        Some(format!("Reading {name}: {far} %{more}"))
    }
}

/// Pictures and videos first, then all the rest.
pub fn sorted(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.into_iter().partition(|p| media::is(p, &PICTURES) || media::is(p, &VIDEOS))
}

/// Without the ending, as the name of a layer.
fn title(name: &str) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy();
    if stem.is_empty() { name.to_owned() } else { stem.chars().take(40).collect() }
}

/// The largest that has the shape of a picture inside the sheet, or the smallest
/// that covers it.
fn laid((w, h): (u32, u32), sheet: Bounds, covers: bool) -> [Sample; 2] {
    let (wide, high) = (sheet.x1 - sheet.x0, sheet.y1 - sheet.y0);
    let (x, y) = (wide / w.max(1) as f32, high / h.max(1) as f32);
    let by = if covers { x.max(y) } else { x.min(y) };
    let (w, h) = (w as f32 * by / 2.0, h as f32 * by / 2.0);
    let c = pt((sheet.x0 + sheet.x1) / 2.0, (sheet.y0 + sheet.y1) / 2.0);
    [pt(c.x - w, c.y - h), pt(c.x + w, c.y + h)].map(|at| Sample {
        at,
        time: 0.0,
        pressure: None,
        sound: 0.0,
    })
}

impl App {
    /// Asks for pictures and videos.
    pub fn ask_for_import(&mut self, ctx: &Context) {
        let all: Vec<&str> = PICTURES.iter().chain(&VIDEOS).copied().collect();
        let dialog = rfd::FileDialog::new()
            .add_filter("Pictures and videos", &all)
            .add_filter("Pictures", &PICTURES)
            .add_filter("Videos", &VIDEOS)
            .add_filter("All files", &["*"]);
        if let Some(paths) = dialog.pick_files() {
            self.import(ctx, paths);
        }
    }

    pub fn import(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        self.importer.begin(ctx, paths.into_iter().map(Task::New).collect());
    }

    /// Takes what was dropped on the window.
    pub fn take_dropped(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        let drawing = paths.iter().find(|p| p.extension().is_some_and(|e| e == EXTENSION));
        if let Some(path) = drawing {
            self.go_to(ctx, Next::Open(path.clone()));
            return;
        }
        let (sounds, others): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|p| media::is(p, &SOUNDS));
        if let Some(path) = sounds.into_iter().next() {
            self.load(ctx, path);
        }
        self.import(ctx, others);
    }

    /// The pictures and the videos of the drawing, each of them once.
    fn media(&self) -> Vec<Arc<Media>> {
        let mut out: Vec<Arc<Media>> = Vec::new();
        for import in self.drawing.placed().filter_map(|p| p.mark.import.as_ref()) {
            if !out.iter().any(|m| Arc::ptr_eq(m, &import.media)) {
                out.push(import.media.clone());
            }
        }
        out
    }

    /// Reads what a drawing that was just opened needs.
    pub fn load_media(&mut self, ctx: &Context) {
        let waits = self.media().into_iter().filter(|m| m.waits());
        self.importer.begin(ctx, waits.map(Task::Known).collect());
    }

    /// Takes what has been read since the last frame.
    pub fn receive_media(&mut self, ui: &Ui) {
        // The hand ends its mark first, and the sheet has to be there.
        if self.wet.is_some() || self.place().x1 <= self.place().x0 {
            return;
        }
        let mut all = Vec::new();
        for job in &mut self.importer.jobs {
            while let Ok(done) = job.done.try_recv() {
                job.left.remove(0);
                all.push(done);
            }
        }
        self.importer.jobs.retain(|j| !j.left.is_empty());
        for done in all {
            match done {
                Done::New(_, Ok(media)) => {
                    let gone =
                        self.media().into_iter().find(|m| m.failed() && m.name == media.name);
                    match gone {
                        Some(gone) => {
                            self.note = format!("{} is back.", media.name);
                            gone.becomes(*media);
                            self.see_again();
                        }
                        None => self.lay_media(ui, *media),
                    }
                }
                Done::New(path, Err(why)) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    // It may be a sound of a kind that is not known.
                    self.note = if why.contains("no picture in it") {
                        format!("{name} has no picture. Music opens sounds.")
                    } else {
                        format!("{name}: {why}")
                    };
                }
                Done::Known(_, Ok(())) => self.see_again(),
                Done::Known(media, Err(_)) => {
                    self.note =
                        format!("{} is missing. Import it again to bring it back.", media.name);
                }
            }
        }
    }

    /// Something that marks hold has changed, though they are the same.
    fn see_again(&mut self) {
        self.forget_pictures();
        if let Some(live) = &mut self.live {
            live.forget_loops();
        }
    }

    /// Puts a picture or a video on a layer of its own.
    fn lay_media(&mut self, ui: &Ui, media: Media) {
        self.settle();
        let name = title(&media.name);
        self.remember_on(icons::picture, "Import", &name);
        let layer = &self.drawing.layers[self.drawing.active];
        let alone = self.drawing.is_empty();
        // A longer loop would slow down what moves already.
        let stands = |p: &Placed| p.mark.import.is_some() || !p.mark.moves();
        let free_loop = self.drawing.placed().all(stands);
        let free = layer.marks.is_empty() && !layer.locked && !layer.is_timed();
        if !free {
            self.add_layer();
        }
        let (size, seconds) = (media.size, media.seconds);
        let sheet = self.place();
        let samples = laid(size, sheet, false).to_vec();
        let mark = Mark {
            settings: Settings { opacity: 1.0, ..Settings::default() },
            patch: None,
            samples,
            centre: pt((sheet.x0 + sheet.x1) / 2.0, (sheet.y0 + sheet.y1) / 2.0),
            again: None,
            place: None,
            twin: None,
            import: Some(Import { media: Arc::new(media), fits: false }),
        };
        let id = self.drawing.next_id();
        let active = self.drawing.active;
        let arranged = self.arranges();
        let now = self.drawing.clock.now;
        let layer = &mut self.drawing.layers[active];
        layer.name = name;
        layer.marks.push(Placed { id, maker: None, mark: Arc::new(mark) });
        if seconds > 0.0 {
            if arranged {
                // At the playhead, for as long as it lasts.
                layer.clips = Some(vec![layer.fresh_clip(now, now + seconds)]);
                if now + seconds > self.length + 0.01 {
                    self.set_end(now + seconds);
                }
            } else if free_loop && self.live.is_none() && self.drawing.excerpt.is_none() {
                // The film is that of the longest video.
                self.set_end(if alone { seconds } else { seconds.max(self.length) });
            }
        }
        self.redraw_layers();
        self.note = if seconds >= LONGEST - 0.1 {
            "Only the first five minutes of this video are used.".into()
        } else {
            String::new()
        };
        if self.live.is_none() {
            self.select.choose(id);
            if seconds > 0.0 && !arranged {
                self.run(ui);
            }
        }
    }

    /// Whether a layer has a picture, and whether it has a video that goes with the
    /// loop, if it has one.
    pub fn imported(&self, i: usize) -> Option<Option<bool>> {
        let marks = self.drawing.layers[i].marks.iter();
        let mut all = marks.filter_map(|p| p.mark.import.as_ref()).peekable();
        all.peek()?;
        Some(all.find(|i| i.media.is_film()).map(|i| i.fits))
    }

    /// Changes the pictures of a layer.
    fn change_imports(&mut self, i: usize, text: &str, change: impl Fn(&mut Mark)) {
        let name = self.drawing.layers[i].name.clone();
        self.settle();
        self.remember_on(icons::picture, text, &name);
        for p in self.drawing.layers[i].marks.iter_mut().filter(|p| p.mark.import.is_some()) {
            change(Arc::make_mut(&mut p.mark));
        }
        self.redraw_layers();
    }

    /// Lays the pictures of a layer in the middle of the sheet, whole or all over it.
    pub fn fit_imports(&mut self, i: usize, covers: bool) {
        let sheet = self.place();
        let text = if covers { "Fill the sheet" } else { "Fit in the sheet" };
        self.change_imports(i, text, |mark| {
            if let Some(import) = &mark.import {
                mark.samples = laid(import.media.size, sheet, covers).to_vec();
                mark.place = None;
            }
        });
    }

    /// Makes the videos of a layer go with the loop, or at their own speed.
    pub fn time_imports(&mut self, i: usize, fits: bool) {
        self.change_imports(i, "Speed of the video", |mark| {
            if let Some(import) = &mut mark.import {
                import.fits = fits;
            }
        });
    }
}
