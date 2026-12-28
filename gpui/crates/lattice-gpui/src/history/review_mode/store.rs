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
//! [`observe`] is told of every text a file is seen to hold, and by whom
//! ([`expect`] knows an MCP client's writes);
//! [`decide`] accepts and rejects whole files; [`undo`] keeps rejections to
//! take back; [`renames`] tells a rename from a deletion and a new file.
//!
//! One store per app, holding each project by its root, so every window and
//! every editor on a project sees one tracking.

mod decide;
mod expect;
mod observe;
mod renames;
mod undo;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use futures::{FutureExt as _, channel::oneshot, future::Shared};

use gpui::{
    App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task, WeakEntity,
};
use lattice_core::{
    git::bridge::Written,
    project::{self, Authorship, Tracking, Untracked},
};
use lattice_i18n::t;

pub use decide::Decision;
pub use observe::{Change, Source, same_content};
pub use undo::{Rejected, Rejection, take_back, undo_orphan};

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
    /// Files with a base that for now cannot be read as text: nothing in
    /// them is shown or decided until they can.
    blocked: HashMap<String, Untracked>,
    /// The texts each decision on a file went between, so the decision and
    /// its undo are not read as the writer typing.
    decided: HashMap<String, Vec<(String, String)>>,
    /// When each file was last heard of: a read of the disk begun earlier
    /// than that is out of date.
    seen_at: HashMap<String, u64>,
    /// When each file's text, base or state last changed: a decision is made
    /// on the version its button showed.
    versions: HashMap<String, u64>,
    /// The rejections that can be taken back, oldest first.
    rejections: Vec<Rejection>,
    /// When anything was last typed or edited.
    typed_at: u64,
    /// Which file on disk each path last was, to follow a rename.
    identities: HashMap<String, (u64, u64)>,
    /// Every file has been read since tracking was loaded, so no changes
    /// waiting means none.
    scanned: bool,
    /// HEAD's last move as last seen, so a switch of versions is told from
    /// an edit.
    head: Option<String>,
    /// The reading `head` came from, so an older one cannot put it back.
    head_at: u64,
    /// When tracking was turned on, naming it apart from an earlier time;
    /// none while it is off.
    session: Option<SharedString>,
    /// Files waiting to be written, by path, each with the number of the
    /// timer that writes it (a later change restarts the wait) and whether
    /// its base changed, not only its authors.
    pending: HashMap<String, (u64, bool)>,
    timers: u64,
    /// Bumped by every load, start and stop, so a later one wins.
    generation: u64,
}

