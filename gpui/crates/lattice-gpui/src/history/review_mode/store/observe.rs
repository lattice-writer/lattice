//! Every text a tracked file is seen to hold, and whose it is: what an
//! editor types, what a page edits, and what turns up on disk.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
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
/// Metadata key paired with exact disk text for unchanged-file fast paths.
pub(super) type StatKey = (Option<SystemTime>, u64, Option<(u64, u64)>);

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
pub(super) struct Read {
    path: String,
    found: Found,
    identity: Option<(u64, u64)>,
    stat: Option<StatKey>,
}

/// A board's elements carry counters that a resave changes without the
/// drawing changing.
pub fn same_content(path: &str, base: &str, text: &str) -> bool {
    if base == text {
        return true;
    }
    if !path.ends_with(".excalidraw") {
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
                    let normalized = editor_text(&text);
                    self.take_version(root, &path, &normalized, mark, cx)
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
        review
            .bases
            .insert(path.to_string(), std::sync::Arc::from(text));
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
        let text_owned = editor_text(text).into_owned();
        // Read even when nothing is recorded below, so none waits for a later
        // change.
        let writes = signing::taken(root, path, &editor_text(over), mark);
        // A file whose deletion was read holds nothing, so a write that makes
        // it again follows on from there.
        let seen = self.holds(root, path).unwrap_or_default();
        let steps = signing::steps(&seen, &text_owned, &writes);
        if steps.is_empty() {
            // An empty new file is still someone's, and a file seen as it is
            // may have waited for this look.
            let by = writes.last().map(|write| write.by.clone());
            self.observed(root, path, &text_owned, Source::Disk, None, by, cx);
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
        let seen: Option<std::borrow::Cow<'_, str>> = known
            .map(|s| std::borrow::Cow::Borrowed(s.as_str()))
            .or_else(|| {
                review
                    .bases
                    .get(path)
                    .map(|b| std::borrow::Cow::Owned(b.to_string()))
            });
        if seen.as_deref() == Some(text.as_ref()) {
            self.refresh(root, path, Some(text.as_ref()), cx);
            return;
        }
        let edited = matches!(source, Source::Typed | Source::Page | Source::Undone)
            && seen
                .as_deref()
                .is_none_or(|seen| !same_content(path, seen, text.as_ref()));
        let new = seen.is_none();
        let seen = seen.map(std::borrow::Cow::into_owned).unwrap_or_default();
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
        let mut edits: Vec<_> = match made.as_deref() {
            Some(made_edits) if edits_match(&seen, text.as_ref(), made_edits) => made_edits
                .iter()
                .map(|edit| (edit.range.clone(), edit.insert.clone()))
                .collect(),
            _ => diff::edits_between(&seen, text.as_ref())
                .into_iter()
                .map(|edit| (edit.range, edit.insert))
                .collect(),
        };
        // An empty new file is still someone's.
        if new && edits.is_empty() {
            edits.push((0..0, String::new()));
        }
        // With neither global Agent marking nor Overleaf Agent hold on,
        // automatic tracking takes on nothing new and only holds what already waits.
        let off = !self.tracks_agent(root) && author.is_some();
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
                        text: std::sync::Arc::from(seen.as_str()),
                        base: base.clone(),
                        run: run.take(),
                        touches: review
                            .authors
                            .get(path)
                            .map(|authorship| authorship.touches.clone())
                            .unwrap_or_default(),
                    };
                    let steps = review.steps.entry(path.to_string()).or_default();
                    let stepped = steps.edit(from, text.as_ref(), made);
                    (inside, run, back) = (stepped.inside, stepped.run, stepped.touches);
                    Some(stepped.base)
                }
                // A file someone else made waits whole.
                None if review.changes.get(path) == Some(&Change::New) => {
                    inside = true;
                    None
                }
                None => Some(std::sync::Arc::from(text.as_ref())),
            };
            if let Some(base) = base {
                review.bases.insert(path.to_string(), base);
            }
        }
        if !accepted {
            run = run.and_then(|run| run.follow(&seen, text.as_ref()));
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
        self.refresh(root, path, Some(text.as_ref()), cx);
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
        let (change, computed) = {
            let base = review.bases.get(path).cloned();
            let text_owned = now
                .map(str::to_string)
                .or_else(|| review.authors.get(path).map(|authors| authors.seen.clone()));
            let change = match (&base, &text_owned) {
                (None, Some(_)) => Some(Change::New),
                (Some(base), Some(text)) => {
                    (!same_content(path, base, text)).then_some(Change::Edited)
                }
                // The base moved under a file not looked at since: what was
                // known of it stands.
                (_, None) => review.changes.get(path).copied(),
            };
            let computed = if let (Some(base), Some(text_ref)) = (base, text_owned) {
                let hunks = Arc::new(diff::hunks(&base, &text_ref));
                Some((base, Arc::<str>::from(text_ref), hunks))
            } else {
                None
            };
            (change, computed)
        };
        if let Some((base_arc, text_arc, hunks)) = computed {
            if let Some(authors) = review.authors.get_mut(path) {
                let changed: Vec<_> = hunks.iter().map(|hunk| hunk.from..hunk.to).collect();
                authors.keep(&changed);
            }
            review
                .hunks
                .insert(path.to_string(), (base_arc, text_arc, hunks));
        } else {
            review.hunks.remove(path);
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
        review.hunks.remove(path);
        review.file_stats.remove(path);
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
}

mod reconcile;
use reconcile::edits_match;
