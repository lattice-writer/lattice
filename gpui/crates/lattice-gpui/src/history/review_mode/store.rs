//! Track changes for each open project (`src/history/review-mode-store.ts`):
//! whether it is on, the base each text file is reviewed against, and who
//! wrote into it since.
//!
//! The bases live in `.research/review/` (lattice-core's
//! `project::tracking`), never in the writer's files: those hold the edited
//! text, as a document in Word does with Track Changes on. Turning tracking
//! on copies every text file in; accepting a change rewrites that file's
//! copy; turning it off deletes the folder and leaves the files as they are.
//!
//! An open file's base is held by its editor too (`editor_panel/review_marks.rs`),
//! so an accept is one undo step there; the editor writes it back here, and
//! this writes it to disk, a moment later so an Accept all or a run of
//! accepts is one write. Files that are not open keep theirs only here.
//!
//! [`observe`] is told of every text a file is seen to hold, and by whom;
//! [`decide`] accepts and rejects files no editor holds.
//!
//! One store per app, holding each project by its root, so every window and
//! every editor on a project sees one tracking.

mod decide;
mod observe;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task, WeakEntity,
};
use lattice_core::project::{self, Authorship, Tracking};
use lattice_i18n::t;

pub use decide::Kept;
pub use observe::{Change, Source};

use super::diff;
use crate::editor_panel::EditorPanel;

/// How long a base waits before it is written, so an Accept all or a run of
/// accepts is one write.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// What one project's tracking is.
#[derive(Default)]
struct ProjectReview {
    active: bool,
    /// On for the Agent's changes alone (the setting), so what the writer
    /// types is accepted as typed.
    automatic: bool,
    /// The PDF panel shows the PDF with the changes marked instead of the
    /// paper's own; on when the writer turns tracking on.
    marked: bool,
    /// Something the writer should know: a co-author's edit landed in text
    /// they had changed.
    notice: Option<SharedString>,
    /// Counts the bases written to disk, so the PDF with changes marked
    /// follows an accept.
    revision: u64,
    bases: HashMap<String, String>,
    /// Files left without a base that are not new: never tracked.
    excluded: HashSet<String>,
    authors: HashMap<String, Authorship>,
    /// The files with changes waiting.
    changes: BTreeMap<String, Change>,
    /// HEAD's last move as last seen, so a switch of versions is told from
    /// an edit.
    head: Option<String>,
    /// A restore from History is writing: when it was asked for, and the one
    /// file it restores, if only one.
    restoring: Option<(Instant, Option<String>)>,
    /// When tracking was turned on, naming it apart from an earlier time;
    /// none while it is off.
    session: Option<SharedString>,
    /// Files waiting to be written, by path, each with the number of the
    /// timer that writes it (a later change restarts the wait).
    pending: HashMap<String, u64>,
    timers: u64,
    /// Bumped by every load, start and stop, so a later one wins.
    generation: u64,
}

/// A write an MCP client is about to make.
struct Expected {
    root: PathBuf,
    path: String,
    /// None when the client edits a page, whose text is not known ahead.
    text: Option<String>,
    by: String,
    at: Instant,
}

#[derive(Default)]
pub struct ReviewModes {
    projects: HashMap<PathBuf, ProjectReview>,
    expected: Vec<Expected>,
    /// When the Agent panel's last turn ended in a project: a write it made
    /// is seen a moment later.
    turn_ended: HashMap<PathBuf, Instant>,
    /// Every editor following a tracked project: a file with unsaved edits
    /// is its editor's to report.
    editors: Vec<WeakEntity<EditorPanel>>,
    /// The setting as last heard.
    marking: bool,
}

struct ReviewGlobal(Entity<ReviewModes>);

impl Global for ReviewGlobal {}

/// The app's tracking, made on first use.
pub fn store(cx: &mut App) -> Entity<ReviewModes> {
    if let Some(global) = cx.try_global::<ReviewGlobal>() {
        return global.0.clone();
    }
    let store = cx.new(|cx| {
        cx.observe_global::<crate::settings::AppSettings>(ReviewModes::setting_changed)
            .detach();
        ReviewModes {
            marking: marks_agent_changes(cx),
            ..ReviewModes::default()
        }
    });
    cx.set_global(ReviewGlobal(store.clone()));
    store
}