#[derive(Default)]
pub struct ReviewModes {
    projects: HashMap<PathBuf, ProjectReview>,
    expected: Vec<expect::Expected>,
    /// When the Agent panel's last turn ended in a project: a write it made
    /// is seen a moment later.
    turn_ended: HashMap<PathBuf, Instant>,
    /// Every editor following a tracked project: a file with unsaved edits
    /// is its editor's to report.
    editors: Vec<WeakEntity<EditorPanel>>,
    /// The setting as last heard.
    marking: bool,
    /// Orders what is heard about files.
    sequence: u64,
    /// The last of each project's disk work, which the next waits for.
    tails: HashMap<PathBuf, Shared<Task<()>>>,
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
        let review = self.on(root)?;
        if review.blocked.contains_key(path) {
            return None;
        }
        review.bases.get(path).cloned()
    }

    /// Why `path`, though it has a base, cannot be reviewed for now.
    pub fn blocked(&self, root: &Path, path: &str) -> Option<Untracked> {
        self.on(root)?.blocked.get(path).copied()
    }

    /// Every path of `root` with a base or a change.
    pub fn tracked_paths(&self, root: &Path) -> Vec<String> {
        self.on(root).map_or_else(Vec::new, |review| {
            review
                .bases
                .keys()
                .chain(review.changes.keys())
                .cloned()
                .collect()
        })
    }

    /// Run `work` on `root`'s files after all the disk work asked for before
    /// it, so a late save cannot land after a move, a stop or a new start.
    fn queued<T: Send + 'static>(
        &mut self,
        root: &Path,
        work: impl FnOnce() -> T + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<T> {
        let before = self.tails.get(root).cloned();
        let (done, finished) = oneshot::channel::<()>();
        let task = cx.background_executor().spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            let out = work();
            done.send(()).ok();
            out
        });
        let tail = cx.background_executor().spawn(async move {
            finished.await.ok();
        });
        self.tails.insert(root.to_path_buf(), tail.shared());
        task
    }

    /// [`Self::queued`] work nothing waits for, its failure told to the writer.
    fn queued_write(
        &mut self,
        root: &Path,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let written = self.queued(root, work, cx);
        cx.spawn(async move |_, cx| {
            if let Err(message) = written.await {
                cx.update(|cx| report(&message, cx));
            }
        })
        .detach();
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
        self.expected.retain(|expected| !expected.is_in(root));
        let review = self.projects.entry(root.to_path_buf()).or_default();
        let same = review.active;
        review.active = loaded.is_some();
        review.changes.clear();
        review.authors.clear();
        review.blocked.clear();
        review.decided.clear();
        review.seen_at.clear();
        review.identities.clear();
        review.rejections.clear();
        review.scanned = false;
        review.head = None;
        review.head_at = 0;
        review.notice = None;
        match loaded {
            Some(loaded) => {
                review.bases = loaded
                    .bases
                    .into_iter()
                    .map(|(path, base)| (path, editor_text(&base)))
                    .collect();
                review.excluded = loaded.excluded.into_iter().collect();
                // Before any editor reports its text, so none is signed anew.
                review.authors = loaded.authors.into_iter().collect();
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
        let read = self.queued(root, move || project::load_tracking(&read_root), cx);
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
        let started = self.queued(
            root,
            move || project::start_tracking(&start_root, automatic),
            cx,
        );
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
        let stopped = self.queued(root, move || project::stop_tracking(&stop_root), cx);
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
        self.queued_write(
            root,
            move || project::set_tracking_automatic(&save_root, automatic),
            cx,
        );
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
            } else {
                self.settle_off(&root, cx);
            }
        }
    }

    /// With the setting off, tracking it alone turned on stops once nothing
    /// waits, whether that is now, after the last decision or after a reload.
    fn settle_off(&mut self, root: &Path, cx: &mut Context<Self>) {
        let done = !self.marking
            && self.on(root).is_some_and(|review| {
                review.automatic
                    && review.scanned
                    && review.changes.is_empty()
                    && review.blocked.is_empty()
            });
        if done {
            self.stop(root, cx);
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
        self.stamp(root, path);
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        if review.excluded.contains(path) || review.bases.get(path) == Some(&base) {
            return;
        }
        review.bases.insert(path.to_string(), base);
        self.bump(root, path);
        self.save_soon(root, path, true, cx);
        self.refresh(root, path, None, cx);
    }

    pub fn version(&self, root: &Path, path: &str) -> u64 {
        self.project(root)
            .and_then(|review| review.versions.get(path))
            .copied()
            .unwrap_or_default()
    }

    fn bump(&mut self, root: &Path, path: &str) {
        self.sequence += 1;
        if let Some(review) = self.projects.get_mut(root) {
            review.versions.insert(path.to_string(), self.sequence);
        }
    }

    fn stamp(&mut self, root: &Path, path: &str) {
        self.sequence += 1;
        if let Some(review) = self.projects.get_mut(root) {
            review.seen_at.insert(path.to_string(), self.sequence);
        }
    }

    /// Write `path`'s authors, and its base if that changed, a moment from now.
    fn save_soon(&mut self, root: &Path, path: &str, base: bool, cx: &mut Context<Self>) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        review.timers += 1;
        let timer = review.timers;
        let base = base || review.pending.get(path).is_some_and(|(_, base)| *base);
        review.pending.insert(path.to_string(), (timer, base));
        let (save_root, save_path) = (root.to_path_buf(), path.to_string());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let write = this
                .update(cx, |this, cx| {
                    let waiting = this
                        .projects
                        .get(&save_root)
                        .and_then(|review| review.pending.get(&save_path))
                        .is_some_and(|(waiting, _)| *waiting == timer);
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

    /// Write what waits for `path` now.
    fn flush_one(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) -> Option<Task<()>> {
        let review = self.projects.get_mut(root)?;
        let (_, base_changed) = review.pending.remove(path)?;
        if !review.active {
            return None;
        }
        let base = base_changed
            .then(|| review.bases.get(path).cloned())
            .flatten();
        let authorship = review
            .authors
            .get(path)
            .filter(|authorship| !authorship.touches.is_empty() || authorship.deleted.is_some())
            .cloned();
        let generation = review.generation;
        let (save_root, save_path) = (root.to_path_buf(), path.to_string());
        let marks = base.is_some();
        let write = self.queued(
            root,
            move || {
                if let Some(base) = base {
                    project::save_tracked_base(&save_root, &save_path, &base)?;
                }
                project::save_authorship(&save_root, &save_path, authorship.as_ref())
            },
            cx,
        );
        let root = root.to_path_buf();
        Some(cx.spawn(async move |this, cx| {
            let written = write.await;
            this.update(cx, |this, cx| match written {
                Err(message) => report(&message, cx),
                Ok(()) => {
                    if marks
                        && let Some(review) = this.projects.get_mut(&root)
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
            self.stamp(root, from);
            self.stamp(root, to);
            self.bump(root, from);
            self.bump(root, to);
            let (move_root, from, to) = (root.to_path_buf(), from.clone(), to.clone());
            self.queued_write(
                root,
                move || project::move_tracked_bases(&move_root, &from, &to),
                cx,
            );
        }
        // A rename of a file recorded as deleted takes that record back.
        for (_, to) in changes {
            let has_authors = |review: &ProjectReview| review.authors.contains_key(to);
            if self.on(root).is_some_and(has_authors) {
                self.save_soon(root, to, false, cx);
            }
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
            .chain(review.blocked.keys())
            .chain(review.identities.keys())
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
            if let Some(reason) = review.blocked.remove(&path) {
                review.blocked.insert(moved.clone(), reason);
            }
            if let Some(identity) = review.identities.remove(&path) {
                review.identities.insert(moved.clone(), identity);
            }
            if let Some(mut authors) = review.authors.remove(&path) {
                authors.deleted = None;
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

    /// A co-author's edits took `path` from `before` to `after` on disk: its
    /// base moves with them. What the disk holds since is read as anyone's.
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
        let (before, after) = (editor_text(before), editor_text(after));
        if before == after {
            return;
        }
        let (base, _) = diff::base_after(&base, &before, &after);
        if self.holds(root, path).as_deref() == Some(before.as_str()) {
            self.observe(root, path, &after, Source::Coauthor, cx);
        }
        self.set_base(root, path, base, cx);
        self.reconcile(root, Some(vec![path.to_string()]), cx);
    }
}

/// After an Overleaf sync: move the base of every file it pulled, merged or
/// deleted by what it `written` (`afterSync`), which is not the writer's to
/// review. A file that was not there before is the co-author's whole: it
/// comes in as its base.
pub fn after_sync(root: &Path, written: &Written, cx: &mut App) {
    let Some(store) = try_store(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        for (path, (before, after)) in written {
            match (before, after) {
                (Some(before), Some(after)) => store.advance(root, path, before, after, cx),
                (None, Some(after)) => {
                    store.set_base(root, path, editor_text(after), cx);
                    store.reconcile(root, Some(vec![path.clone()]), cx);
                }
                (_, None) if !root.join(path).exists() => store.forget(root, path, cx),
                (_, None) => {}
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
