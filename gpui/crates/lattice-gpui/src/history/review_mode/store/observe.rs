//! Every text a tracked file is seen to hold, and whose it is: what an
//! editor types, what a page edits, and what turns up on disk.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{App, Context};
use lattice_core::{
    project::{self, Author, Authorship, Found, Untracked},
    signed_writes,
};
use serde_json::Value;

use super::{
    ReviewModes, editor_text, renames, signing,
    sync::{self, Moved},
};
use crate::history::review_mode::diff;

/// How long after the Agent's turn ends a disk write is still its own: the
/// watcher reports it a moment later.
const TURN_TAIL: Duration = Duration::from_secs(2);
/// What waits for review in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Edited,
    New,
    Deleted,
}

/// Where a text came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Typed or edited in the source or a Visual page.
    Typed,
    /// Put there by the source editor's undo history.
    Undone,
    /// A board's, sheet's or deck's own page, which holds the writer's edits
    /// and the Agent's tools' alike.
    Page,
    /// The file on disk.
    Disk,
    /// A co-author's live edit, which is not reviewed.
    Coauthor,
    /// The writer's rejection, or its undo, written by this store: never
    /// part of what they are reviewed against.
    Decision,
}

/// What reading one file off the main thread found.
struct Read {
    path: String,
    found: Found,
    identity: Option<(u64, u64)>,
}

/// A board's elements carry counters that a resave changes without the
/// drawing changing.
pub fn same_content(path: &str, base: &str, text: &str) -> bool {
    if base == text {
        return true;
    }
    if !path.to_ascii_lowercase().ends_with(".excalidraw") {
        return false;
    }
    let drawing = |raw: &str| {
        let mut value: Value = serde_json::from_str(raw).ok()?;
        for element in value.get_mut("elements")?.as_array_mut()? {
            let element = element.as_object_mut()?;
            for counter in ["version", "versionNonce", "updated"] {
                element.remove(counter);
            }
        }
        // A save writes an empty one where an older file had none.
        if let Some(app) = value.get_mut("appState").and_then(Value::as_object_mut)
            && app
                .get("lockedMultiSelections")
                .and_then(Value::as_object)
                .is_some_and(serde_json::Map::is_empty)
        {
            app.remove("lockedMultiSelections");
        }
        Some(value)
    };
    drawing(base).is_some_and(|base| Some(base) == drawing(text))
}

impl ReviewModes {
    /// The files with changes waiting in `root`, by path.
    pub fn changes(&self, root: &Path) -> Vec<(String, Change)> {
        self.on(root).map_or_else(Vec::new, |review| {
            review
                .changes
                .iter()
                .map(|(path, change)| (path.clone(), *change))
                .collect()
        })
    }

    pub fn change(&self, root: &Path, path: &str) -> Option<Change> {
        self.on(root)?.changes.get(path).copied()
    }

    /// Who wrote the change `from..to` of `path`'s text.
    pub fn authors(&self, root: &Path, path: &str, from: usize, to: usize) -> Vec<Author> {
        self.authorship(root, path).map_or_else(
            || vec![Author::Outside],
            |authors| authors.authors(from..to),
        )
    }

    /// Everyone who wrote into `path` since its base, or removed it.
    pub fn file_authors(&self, root: &Path, path: &str) -> Vec<Author> {
        self.authorship(root, path)
            .map_or_else(|| vec![Author::Outside], Authorship::everyone)
    }

    pub fn authorship(&self, root: &Path, path: &str) -> Option<&Authorship> {
        self.on(root)?.authors.get(path)
    }

    /// Put back who wrote into `path`, with the decision being taken back.
    pub fn set_authorship(
        &mut self,
        root: &Path,
        path: &str,
        authorship: Option<Authorship>,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        match authorship {
            Some(authorship) => review.authors.insert(path.to_string(), authorship),
            None => review.authors.remove(path),
        };
        self.stamp(root, path);
        self.bump(root, path);
        self.save_soon(root, path, false, cx);
        cx.notify();
    }

