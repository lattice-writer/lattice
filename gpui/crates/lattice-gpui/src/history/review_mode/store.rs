//! Track changes for each open project (`src/history/review-mode-store.ts`):
//! whether it is on, the base each text file is reviewed against, and who
//! wrote into it since.
//!
//! The bases live in `.research/review/` (lattice-core's
//! `project::tracking`), never in the writer's files: those hold the edited
//! text, as a document in Word does with Track Changes on. Turning tracking
//! on copies every text file in; accepting a change rewrites that file's
//! copy; turning it off deletes the folder, all but a held copy and a
//! `build/` still in use (gone the next time tracking is turned on or off),
//! and leaves the files as they are.
//!
//! An open file's base is held by its editor too (`editor_panel/review_marks.rs`),
//! so an accept is one undo step there; the editor writes it back here, and
//! this writes it to disk, a moment later so an Accept all or a run of
//! accepts is one write. Files that are not open keep theirs only here.
//!
//! [`observe`] is told of every text a file is seen to hold, and by whom:
//! [`signing`] shares a disk version out among the writes Lattice signed;
//! [`decide`] accepts and rejects whole files; [`undo`] keeps rejections to
//! take back; [`renames`] tells a rename from a deletion and a new file, and
//! [`sync`] takes in what a sync wrote.
//!
//! One store per app, holding each project by its root, so every window and
//! every editor on a project sees one tracking.

#[cfg(all(test, feature = "offscreen-shots"))]
mod authorship_tests;
mod decide;
mod observe;
mod renames;
mod signing;
mod sync;
mod undo;

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{FutureExt as _, channel::oneshot, future::Shared};

use gpui::{
    App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task, WeakEntity,
};
use lattice_core::{
    project::{self, Authorship, Tracking, Untracked},
    signed_writes,
};
use lattice_i18n::t;

pub use decide::Decision;
pub use observe::{Change, Source, same_content};
pub use sync::after_sync;
pub use undo::{Rejected, Rejection, decisions_permit, settle, take_back, undo_orphan};

use super::diff;
use crate::editor_panel::EditorPanel;

