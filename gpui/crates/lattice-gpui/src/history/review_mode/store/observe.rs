//! Every text a tracked file is seen to hold, and whose it is: what an
//! editor types, what a page edits, and what turns up on disk.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{App, Context};
use lattice_core::project::{self, Author, Authorship};
use serde_json::Value;

use super::{Expected, ReviewModes, editor_text, report};
use crate::history::review_mode::diff;

/// How long after the Agent's turn ends a disk write is still its own: the
/// watcher reports it a moment later.
const TURN_TAIL: Duration = Duration::from_secs(2);
/// How long after a restore is asked for its writes are still its own.
const RESTORE_TAKES: Duration = Duration::from_secs(5);
/// How long a write an MCP client announced is waited for.
const EXPECTED_FOR: Duration = Duration::from_secs(10);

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
}

/// What reading one file off the main thread found.
struct Read {
    path: String,
    /// The text, if the file is there and can be tracked.
    text: Option<String>,
    exists: bool,
    authorship: Option<Authorship>,
}

/// A board's elements carry counters that a resave changes without the
/// drawing changing.
fn same_content(path: &str, base: &str, text: &str) -> bool {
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
        self.on(root)
            .and_then(|review| review.authors.get(path))
            .map_or_else(
                || vec![Author::Outside],
                |authors| authors.authors(from..to),
            )
    }

    /// An MCP client named `by` is about to write `path`.
    pub fn expect(&mut self, root: &Path, path: &str, text: Option<&str>, by: &str) {
        self.expected
            .retain(|expected| expected.at.elapsed() < EXPECTED_FOR);
        self.expected.push(Expected {
            root: root.to_path_buf(),
            path: path.to_string(),
            text: text.map(editor_text),
            by: by.to_string(),
            at: Instant::now(),
        });
    }

    /// History is restoring `only`, or the whole project: what it writes is
    /// another version, not a change.
    pub fn restoring(&mut self, root: &Path, only: Option<String>) {
        if let Some(review) = self.projects.get_mut(root) {
            review.restoring = Some((Instant::now(), only));
        }
    }

    /// The Agent panel's turn in `root` ended.
    pub fn turn_ended(&mut self, root: &Path) {
        self.turn_ended.insert(root.to_path_buf(), Instant::now());
    }

    fn announced(&mut self, root: &Path, path: &str, text: &str) -> Option<Author> {
        let at = self.expected.iter().position(|expected| {
            expected.at.elapsed() < EXPECTED_FOR
                && expected.root == root
                && expected.path == path
                && expected
                    .text
                    .as_deref()
                    .is_none_or(|expected| expected == text)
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
        let Some(review) = self.on(root) else {
            return;
        };
        if review.excluded.contains(path) {
            return;
        }
        if !review.bases.contains_key(path)
            && (text.len() as u64 > project::LARGEST_TRACKED_FILE
                || !project::is_tracked_location(root, path))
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
        let seen = seen.unwrap_or_default();
        let author = match source {
            Source::Coauthor => None,
            _ => Some(
                self.announced(root, path, &text)
                    .unwrap_or_else(|| match source {
                        Source::Typed => Author::You,
                        Source::Page if !self.agent_writing(root, cx) => Author::You,
                        Source::Disk if !self.agent_writing(root, cx) => Author::Outside,
                        _ => Author::Agent,
                    }),
            ),
        };
        let edits: Vec<_> = diff::edits_between(&seen, &text)
            .into_iter()
            .map(|edit| (edit.range, edit.insert))
            .collect();
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        // For the Agent's changes alone, what the writer types is part of
        // what they are reviewed against.
        let accepted = review.automatic && author == Some(Author::You);
        if accepted {
            let base = match review.bases.get(path) {
                Some(base) => diff::base_after(base, &seen, &text).0,
                None => text.clone(),
            };
            review.bases.insert(path.to_string(), base);
        }
        review
            .authors
            .entry(path.to_string())
            .or_insert_with(|| Authorship::new(seen))
            .record(&edits, author.as_ref().filter(|_| !accepted));
        self.refresh(root, path, Some(&text), cx);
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
        self.save_soon(root, path, cx);
        cx.notify();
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
        if !known {
            return;
        }
        cx.notify();
        let (gone_root, gone) = (root.to_path_buf(), path.to_string());
        let removed = cx
            .background_executor()
            .spawn(async move { project::remove_tracked_base(&gone_root, &gone) });
        cx.spawn(async move |_, cx| {
            if let Err(message) = removed.await {
                cx.update(|cx| report(&message, cx));
            }
        })
        .detach();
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
            let mut candidates: std::collections::BTreeSet<String> = match &paths {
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
                    .filter(|path| !read_root.join(path).is_dir())
                    .collect(),
                None => known.iter().cloned().collect(),
            };
            if paths.is_none()
                && let Ok((texts, _)) = project::tracked_files(&read_root)
            {
                candidates.extend(texts.into_keys());
            }
            let reads: Vec<Read> = candidates
                .into_iter()
                .map(|path| Read {
                    text: project::tracked_text(&read_root, &path),
                    exists: read_root.join(&path).exists(),
                    authorship: project::load_authorship(&read_root, &path),
                    path,
                })
                .collect();
            let moved = lattice_core::git::head_move(&read_root);
            let switched = head.is_some()
                && moved
                    .as_ref()
                    .is_some_and(|(entry, switched)| *switched && head.as_ref() != Some(entry));
            let committed = if switched {
                let paths: Vec<String> = reads.iter().map(|read| read.path.clone()).collect();
                lattice_core::git::committed_paths(&read_root, &paths)
            } else {
                Vec::new()
            };
            (reads, moved.map(|(entry, _)| entry), switched, committed)
        });
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let (reads, head, switched, committed) = read.await;
            this.update(cx, |this, cx| {
                if this.on(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                if let Some(review) = this.projects.get_mut(&root) {
                    review.head = head;
                }
                this.take(&root, reads, switched, &committed, cx);
            })
            .ok();
        })
        .detach();
    }

    fn take(
        &mut self,
        root: &PathBuf,
        reads: Vec<Read>,
        switched: bool,
        committed: &[String],
        cx: &mut Context<Self>,
    ) {
        // A buffer with unsaved edits is what its file holds, to the writer.
        let dirty: Vec<String> = self
            .editors_in(root, None, cx)
            .into_iter()
            .filter(|(_, editor)| editor.read(cx).is_dirty(cx))
            .map(|(path, _)| path)
            .collect();
        self.pair_renames(root, &reads, cx);
        for read in reads {
            let path = read.path;
            if dirty.contains(&path) {
                continue;
            }
            let Some(review) = self.projects.get_mut(root) else {
                return;
            };
            if let Some(authorship) = read.authorship
                && !review.authors.contains_key(&path)
            {
                review.authors.insert(path.clone(), authorship);
            }
            let based = review.bases.contains_key(&path);
            let restored = review.restoring.as_ref().is_some_and(|(at, only)| {
                at.elapsed() < RESTORE_TAKES && only.as_ref().is_none_or(|only| *only == path)
            });
            match read.text {
                Some(text) if restored || switched && committed.contains(&path) => {
                    review.authors.remove(&path);
                    review.excluded.remove(&path);
                    review.bases.insert(path.clone(), editor_text(&text));
                    self.refresh(root, &path, Some(&editor_text(&text)), cx);
                }
                Some(text) => self.observe(root, &path, &text, Source::Disk, cx),
                None if read.exists => {}
                None if based && !switched && !restored => {
                    if review.changes.get(&path) != Some(&Change::Deleted) {
                        review.changes.insert(path, Change::Deleted);
                        cx.notify();
                    }
                }
                None => self.forget(root, &path, cx),
            }
        }
    }

    /// A file gone and another made with the very text it had is a rename.
    fn pair_renames(&mut self, root: &Path, reads: &[Read], cx: &mut Context<Self>) {
        let Some(review) = self.on(root) else {
            return;
        };
        let mut moves: Vec<(String, String)> = Vec::new();
        for gone in reads.iter().filter(|read| !read.exists) {
            let Some(last) = review
                .authors
                .get(&gone.path)
                .map(|authors| &authors.seen)
                .or_else(|| review.bases.get(&gone.path))
                .filter(|last| !last.is_empty() && review.bases.contains_key(&gone.path))
            else {
                continue;
            };
            let made = reads.iter().find(|read| {
                !review.bases.contains_key(&read.path)
                    && !moves.iter().any(|(_, to)| *to == read.path)
                    && read.text.as_deref().map(editor_text).as_ref() == Some(last)
            });
            if let Some(made) = made {
                moves.push((gone.path.clone(), made.path.clone()));
            }
        }
        if !moves.is_empty() {
            for (_, to) in &moves {
                if let Some(review) = self.projects.get_mut(root) {
                    review.authors.remove(to);
                    review.changes.remove(to);
                }
            }
            self.moved(root, &moves, cx);
        }
    }
}
