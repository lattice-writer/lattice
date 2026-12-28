//! Every text a tracked file is seen to hold, and whose it is: what an
//! editor types, what a page edits, and what turns up on disk.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{App, Context};
use lattice_core::project::{self, Author, Authorship, Found, Untracked};
use serde_json::Value;

use super::{ReviewModes, editor_text, renames};
use crate::history::review_mode::diff;

/// How long after the Agent's turn ends a disk write is still its own: the
/// watcher reports it a moment later.
const TURN_TAIL: Duration = Duration::from_secs(2);
/// How long a write an MCP client announced is waited for.
const EXPECTED_FOR: Duration = Duration::from_secs(10);
/// How long after a page tool answered its edit is still on its way.
const PAGE_TAIL: Duration = Duration::from_secs(1);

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
    /// Typed or edited in the source.
    Typed,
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

/// What Git did to the files being read since they were last looked at.
#[derive(Default)]
struct Switch {
    /// Now as the version switched to has them.
    brought: Vec<String>,
    /// Not in it.
    removed: Vec<String>,
}

/// What an edit took out and put in, wherever in the text it was.
type Delta = Vec<(String, String)>;

fn delta(before: &str, after: &str) -> Delta {
    diff::edits_between(before, after)
        .into_iter()
        .map(|edit| (before[edit.range].to_string(), edit.insert))
        .collect()
}

/// A write an MCP client is about to make.
pub(super) struct Expected {
    token: u64,
    root: PathBuf,
    path: String,
    /// None when the client edits a page, whose text is not known ahead.
    text: Option<(String, Delta)>,
    by: String,
    until: Instant,
}

impl Expected {
    pub(super) fn is_in(&self, root: &Path) -> bool {
        self.root == root
    }