    /// History restored these files: each is now that version's, or gone
    /// with it, not a change.
    pub fn restored(
        &mut self,
        root: &Path,
        files: Vec<(String, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        for (path, text) in files {
            match text {
                Some(text) => {
                    let mark = signed_writes::mark();
                    self.take_version(root, &path, &editor_text(&text), mark, cx)
                }
                None => self.forget(root, &path, cx),
            }
        }
    }

    /// `path` is `text`, as read at `mark`, because another version of it was
    /// brought in. A write noted since waits for the read that sees it.
    pub(super) fn take_version(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        mark: u64,
        cx: &mut Context<Self>,
    ) {
        signing::taken(root, path, text, mark);
        self.stamp(root, path);
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        review.authors.remove(path);
        review.excluded.remove(path);
        review.blocked.remove(path);
        review.bases.insert(path.to_string(), text.to_string());
        self.bump(root, path);
        self.save_soon(root, path, true, cx);
        self.refresh(root, path, Some(text), cx);
    }

    /// The Agent panel's turn in `root` ended.
    pub fn turn_ended(&mut self, root: &Path) {
        self.turn_ended.insert(root.to_path_buf(), Instant::now());
    }

    fn agent_writing(&self, root: &Path, cx: &App) -> bool {
        crate::agent::host_writes::turn_running(root, cx)
            || self
                .turn_ended
                .get(root)
                .is_some_and(|ended| ended.elapsed() < TURN_TAIL)
    }

    /// `path` of `root` is now `text`, from `source`.
    pub fn observe(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        source: Source,
        cx: &mut Context<Self>,
    ) {
        self.observe_edit(root, path, text, source, None, None, cx);
    }

    /// The buffer's `text` of `path` is from `source`, with the edits the
    /// buffer made to get there, and by `signed` where that is known.
    #[allow(clippy::too_many_arguments)]
    pub fn observe_edit(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        source: Source,
        made: Option<Vec<diff::Edit>>,
        signed: Option<Author>,
        cx: &mut Context<Self>,
    ) {
        if source == Source::Disk {
            self.observe_disk(root, path, text, 0, cx);
        } else {
            self.observed(root, path, text, source, made, signed, cx);
        }
    }

    /// `path` was read from disk, by a read that began at `mark`: one change
    /// for each signed write it holds, and one for what none accounts for.
    pub fn observe_disk(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        mark: u64,
        cx: &mut Context<Self>,
    ) {
        self.observe_merge(root, path, text, text, mark, cx);
    }

    /// [`Self::observe_disk`] for `text` that a save merged over `over`, what
    /// the file held: the writes that left it so are in the merge.
    pub fn observe_merge(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        over: &str,
        mark: u64,
        cx: &mut Context<Self>,
    ) {
        let text = editor_text(text);
        // Read even when nothing is recorded below, so none waits for a later
        // change.
        let writes = signing::taken(root, path, &editor_text(over), mark);
        // A file whose deletion was read holds nothing, so a write that makes
        // it again follows on from there.
        let seen = self.holds(root, path).unwrap_or_default();
        let steps = signing::steps(&seen, &text, &writes);
        if steps.is_empty() {
            // An empty new file is still someone's, and a file seen as it is
            // may have waited for this look.
            let by = writes.last().map(|write| write.by.clone());
            self.observed(root, path, &text, Source::Disk, None, by, cx);
        }
        for (text, by) in steps {
            self.observed(root, path, &text, Source::Disk, None, by, cx);
        }
    }

    /// One change of `path` to `text`, by `signed` if a signed write made it.
    #[allow(clippy::too_many_arguments)]
    fn observed(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        source: Source,
        made: Option<Vec<diff::Edit>>,
        signed: Option<Author>,
        cx: &mut Context<Self>,
    ) {
        self.stamp(root, path);
        let Some(review) = self.on(root) else {
            return;
        };
        if review.excluded.contains(path) {
            return;
        }
        let based = review.bases.contains_key(path);
        if text.len() as u64 > project::LARGEST_TRACKED_FILE {
            if based || review.changes.contains_key(path) {
                self.block(root, path, Untracked::TooLarge, cx);
            }
            return;
        }
        if review.blocked.contains_key(path) || !based && !project::is_tracked_location(root, path)
        {
            return;
        }
        let text = editor_text(text);
        let known = review.authors.get(path).map(|authorship| &authorship.seen);
        let seen = known.or_else(|| review.bases.get(path)).cloned();
        if seen.as_deref() == Some(text.as_str()) {
            self.refresh(root, path, Some(&text), cx);
            return;
        }
        let edited = matches!(source, Source::Typed | Source::Page | Source::Undone)
            && seen
                .as_ref()
                .is_none_or(|seen| !same_content(path, seen, &text));
        let new = seen.is_none();
        let seen = seen.unwrap_or_default();
        let author = match source {
            Source::Coauthor => None,
            Source::Decision => Some(Author::You),
            _ => Some(signed.unwrap_or_else(|| match source {
                // A file on disk that no signed write accounts for: the
                // Agent panel's own process writes there too.
                Source::Disk if self.agent_writing(root, cx) => Author::Agent,
                Source::Disk => Author::Outside,
                _ => Author::You,
            })),
        };
        let mut edits: Vec<_> = diff::edits_between(&seen, &text)
            .into_iter()
            .map(|edit| (edit.range, edit.insert))
            .collect();
        // An empty new file is still someone's.
        if new && edits.is_empty() {
            edits.push((0..0, String::new()));
        }
        // With the setting off, tracking it started takes on nothing new and
        // only holds what already waits.
        let off = !self.marking && author.is_some();
        if edited {
            self.sequence += 1;
        }
        self.bump(root, path);
        let sequence = self.sequence;
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        if edited {
            review.typed_at = sequence;
        }
        let deciding = source == Source::Decision
            || review.decided.get(path).is_some_and(|decided| {
                decided.iter().any(|(before, after)| {
                    (*before == seen && *after == text) || (*before == text && *after == seen)
                })
            });
        // For the Agent's changes alone, what the writer types is part of
        // what they are reviewed against.
        let accepted = review.automatic && !deciding && (author == Some(Author::You) || off);
        // What was typed inside a waiting change stays for review, signed too.
        let mut inside = false;
        let mut run = review.typed.remove(path);
        // Who wrote where, when the edit brought an earlier state back.
        let mut back = None;
        if accepted {
            let base = match review.bases.get(path) {
                Some(base) => {
                    let from = diff::State {
                        text: seen.clone(),
                        base: base.clone(),
                        run: run.take(),
                        touches: review
                            .authors
                            .get(path)
                            .map(|authorship| authorship.touches.clone())
                            .unwrap_or_default(),
                    };
                    let steps = review.steps.entry(path.to_string()).or_default();
                    let stepped = steps.edit(from, &text, made);
                    (inside, run, back) = (stepped.inside, stepped.run, stepped.touches);
                    Some(stepped.base)
                }
                // A file someone else made waits whole.
                None if review.changes.get(path) == Some(&Change::New) => {
                    inside = true;
                    None
                }
                None => Some(text.clone()),
            };
            if let Some(base) = base {
                review.bases.insert(path.to_string(), base);
            }
        }
        if !accepted {
            run = run.and_then(|run| run.follow(&seen, &text));
        }
        if let Some(run) = run {
            review.typed.insert(path.to_string(), run);
        }
        let authorship = review
            .authors
            .entry(path.to_string())
            .or_insert_with(|| Authorship::new(seen));
        authorship.deleted = None;
        authorship.record(
            &edits,
            author.as_ref().filter(|_| !accepted || inside),
            source == Source::Undone,
        );
        if let Some(touches) = back {
            authorship.touches = touches;
        }
        self.save_soon(root, path, accepted, cx);
        self.refresh(root, path, Some(&text), cx);
    }

    /// What waits in `path` stays listed, but cannot be shown or decided.
    fn block(&mut self, root: &Path, path: &str, reason: Untracked, cx: &mut Context<Self>) {
        if let Some(review) = self.projects.get_mut(root)
            && review.blocked.insert(path.to_string(), reason) != Some(reason)
        {
            self.bump(root, path);
            cx.notify();
        }
    }

    /// Work out again whether `path` waits for review, after its base or its
    /// text (`now`, else as last seen) changed, and keep both.
    pub(super) fn refresh(
        &mut self,
        root: &Path,
        path: &str,
        now: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        let base = review.bases.get(path);
        let text = now.or_else(|| {
            review
                .authors
                .get(path)
                .map(|authors| authors.seen.as_str())
        });
        let change = match (base, text) {
            (None, Some(_)) => Some(Change::New),
            (Some(base), Some(text)) => (!same_content(path, base, text)).then_some(Change::Edited),
            // The base moved under a file not looked at since: what was
            // known of it stands.
            (_, None) => review.changes.get(path).copied(),
        };
        if let (Some(base), Some(text), Some(authors)) =
            (base, text.map(str::to_string), review.authors.get_mut(path))
        {
            let changed: Vec<_> = diff::hunks(base, &text)
                .iter()
                .map(|hunk| hunk.from..hunk.to)
                .collect();
            authors.keep(&changed);
        }
        match change {
            Some(change) => {
                review.changes.insert(path.to_string(), change);
            }
            None => {
                review.changes.remove(path);
            }
        }
        cx.notify();
    }

    /// Drop all that is known of `path`: its deletion stands, or a new file
    /// is gone.
    pub fn forget(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) {
        self.forget_as_of(root, path, signed_writes::mark(), cx);
    }

    /// [`Self::forget`], for a file a read begun at `mark` found gone.
    fn forget_as_of(&mut self, root: &Path, path: &str, mark: u64, cx: &mut Context<Self>) {
        signed_writes::take(&root.join(path), mark, |write| write.after.is_none());
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        let known = review.bases.remove(path).is_some()
            | review.authors.remove(path).is_some()
            | review.changes.remove(path).is_some();
        review.pending.remove(path);
        review.excluded.remove(path);
        review.blocked.remove(path);
        review.identities.remove(path);
        review.steps.remove(path);
        if !known {
            return;
        }
        self.bump(root, path);
        cx.notify();
        let (gone_root, gone) = (root.to_path_buf(), path.to_string());
        self.queued_write(
            root,
            move || project::remove_tracked_base(&gone_root, &gone),
            cx,
        );
    }

    /// The writer deleted `paths` (files or folders) in Lattice. For the
    /// Agent's changes alone, that is no change to review.
    pub fn deleted_by_writer(&mut self, root: &Path, paths: &[String], cx: &mut Context<Self>) {
        let Some(review) = self.on(root).filter(|review| review.automatic) else {
            return;
        };
        let gone: Vec<String> = review
            .bases
            .keys()
            .chain(review.changes.keys())
            .filter(|path| {
                paths
                    .iter()
                    .any(|deleted| *path == deleted || path.starts_with(&format!("{deleted}/")))
            })
            .cloned()
            .collect();
        for path in gone {
            self.forget(root, &path, cx);
        }
    }

    /// Files changed on disk (`None`: any may have): read them and record
    /// what they hold now.
    pub fn reconcile(&mut self, root: &Path, paths: Option<Vec<String>>, cx: &mut Context<Self>) {
        self.sequence += 1;
        let issued = self.sequence;
        let Some(review) = self.on(root) else {
            return;
        };
        let generation = review.generation;
        let mark = signed_writes::mark();
        let all = paths.is_none();
        let known = review.bases.keys().chain(review.changes.keys()).cloned();
        let mut candidates: BTreeSet<String> = match &paths {
            Some(paths) => {
                let known: Vec<String> = known.collect();
                paths
                    .iter()
                    .flat_map(|changed| {
                        // Spelled any way: a case-only rename may be heard
                        // by its new name alone.
                        let file = changed.to_lowercase();
                        let folder = format!("{file}/");
                        known
                            .iter()
                            .filter(move |path| {
                                let path = path.to_lowercase();
                                path == file || path.starts_with(&folder)
                            })
                            .cloned()
                            .chain([changed.clone()])
                    })
                    .collect()
            }
            None => known.collect(),
        };
        // What the batch is compared with, to ask Git only when a file differs.
        let seen: HashMap<String, String> = if all {
            HashMap::new()
        } else {
            candidates
                .iter()
                .filter_map(|path| Some((path.clone(), self.holds(root, path)?)))
                .collect()
        };
        let head = review.head.clone();
        let read_root = root.to_path_buf();
        let read =
            cx.background_executor().spawn(async move {
                // A folder that appeared may be all the watcher names.
                let folders: Vec<String> = candidates
                    .iter()
                    .filter(|path| read_root.join(path).is_dir())
                    .map(|path| format!("{path}/"))
                    .collect();
                if (all || !folders.is_empty())
                    && let Ok(files) = project::listed_files(&read_root)
                {
                    candidates.extend(files.into_iter().filter(|path| {
                        all || folders.iter().any(|folder| path.starts_with(folder))
                    }));
                }
                // A name the disk still opens but lists otherwise is gone, and
                // the listed one is read in its place.
                let respelled = project::respellings(&read_root, &candidates);
                candidates.extend(respelled.values().cloned());
                let reads: Vec<Read> = candidates
                    .into_iter()
                    .map(|path| Read {
                        found: if respelled.contains_key(&path) {
                            Found::Absent
                        } else {
                            project::find_tracked(&read_root, &path)
                        },
                        // Kept for a gone name: it pairs it with the listed one
                        // when tracking has only just been loaded.
                        identity: project::file_identity(&read_root, &path),
                        path,
                    })
                    .collect();
                let differs = all
                    || reads.iter().any(|read| match &read.found {
                        Found::Text(text) => seen.get(&read.path) != Some(&editor_text(text)),
                        _ => seen.contains_key(&read.path),
                    });
                // Unknown until first read: without it the next move would
                // start from nothing.
                let (newest, moved) = if differs || head.is_none() {
                    let texts: Vec<(String, Option<&str>)> = (reads.iter())
                        .map(|read| match &read.found {
                            Found::Text(text) => (read.path.clone(), Some(text.as_str())),
                            _ => (read.path.clone(), None),
                        })
                        .collect();
                    sync::read_moves(&read_root, head.as_deref(), &texts, all)
                } else {
                    (None, Moved::default())
                };
                (reads, head, newest, moved)
            });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let (reads, since, head, moved) = read.await;
            this.update(cx, |this, cx| {
                if this.on(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                // A merge is applied once: not by a second reading of the same
                // move.
                let merged = !moved.merges.is_empty();
                let stale = merged && this.on(&root).map(|review| &review.head) != Some(&since);
                if moved.reread || stale {
                    this.reconcile(&root, None, cx);
                    return;
                }
                // Recorded whenever its merges are applied below.
                if let Some(review) = this.projects.get_mut(&root)
                    && head.is_some()
                    && (merged || issued > review.head_at)
                {
                    review.head = head;
                    review.head_at = review.head_at.max(issued);
                }
                if !moved.merges.is_empty() {
                    for merge in &moved.merges {
                        this.merged(&root, merge, cx);
                    }
                    // What was read came before the originals moved.
                    this.reconcile(&root, None, cx);
                    return;
                }
                this.take(&root, reads, &moved, (issued, mark), cx);
                // The first full read says whether anything waits at all.
                if all
                    && let Some(review) = this.projects.get_mut(&root)
                    && !std::mem::replace(&mut review.scanned, true)
                {
                    this.settle_off(&root, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn take(
        &mut self,
        root: &PathBuf,
        mut reads: Vec<Read>,
        moved: &Moved,
        (issued, mark): (u64, u64),
        cx: &mut Context<Self>,
    ) {
        // A buffer with unsaved edits is what its file holds, to the writer.
        let dirty: Vec<String> = self
            .editors_in(root, None, cx)
            .into_iter()
            .filter(|(_, editor)| editor.read(cx).is_dirty(cx))
            .map(|(path, _)| path)
            .collect();
        let Some(review) = self.on(root) else {
            return;
        };
        // What was heard of a file since this read began is newer than it.
        reads.retain(|read| {
            !dirty.contains(&read.path)
                && review
                    .seen_at
                    .get(&read.path)
                    .is_none_or(|at| *at <= issued)
        });
        self.follow_renames(root, &reads, cx);
        for read in reads {
            let path = read.path;
            let Some(review) = self.projects.get_mut(root) else {
                return;
            };
            if let Some(identity) = read.identity {
                review.identities.insert(path.clone(), identity);
            }
            let based = review.bases.contains_key(&path);
            match read.found {
                Found::Text(text) => {
                    review.blocked.remove(&path);
                    if moved.brought.contains(&path) {
                        self.take_version(root, &path, &editor_text(&text), mark, cx);
                    } else {
                        self.observe_disk(root, &path, &text, mark, cx);
                    }
                }
                Found::Untracked(reason) => {
                    if based || review.changes.contains_key(&path) {
                        self.block(root, &path, reason, cx);
                    }
                }
                Found::Absent if based && !moved.removed.contains(&path) => {
                    self.observe_deletion(root, &path, mark, cx)
                }
                Found::Absent => self.forget_as_of(root, &path, mark, cx),
            }
            // As of when it was read, so a read begun later still counts.
            if let Some(review) = self.projects.get_mut(root) {
                review.seen_at.insert(path, issued);
            }
        }
    }

    fn observe_deletion(&mut self, root: &Path, path: &str, mark: u64, cx: &mut Context<Self>) {
        let writes = signed_writes::take(&root.join(path), mark, |write| write.after.is_none());
        if self.change(root, path) == Some(Change::Deleted) {
            return;
        }
        // Only a removal that ends them: after one of the entry's writes made
        // the file again, whoever removed it then signed nothing.
        let by = writes
            .last()
            .filter(|write| write.after.is_none())
            .map(|write| write.by.clone())
            .unwrap_or_else(|| {
                if self.agent_writing(root, cx) {
                    Author::Agent
                } else {
                    Author::Outside
                }
            });
        if !self.marking && self.automatic(root) {
            self.forget_as_of(root, path, mark, cx);
            return;
        }
        self.bump(root, path);
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        let base = review.bases.get(path).cloned().unwrap_or_default();
        review.blocked.remove(path);
        review
            .authors
            .entry(path.to_string())
            .or_insert_with(|| Authorship::new(base))
            .deleted = Some(by);
        review.changes.insert(path.to_string(), Change::Deleted);
        self.save_soon(root, path, false, cx);
        cx.notify();
    }

    /// A file gone and another made that is the same file is a rename,
    /// whether both were seen now or one of them earlier.
    fn follow_renames(&mut self, root: &Path, reads: &[Read], cx: &mut Context<Self>) {
        let Some(review) = self.on(root) else {
            return;
        };
        let last = |path: &str| {
            let authors = review.authors.get(path).map(|authors| &authors.seen);
            authors.or_else(|| review.bases.get(path)).cloned()
        };
        let waiting = |change: Change| {
            review
                .changes
                .iter()
                .filter(move |(path, found)| {
                    **found == change && !reads.iter().any(|read| read.path == **path)
                })
                .map(|(path, _)| path.as_str())
        };
        let gone: Vec<renames::File> = reads
            .iter()
            .filter(|read| {
                read.found == Found::Absent
                    && (review.bases.contains_key(&read.path)
                        || review.changes.get(&read.path) == Some(&Change::New))
            })
            .map(|read| read.path.as_str())
            .chain(waiting(Change::Deleted))
            .map(|path| renames::File {
                path: path.to_string(),
                text: last(path).unwrap_or_default(),
                // A name the disk now lists in another case was read as
                // the file it is, which a rewrite may have made anew.
                identity: (reads.iter().find(|read| read.path == path))
                    .and_then(|read| read.identity)
                    .or_else(|| review.identities.get(path).copied()),
            })
            .collect();
        if gone.is_empty() {
            return;
        }
        let made: Vec<renames::File> = reads
            .iter()
            .filter(|read| {
                !review.bases.contains_key(&read.path) && !review.excluded.contains(&read.path)
            })
            .filter_map(|read| match &read.found {
                Found::Text(text) => Some(renames::File {
                    path: read.path.clone(),
                    text: editor_text(text),
                    identity: read.identity,
                }),
                _ => None,
            })
            .chain(waiting(Change::New).map(|path| renames::File {
                path: path.to_string(),
                text: last(path).unwrap_or_default(),
                identity: review.identities.get(path).copied(),
            }))
            .collect();
        let moves = renames::pair(&gone, &made);
        if moves.is_empty() {
            return;
        }
        if let Some(review) = self.projects.get_mut(root) {
            for (_, to) in &moves {
                review.authors.remove(to);
                review.changes.remove(to);
            }
        }
        self.moved(root, &moves, cx);
    }
}