pub fn try_store(cx: &App) -> Option<Entity<ReviewModes>> {
    cx.try_global::<ReviewGlobal>()
        .map(|global| global.0.clone())
}

/// The editor's text has `\n` line breaks whatever the file has; so must
/// its base.
fn editor_text(text: &str) -> String {
    crate::editor_panel::normalize_breaks(text)
}

/// Whether the setting that marks the Agent's changes is on.
fn marks_agent_changes(cx: &App) -> bool {
    cx.try_global::<crate::settings::AppSettings>()
        .is_some_and(|settings| settings.settings.mark_agent_changes)
}

/// A host call that failed, told to the writer: their tracked changes depend
/// on it.
fn report(message: &str, cx: &mut App) {
    crate::notices::show(
        crate::notices::Notice::new(
            lattice_ui::components::ToastLevel::Error,
            crate::host_errors::text(message),
        )
        .source(t!("Track changes")),
        cx,
    );
}

impl ReviewModes {
    fn project(&self, root: &Path) -> Option<&ProjectReview> {
        self.projects.get(root)
    }

    fn on(&self, root: &Path) -> Option<&ProjectReview> {
        self.project(root).filter(|review| review.active)
    }

    /// Whether changes are tracked in `root`.
    pub fn active(&self, root: &Path) -> bool {
        self.on(root).is_some()
    }

    /// Whether they are tracked for the Agent's changes alone.
    pub fn automatic(&self, root: &Path) -> bool {
        self.on(root).is_some_and(|review| review.automatic)
    }

    /// Whether the PDF panel shows `root`'s PDF with the changes marked.
    pub fn marked(&self, root: &Path) -> bool {
        self.on(root).is_some_and(|review| review.marked)
    }

    pub fn notice(&self, root: &Path) -> Option<SharedString> {
        self.project(root).and_then(|review| review.notice.clone())
    }

    /// Counts the bases written, so the marked PDF follows an accept.
    pub fn revision(&self, root: &Path) -> u64 {
        self.project(root).map_or(0, |review| review.revision)
    }

    /// The tracking now on, named by when it was turned on.
    pub fn session(&self, root: &Path) -> Option<SharedString> {
        self.on(root).and_then(|review| review.session.clone())
    }

    /// `path`'s base: none when tracking is off, the file is not tracked, or
    /// it is new.
    pub fn base_for(&self, root: &Path, path: &str) -> Option<String> {
        self.on(root)?.bases.get(path).cloned()
    }

    pub fn register(&mut self, editor: WeakEntity<EditorPanel>) {
        self.editors.retain(|editor| editor.upgrade().is_some());
        self.editors.push(editor);
    }

    /// The editors open in `root`, each with its file; `except` is one being
    /// updated, which cannot be read.
    pub fn editors_in(
        &self,
        root: &Path,
        except: Option<EntityId>,
        cx: &App,
    ) -> Vec<(String, Entity<EditorPanel>)> {
        self.editors
            .iter()
            .filter_map(WeakEntity::upgrade)
            .filter(|editor| Some(editor.entity_id()) != except)
            .filter_map(|editor| {
                let panel = editor.read(cx);
                (panel.project_root(cx) == root)
                    .then(|| panel.relative().to_string())
                    .map(|path| (path, editor.clone()))
            })
            .collect()
    }

    fn adopt(&mut self, root: &Path, loaded: Option<Tracking>, cx: &mut Context<Self>) {
        let pending: Vec<String> = self
            .project(root)
            .map(|review| review.pending.keys().cloned().collect())
            .unwrap_or_default();
        for path in pending {
            if let Some(write) = self.flush_one(root, &path, cx) {
                write.detach();
            }
        }
        let review = self.projects.entry(root.to_path_buf()).or_default();
        let same = review.active;
        review.active = loaded.is_some();
        review.changes.clear();
        review.authors.clear();
        review.head = None;
        review.notice = None;
        match loaded {
            Some(loaded) => {
                review.bases = loaded
                    .bases
                    .into_iter()
                    .map(|(path, base)| (path, editor_text(&base)))
                    .collect();
                review.excluded = loaded.excluded.into_iter().collect();
                review.session = Some(loaded.started_at.into());
                review.automatic = loaded.automatic;
                review.marked = !loaded.automatic && (!same || review.marked);
                self.reconcile(root, None, cx);
            }
            None => {
                review.bases.clear();
                review.excluded.clear();
                review.session = None;
                review.automatic = false;
                review.marked = false;
            }
        }
        cx.notify();
    }