    /// Whether what `source` saw, `seen` made `text`, is this write. What the
    /// writer typed is never anyone else's.
    fn covers(&self, seen: &str, text: &str, source: Source) -> bool {
        match (&self.text, source) {
            (None, Source::Page | Source::Disk) => true,
            // Merged with unsaved typing, the text differs but the edit does
            // not.
            (Some((after, edit)), Source::Disk) => after == text || *edit == delta(seen, text),
            _ => false,
        }
    }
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
        self.save_soon(root, path, false, cx);
        cx.notify();
    }

    /// An MCP client named `by` is about to write `path`, as `text` if it
    /// says. The number names the announcement, for [`Self::expect_ended`].
    pub fn expect(&mut self, root: &Path, path: &str, text: Option<&str>, by: &str) -> u64 {
        let now = Instant::now();
        self.expected.retain(|expected| expected.until > now);
        self.sequence += 1;
        let seen = self
            .on(root)
            .and_then(|review| {
                let known = review.authors.get(path).map(|authors| &authors.seen);
                known.or_else(|| review.bases.get(path))
            })
            .map_or("", String::as_str);
        let text = text.map(|text| {
            let text = editor_text(text);
            let edit = delta(seen, &text);
            (text, edit)
        });
        // A write that changes nothing is nobody's.
        if text.as_ref().is_none_or(|(_, edit)| !edit.is_empty()) {
            self.expected.push(Expected {
                token: self.sequence,
                root: root.to_path_buf(),
                path: path.to_string(),
                text,
                by: by.to_string(),
                until: now + EXPECTED_FOR,
            });
        }
        self.sequence
    }

    /// The call announced as `token` answered: a failed one wrote nothing.
    pub fn expect_ended(&mut self, token: u64, wrote: bool) {
        if !wrote {
            self.expected.retain(|expected| expected.token != token);
        } else if let Some(expected) = self
            .expected
            .iter_mut()
            .find(|expected| expected.token == token && expected.text.is_none())
        {
            expected.until = expected.until.min(Instant::now() + PAGE_TAIL);
        }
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
                Some(text) => self.take_version(root, &path, &editor_text(&text), cx),
                None => self.forget(root, &path, cx),
            }
        }
    }

    /// `path` is `text` because another version of it was brought in.
    fn take_version(&mut self, root: &Path, path: &str, text: &str, cx: &mut Context<Self>) {
        self.stamp(root, path);
        let Some(review) = self.projects.get_mut(root).filter(|review| review.active) else {
            return;
        };
        review.authors.remove(path);
        review.excluded.remove(path);
        review.blocked.remove(path);
        review.bases.insert(path.to_string(), text.to_string());
        self.save_soon(root, path, true, cx);
        self.refresh(root, path, Some(text), cx);
    }

    /// The Agent panel's turn in `root` ended.
    pub fn turn_ended(&mut self, root: &Path) {
        self.turn_ended.insert(root.to_path_buf(), Instant::now());
    }

    fn announced(
        &mut self,
        root: &Path,
        path: &str,
        seen: &str,
        text: &str,
        source: Source,
    ) -> Option<Author> {
        let at = self.expected.iter().position(|expected| {
            expected.until > Instant::now()
                && expected.root == root
                && expected.path == path
                && expected.covers(seen, text, source)
        })?;
        Some(Author::Client(self.expected.remove(at).by))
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
        self.stamp(root, path);
        let Some(review) = self.on(root) else {
            return;
        };
        if review.excluded.contains(path) {
            return;
        }
        let based = review.bases.contains_key(path);
        if text.len() as u64 > project::LARGEST_TRACKED_FILE {
            if based {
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
        let new = seen.is_none();
        let seen = seen.unwrap_or_default();
        let author = match source {
            Source::Coauthor => None,
            Source::Decision => Some(Author::You),
            _ => Some(
                self.announced(root, path, &seen, &text, source)
                    .unwrap_or_else(|| match source {
                        Source::Typed => Author::You,
                        Source::Page if !self.agent_writing(root, cx) => Author::You,
                        Source::Disk if !self.agent_writing(root, cx) => Author::Outside,
                        _ => Author::Agent,
                    }),
            ),
        };
        let mut edits: Vec<_> = diff::edits_between(&seen, &text)
            .into_iter()
            .map(|edit| (edit.range, edit.insert))
            .collect();
        // An empty new file is still someone's.
        if new && edits.is_empty() {
            edits.push((0..0, String::new()));
        }
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        let deciding = source == Source::Decision
            || review.decided.get(path).is_some_and(|decided| {
                decided.iter().any(|(before, after)| {
                    (*before == seen && *after == text) || (*before == text && *after == seen)
                })
            });
        // For the Agent's changes alone, what the writer types is part of
        // what they are reviewed against.
        let accepted = review.automatic && author == Some(Author::You) && !deciding;
        if accepted {
            let base = match review.bases.get(path) {
                Some(base) => diff::base_after(base, &seen, &text).0,
                None => text.clone(),
            };
            review.bases.insert(path.to_string(), base);
        }
        let authorship = review
            .authors
            .entry(path.to_string())
            .or_insert_with(|| Authorship::new(seen));
        authorship.deleted = None;
        authorship.record(&edits, author.as_ref().filter(|_| !accepted));
        self.save_soon(root, path, accepted, cx);
        self.refresh(root, path, Some(&text), cx);
    }

    fn block(&mut self, root: &Path, path: &str, reason: Untracked, cx: &mut Context<Self>) {
        if let Some(review) = self.projects.get_mut(root)
            && review.blocked.insert(path.to_string(), reason) != Some(reason)
        {
            review.changes.remove(path);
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
        self.settle_off(root, cx);
    }

    /// Drop all that is known of `path`: its deletion stands, or a new file
    /// is gone.
    pub fn forget(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) {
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
        if !known {
            return;
        }
        cx.notify();
        let (gone_root, gone) = (root.to_path_buf(), path.to_string());
        self.queued_write(
            root,
            move || project::remove_tracked_base(&gone_root, &gone),
            cx,
        );
        self.settle_off(root, cx);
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
        let known: Vec<String> = review
            .bases
            .keys()
            .chain(review.changes.keys())
            .cloned()
            .collect();
        let head = review.head.clone();
        let read_root = root.to_path_buf();
        let read = cx.background_executor().spawn(async move {
            let all = paths.is_none();
            let mut candidates: BTreeSet<String> = match &paths {
                Some(paths) => paths
                    .iter()
                    .flat_map(|changed| {
                        let folder = format!("{changed}/");
                        known
                            .iter()
                            .filter(move |path| path.starts_with(&folder))
                            .cloned()
                            .chain([changed.clone()])
                    })
                    .collect(),
                None => known.iter().cloned().collect(),
            };
            // A folder that appeared may be all the watcher names.
            let folders: Vec<String> = candidates
                .iter()
                .filter(|path| read_root.join(path).is_dir())
                .map(|path| format!("{path}/"))
                .collect();
            if (all || !folders.is_empty())
                && let Ok((texts, _)) = project::tracked_files(&read_root)
            {
                candidates.extend(
                    texts.into_keys().filter(|path| {
                        all || folders.iter().any(|folder| path.starts_with(folder))
                    }),
                );
            }
            let reads: Vec<Read> = candidates
                .into_iter()
                .filter(|path| !read_root.join(path).is_dir())
                .map(|path| Read {
                    found: project::find_tracked(&read_root, &path),
                    identity: project::file_identity(&read_root, &path),
                    path,
                })
                .collect();
            let moved = lattice_core::git::head_move(&read_root);
            let commit = |entry: &str| entry.split(' ').next().unwrap_or_default().to_string();
            let switch = match (&head, &moved) {
                (Some(old), Some((new, true))) if old != new => {
                    let paths: Vec<String> = reads.iter().map(|read| read.path.clone()).collect();
                    let (old, new) = (commit(old), commit(new));
                    let changed =
                        lattice_core::git::paths_changed(&read_root, &old, &new, false, &paths);
                    Switch {
                        brought: lattice_core::git::paths_as_in(&read_root, &new, &changed),
                        removed: lattice_core::git::paths_changed(
                            &read_root, &old, &new, true, &paths,
                        ),
                    }
                }
                _ => Switch::default(),
            };
            (reads, moved.map(|(entry, _)| entry), switch)
        });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let (reads, head, switch) = read.await;
            this.update(cx, |this, cx| {
                if this.on(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                if let Some(review) = this.projects.get_mut(&root)
                    && issued > review.head_at
                {
                    review.head = head;
                    review.head_at = issued;
                }
                this.take(&root, reads, &switch, issued, cx);
                if all && let Some(review) = this.projects.get_mut(&root) {
                    review.scanned = true;
                }
                this.settle_off(&root, cx);
            })
            .ok();
        })
        .detach();
    }

    fn take(
        &mut self,
        root: &PathBuf,
        mut reads: Vec<Read>,
        switch: &Switch,
        issued: u64,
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
                    if switch.brought.contains(&path) {
                        self.take_version(root, &path, &editor_text(&text), cx);
                    } else {
                        self.observe(root, &path, &text, Source::Disk, cx);
                    }
                }
                Found::Untracked(reason) if based => self.block(root, &path, reason, cx),
                Found::Untracked(_) => {
                    if review.changes.contains_key(&path) {
                        self.forget(root, &path, cx);
                    }
                }
                Found::Absent if based && !switch.removed.contains(&path) => {
                    self.observe_deletion(root, &path, cx)
                }
                Found::Absent => self.forget(root, &path, cx),
            }
            // As of when it was read, so a read begun later still counts.
            if let Some(review) = self.projects.get_mut(root) {
                review.seen_at.insert(path, issued);
            }
        }
    }

    fn observe_deletion(&mut self, root: &Path, path: &str, cx: &mut Context<Self>) {
        if self.change(root, path) == Some(Change::Deleted) {
            return;
        }
        let by = if self.agent_writing(root, cx) {
            Author::Agent
        } else {
            Author::Outside
        };
        let by = self
            .announced(root, path, "", "", Source::Disk)
            .unwrap_or(by);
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
            .filter(|read| read.found == Found::Absent && review.bases.contains_key(&read.path))
            .map(|read| read.path.as_str())
            .chain(waiting(Change::Deleted))
            .map(|path| renames::File {
                path: path.to_string(),
                text: last(path).unwrap_or_default(),
                identity: review.identities.get(path).copied(),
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