/// How long a base waits before it is written, so an Accept all or a run of
/// accepts is one write.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// What one project's tracking is.
type HunkCacheEntry = (Arc<str>, Arc<str>, Arc<Vec<diff::Hunk>>);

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
    bases: HashMap<String, Arc<str>>,
    /// Cached hunks computed by `refresh()`, keyed by path → (base, text, hunks).
    hunks: HashMap<String, HunkCacheEntry>,
    /// Last seen disk metadata paired with exact disk text (only for `Found::Text`).
    file_stats: HashMap<String, (observe::StatKey, Arc<str>)>,
    /// Files left without a base that are not new: never tracked.
    excluded: HashSet<String>,
    authors: HashMap<String, Authorship>,
    /// The writer's latest run of typing inside a waiting change.
    typed: HashMap<String, diff::TypingRun>,
    /// What the writer's edits went through, for their undo.
    steps: HashMap<String, diff::Steps>,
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
    /// Paths whose local edits were accepted in Lattice (any path, and
    /// specifically paths that held pending Agent edits when accepted) so
    /// Overleaf Review sync does not treat local Accept as promotion.
    locally_accepted_any: BTreeSet<String>,
    locally_accepted_agent: BTreeSet<String>,
    local_accept_counts: HashMap<String, u32>,
    local_agent_accept_counts: HashMap<String, u32>,
    local_accept_seq: u64,
    local_accept_gens: HashMap<String, u64>,
    undone_local_accepts: BTreeSet<String>,
    /// True once `adopt` has completed at least once for this project.
    loaded: bool,
    /// True if `load_tracking` failed with an error.
    load_failed: bool,
    /// True if automatic `start_tracking` failed with an error.
    start_failed: bool,
    /// Earliest instant automatic retry may re-run after load/start failure.
    retry_after: Option<Instant>,
    /// True while `load`, `start`, or `stop` disk work is still in flight.
    lifecycle_pending: bool,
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
    /// Projects where Marked PDF was toggled on for Overleaf Review even while
    /// local Track Changes is off.
    overleaf_marked: HashSet<PathBuf>,
    /// Window bridge entities with Overleaf Review sync opted in per project,
    /// so closing/switching one window never disables tracking in another.
    overleaf_sync_owners: HashMap<PathBuf, HashSet<EntityId>>,
    /// Projects whose Overleaf Review sync status has been reported by a bridge.
    overleaf_sync_known: HashSet<PathBuf>,
    /// Window bridge entities requiring automatic Agent tracking per project.
    overleaf_agent_hold_owners: HashMap<PathBuf, HashSet<EntityId>>,
    /// Pending file/folder renames queued for Overleaf Review reconciliation,
    /// stored outside `ProjectReview` so `moved()` never creates unloaded entries.
    pending_overleaf_renames: HashMap<PathBuf, Vec<(String, String)>>,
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
/// its base. Zero-copy when the text already uses `\n`.
fn editor_text(text: &str) -> Cow<'_, str> {
    if !text.as_bytes().contains(&b'\r') {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(crate::editor_panel::normalize_breaks(text))
    }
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

    pub fn tracking_failed(&self, root: &Path) -> bool {
        self.projects
            .get(root)
            .is_some_and(|review| review.load_failed || review.start_failed)
    }

    pub fn retry_tracking_if_failed(&mut self, root: &Path, force: bool, cx: &mut Context<Self>) {
        let (retry_load, retry_start) = match self.projects.get(root) {
            Some(review) => {
                if !force
                    && review
                        .retry_after
                        .is_some_and(|until| Instant::now() < until)
                {
                    return;
                }
                (
                    review.load_failed,
                    !review.load_failed
                        && review.start_failed
                        && self.has_overleaf_agent_hold(root)
                        && !review.active,
                )
            }
            None => return,
        };
        if retry_load {
            if let Some(review) = self.projects.get_mut(root) {
                review.retry_after = None;
            }
            self.load(root, cx);
        } else if retry_start {
            if let Some(review) = self.projects.get_mut(root) {
                review.retry_after = None;
            }
            self.start(root, true, cx);
        }
    }

    /// True once tracking state is loaded and idle enough to prune persisted unpromoted paths.
    pub fn ready_for_prune(&self, root: &Path) -> bool {
        self.projects.get(root).is_some_and(|review| {
            review.loaded
                && !review.lifecycle_pending
                && !review.load_failed
                && !review.start_failed
                && (!self.has_overleaf_agent_hold(root) || review.active)
                && (!review.active || review.scanned)
        })
    }

    /// Whether they are tracked for the Agent's changes alone.
    pub fn automatic(&self, root: &Path) -> bool {
        self.on(root).is_some_and(|review| review.automatic)
    }

    /// Whether the PDF panel shows `root`'s PDF with the changes marked.
    pub fn marked(&self, root: &Path) -> bool {
        self.on(root).is_some_and(|review| review.marked) || self.overleaf_marked.contains(root)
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
        self.base_arc(root, path).map(|base| base.to_string())
    }

    /// Zero-clone handle to `path`'s base.
    pub fn base_arc(&self, root: &Path, path: &str) -> Option<Arc<str>> {
        let review = self.on(root)?;
        if review.blocked.contains_key(path) {
            return None;
        }
        review.bases.get(path).cloned()
    }

    /// Cached hunks for `path` only when both `base` and `text` match exactly.
    pub fn cached_hunks(
        &self,
        root: &Path,
        path: &str,
        base: &str,
        text: &str,
    ) -> Option<Arc<Vec<diff::Hunk>>> {
        let review = self.on(root)?;
        let (cached_base, cached_text, hunks) = review.hunks.get(path)?;
        (cached_base.as_ref() == base && cached_text.as_ref() == text).then(|| hunks.clone())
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
                (panel.project_root(cx) == root && panel.holds_file(cx))
                    .then(|| panel.relative().to_string())
                    .map(|path| (path, editor.clone()))
            })
            .collect()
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

    /// True when Agent edits must be kept for review (either via global
    /// `mark_agent_changes` or per-project Overleaf Agent hold).
    fn tracks_agent(&self, root: &Path) -> bool {
        self.marking || self.has_overleaf_agent_hold(root)
    }

    /// Update Overleaf Review sync active flag and mandatory local Agent-change
    /// tracking for `owner` (ref-counted so multiple windows sharing `root`
    /// cannot disable each other).
    fn settle_off(&mut self, root: &Path, cx: &mut Context<Self>) {
        let done = !self.marking
            && !self.has_overleaf_agent_hold(root)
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
        let mut changed = false;
        if let Some(review) = self.projects.get_mut(root)
            && review.active
            && review.marked != marked
        {
            review.marked = marked;
            changed = true;
        }
        let overleaf_changed = if marked && !self.active(root) {
            self.overleaf_marked.insert(root.to_path_buf())
        } else if !marked {
            self.overleaf_marked.remove(root)
        } else {
            false
        };
        if changed || overleaf_changed {
            cx.notify();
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
        if review.excluded.contains(path)
            || review
                .bases
                .get(path)
                .is_some_and(|existing| existing.as_ref() == base.as_str())
        {
            return;
        }
        review.bases.insert(path.to_string(), Arc::from(base));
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
}

mod agent_hold;
mod files;
fn matches_rename_prefix(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn map_rename_path(path: &str, from: &str, to: &str) -> Option<String> {
    if path == from {
        return Some(to.to_string());
    }
    let rest = path.strip_prefix(from)?.strip_prefix('/')?;
    Some(format!("{to}/{rest}"))
}

fn rekey_locally_accepted(review: &mut ProjectReview, from: &str, to: &str) {
    if from != to {
        let keep = |p: &str| !matches_rename_prefix(p, to) || matches_rename_prefix(p, from);
        review.locally_accepted_any.retain(|p| keep(p));
        review.locally_accepted_agent.retain(|p| keep(p));
        review.local_accept_counts.retain(|p, _| keep(p));
        review.local_agent_accept_counts.retain(|p, _| keep(p));
        review.local_accept_gens.retain(|p, _| keep(p));
        review.undone_local_accepts.retain(|p| keep(p));
    }
    let any_moves: Vec<String> = review
        .locally_accepted_any
        .iter()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in any_moves {
        if let Some(moved) = map_rename_path(&path, from, to) {
            review.locally_accepted_any.remove(&path);
            review.locally_accepted_any.insert(moved);
        }
    }
    let agent_moves: Vec<String> = review
        .locally_accepted_agent
        .iter()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in agent_moves {
        if let Some(moved) = map_rename_path(&path, from, to) {
            review.locally_accepted_agent.remove(&path);
            review.locally_accepted_agent.insert(moved);
        }
    }
    let count_moves: Vec<String> = review
        .local_accept_counts
        .keys()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in count_moves {
        if let Some(moved) = map_rename_path(&path, from, to)
            && let Some(count) = review.local_accept_counts.remove(&path)
        {
            review.local_accept_counts.insert(moved, count);
        }
    }
    let agent_count_moves: Vec<String> = review
        .local_agent_accept_counts
        .keys()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in agent_count_moves {
        if let Some(moved) = map_rename_path(&path, from, to)
            && let Some(count) = review.local_agent_accept_counts.remove(&path)
        {
            review.local_agent_accept_counts.insert(moved, count);
        }
    }
    let gen_moves: Vec<String> = review
        .local_accept_gens
        .keys()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in gen_moves {
        if let Some(moved) = map_rename_path(&path, from, to)
            && let Some(accept_gen) = review.local_accept_gens.remove(&path)
        {
            review.local_accept_gens.insert(moved, accept_gen);
        }
    }
    let undone_moves: Vec<String> = review
        .undone_local_accepts
        .iter()
        .filter(|p| map_rename_path(p, from, to).is_some())
        .cloned()
        .collect();
    for path in undone_moves {
        if let Some(moved) = map_rename_path(&path, from, to) {
            review.undone_local_accepts.remove(&path);
            review.undone_local_accepts.insert(moved);
        }
    }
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

mod lifecycle;