    /// Read whether changes are tracked in `root`; a later load or switch
    /// wins. With the setting on and tracking off, it starts.
    pub fn load(&mut self, root: &Path, cx: &mut Context<Self>) {
        let review = self.projects.entry(root.to_path_buf()).or_default();
        review.generation += 1;
        let generation = review.generation;
        let read_root = root.to_path_buf();
        let read = cx
            .background_executor()
            .spawn(async move { project::load_tracking(&read_root) });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            this.update(cx, |this, cx| {
                if this.projects.get(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                match loaded {
                    Ok(loaded) => {
                        let off = loaded.is_none();
                        this.adopt(&root, loaded, cx);
                        if off && marks_agent_changes(cx) {
                            this.start(&root, true, cx);
                        }
                    }
                    Err(message) => report(&message, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Read `root`'s tracking the first time it is asked about.
    pub fn ensure(&mut self, root: &Path, cx: &mut Context<Self>) {
        if !self.projects.contains_key(root) {
            self.load(root, cx);
        }
    }

    /// Turn tracking on: every file's text now becomes its base. What an
    /// open editor shows, unsaved edits included, is what the writer sees.
    pub fn start(&mut self, root: &Path, automatic: bool, cx: &mut Context<Self>) {
        let review = self.projects.entry(root.to_path_buf()).or_default();
        if review.active {
            return;
        }
        review.generation += 1;
        let generation = review.generation;
        let start_root = root.to_path_buf();
        let started = cx
            .background_executor()
            .spawn(async move { project::start_tracking(&start_root, automatic) });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let started = started.await;
            this.update(cx, |this, cx| {
                if this.projects.get(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                match started {
                    Err(message) => report(&message, cx),
                    Ok(loaded) => {
                        this.adopt(&root, Some(loaded), cx);
                        for (path, editor) in this.editors_in(&root, None, cx) {
                            if this.base_for(&root, &path).is_some() {
                                let text = editor.read(cx).review_text(cx);
                                this.set_base(&root, &path, editor_text(&text), cx);
                            }
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Turn tracking off: the files stay as they are and the bases are
    /// deleted. With the setting on, it goes on for the Agent's changes.
    /// When they could not be deleted, tracking is read back as the disk has
    /// it.
    pub fn stop(&mut self, root: &Path, cx: &mut Context<Self>) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        if !review.active {
            return;
        }
        review.generation += 1;
        let generation = review.generation;
        review.pending.clear();
        self.adopt(root, None, cx);
        let stop_root = root.to_path_buf();
        let stopped = cx
            .background_executor()
            .spawn(async move { project::stop_tracking(&stop_root) });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let stopped = stopped.await;
            this.update(cx, |this, cx| {
                let current =
                    this.projects.get(&root).map(|review| review.generation) == Some(generation);
                match stopped {
                    Err(message) => {
                        report(&message, cx);
                        if current {
                            this.load(&root, cx);
                        }
                    }
                    Ok(()) if current && marks_agent_changes(cx) => this.start(&root, true, cx),
                    Ok(()) => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// The writer's own Track changes, or back to the setting's: the bases
    /// and what waits stay.
    pub fn set_automatic(&mut self, root: &Path, automatic: bool, cx: &mut Context<Self>) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        if !review.active || review.automatic == automatic {
            return;
        }
        review.automatic = automatic;
        review.marked = !automatic;
        cx.notify();
        let save_root = root.to_path_buf();
        let saved = cx
            .background_executor()
            .spawn(async move { project::set_tracking_automatic(&save_root, automatic) });
        cx.spawn(async move |_, cx| {
            if let Err(message) = saved.await {
                cx.update(|cx| report(&message, cx));
            }
        })
        .detach();
    }

    /// The setting changed: tracking for the Agent's changes starts or stops
    /// in every project read. Changes still waiting are kept until decided.
    pub fn setting_changed(&mut self, cx: &mut Context<Self>) {
        let on = marks_agent_changes(cx);
        if std::mem::replace(&mut self.marking, on) == on {
            return;
        }
        let roots: Vec<PathBuf> = self.projects.keys().cloned().collect();
        for root in roots {
            if on && !self.active(&root) {
                self.start(&root, true, cx);
            } else if !on
                && self.automatic(&root)
                && self
                    .on(&root)
                    .is_some_and(|review| review.changes.is_empty())
            {
                self.stop(&root, cx);
            }
        }
    }

    pub fn set_marked(&mut self, root: &Path, marked: bool, cx: &mut Context<Self>) {
        if let Some(review) = self.projects.get_mut(root) {
            let marked = marked && review.active;
            if review.marked != marked {
                review.marked = marked;
                cx.notify();
            }
        }
    }

    pub fn set_notice(
        &mut self,
        root: &Path,
        notice: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(review) = self.projects.get_mut(root)
            && review.notice != notice
        {
            review.notice = notice;
            cx.notify();
        }
    }

    /// The editor's base for `path` changed: an accept, an undo of one, or a
    /// co-author's edit.
    pub fn set_base(&mut self, root: &Path, path: &str, base: String, cx: &mut Context<Self>) {
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        if review.excluded.contains(path) || review.bases.get(path) == Some(&base) {
            return;
        }
        review.bases.insert(path.to_string(), base);
        self.refresh(root, path, None, cx);
    }

    /// Write `path`'s base and authors a moment from now.
    fn save_soon(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        review.timers += 1;
        let timer = review.timers;
        review.pending.insert(path.to_string(), timer);
        let (save_root, save_path) = (root.to_path_buf(), path.to_string());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let write = this
                .update(cx, |this, cx| {
                    let waiting = this
                        .projects
                        .get(&save_root)
                        .and_then(|review| review.pending.get(&save_path))
                        == Some(&timer);
                    waiting
                        .then(|| this.flush_one(&save_root, &save_path, cx))
                        .flatten()
                })
                .ok()
                .flatten();
            if let Some(write) = write {
                write.await;
            }
        })
        .detach();
    }

    /// Write `path`'s waiting base and authors now.
    fn flush_one(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) -> Option<Task<()>> {
        let review = self.projects.get_mut(root)?;
        review.pending.remove(path)?;
        if !review.active {
            return None;
        }
        let base = review.bases.get(path).cloned();
        let authorship = review
            .authors
            .get(path)
            .filter(|authorship| !authorship.touches.is_empty())
            .cloned();
        let generation = review.generation;
        let (save_root, save_path) = (root.to_path_buf(), path.to_string());
        let write = cx.background_executor().spawn(async move {
            if let Some(base) = base {
                project::save_tracked_base(&save_root, &save_path, &base)?;
            }
            project::save_authorship(&save_root, &save_path, authorship.as_ref())
        });
        let root = root.to_path_buf();
        Some(cx.spawn(async move |this, cx| {
            let written = write.await;
            this.update(cx, |this, cx| match written {
                Err(message) => report(&message, cx),
                Ok(()) => {
                    if let Some(review) = this.projects.get_mut(&root)
                        && review.active
                        && review.generation == generation
                    {
                        review.revision += 1;
                        cx.notify();
                    }
                }
            })
            .ok();
        }))
    }

    /// Write every waiting base now, before something reads them from disk
    /// (the PDF with changes marked). Settles once they are written.
    pub fn flush(&mut self, root: &Path, cx: &mut Context<Self>) -> Task<()> {
        let paths: Vec<String> = self
            .projects
            .get(root)
            .map(|review| review.pending.keys().cloned().collect())
            .unwrap_or_default();
        let writes: Vec<Task<()>> = paths
            .iter()
            .filter_map(|path| self.flush_one(root, path, cx))
            .collect();
        cx.background_executor().spawn(async move {
            for write in writes {
                write.await;
            }
        })
    }

    /// Ask a file or folder's tracking to follow its rename or move.
    pub fn moved(&mut self, root: &Path, changes: &[(String, String)], cx: &mut Context<Self>) {
        if !self.active(root) {
            return;
        }
        self.flush(root, cx).detach();
        for (from, to) in changes {
            self.rekey(root, from, to);
            let (move_root, from, to) = (root.to_path_buf(), from.clone(), to.clone());
            let moved = cx
                .background_executor()
                .spawn(async move { project::move_tracked_bases(&move_root, &from, &to) });
            cx.spawn(async move |_, cx| {
                if let Err(message) = moved.await {
                    cx.update(|cx| report(&message, cx));
                }
            })
            .detach();
        }
        cx.notify();
    }

    fn rekey(&mut self, root: &Path, from: &str, to: &str) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        let renamed = |path: &str| {
            if path == from {
                return Some(to.to_string());
            }
            let rest = path.strip_prefix(from)?.strip_prefix('/')?;
            Some(format!("{to}/{rest}"))
        };
        let paths: HashSet<String> = review
            .bases
            .keys()
            .chain(review.authors.keys())
            .chain(review.changes.keys())
            .chain(review.excluded.iter())
            .filter(|path| renamed(path).is_some())
            .cloned()
            .collect();
        for path in paths {
            let Some(moved) = renamed(&path) else {
                continue;
            };
            if let Some(base) = review.bases.remove(&path) {
                review.bases.insert(moved.clone(), base);
            }
            if let Some(authors) = review.authors.remove(&path) {
                review.authors.insert(moved.clone(), authors);
            }
            if let Some(change) = review.changes.remove(&path) {
                review.changes.insert(moved.clone(), change);
            }
            if review.excluded.remove(&path) {
                review.excluded.insert(moved);
            }
        }
    }

    /// A sync wrote a co-author's edits into `path`, which went from `before`
    /// to `after` on disk, while no editor has it open: its base moves with
    /// them. An open file's editor carries its own base forward.
    pub fn advance(
        &mut self,
        root: &Path,
        path: &str,
        before: &str,
        after: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(base) = self.base_for(root, path) else {
            return;
        };
        if before == after {
            return;
        }
        let (base, _) = diff::base_after(&base, &editor_text(before), &editor_text(after));
        self.set_base(root, path, base, cx);
    }
}

/// Whether an Overleaf sync of `root` should read its files first, for
/// [`after_sync`]: changes are tracked there.
pub fn reviewing(root: &Path, cx: &App) -> bool {
    try_store(cx).is_some_and(|store| store.read(cx).active(root))
}

/// Before an Overleaf sync, off the main thread: every tracked file's text
/// on disk, for [`after_sync`] to tell what the sync brought.
pub fn before_sync(root: &Path, reviewing: bool) -> Option<BTreeMap<String, String>> {
    reviewing
        .then(|| project::tracked_files(root).ok())
        .flatten()
        .map(|(texts, _)| texts)
}

/// After it: move the base of every file the sync pulled, merged or deleted
/// with what came from Overleaf (`afterSync`), which is not the writer's to
/// review. A file that was not there before is the co-author's whole: it
/// comes in as its base.
pub fn after_sync(
    root: &Path,
    before: Option<BTreeMap<String, String>>,
    paths: &[String],
    cx: &mut App,
) {
    let (Some(before), Some(store)) = (before, try_store(cx)) else {
        return;
    };
    store.update(cx, |store, cx| {
        for path in paths {
            match (before.get(path), project::tracked_text(root, path)) {
                (Some(was), Some(now)) => store.advance(root, path, was, &now, cx),
                (None, Some(now)) => store.set_base(root, path, editor_text(&now), cx),
                (_, None) if !root.join(path).exists() => store.forget(root, path, cx),
                _ => {}
            }
        }
    });
}

/// Ask before turning tracking off with changes waiting: they stop being
/// marked (`confirmStop`).
pub fn confirm_stop(root: PathBuf, cx: &mut App) {
    crate::confirm::ask(
        crate::confirm::Confirm::new(t!("Stop tracking changes?"))
            .body(t!(
                "Your edits stay in the files. The changes waiting for review are no longer marked."
            ))
            .confirm_label(t!("Stop tracking"))
            .on_confirm(move |_, cx| {
                let store = store(cx);
                store.update(cx, |store, cx| store.stop(&root, cx));
            }),
        cx,
    );
}
