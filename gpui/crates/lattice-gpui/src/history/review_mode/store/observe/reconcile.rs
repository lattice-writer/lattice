use super::*;

impl ReviewModes {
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
        let cached_stats: HashMap<String, (StatKey, Arc<str>)> = if all {
            review.file_stats.clone()
        } else {
            HashMap::new()
        };
        let read_root = root.to_path_buf();
        let read = cx.background_executor().spawn(async move {
            // A folder that appeared may be all the watcher names.
            let folders: Vec<String> = candidates
                .iter()
                .filter(|path| read_root.join(path).is_dir())
                .map(|path| format!("{path}/"))
                .collect();
            if (all || !folders.is_empty())
                && let Ok(files) = project::listed_files(&read_root)
            {
                candidates.extend(
                    files.into_iter().filter(|path| {
                        all || folders.iter().any(|folder| path.starts_with(folder))
                    }),
                );
            }
            // A name the disk still opens but lists otherwise is gone, and
            // the listed one is read in its place.
            let respelled = project::respellings(&read_root, &candidates);
            candidates.extend(respelled.values().cloned());
            let reads: Vec<Read> = candidates
                .into_iter()
                .map(|path| {
                    if respelled.contains_key(&path) {
                        return Read {
                            found: Found::Absent,
                            identity: project::file_identity(&read_root, &path),
                            stat: None,
                            path,
                        };
                    }
                    let identity = project::file_identity(&read_root, &path);
                    let meta = std::fs::symlink_metadata(read_root.join(&path)).ok();
                    let stat = meta.as_ref().and_then(|m| {
                        let mtime = m.modified().ok()?;
                        let stable = mtime
                            .elapsed()
                            .is_ok_and(|age| age >= std::time::Duration::from_secs(2));
                        stable.then_some((Some(mtime), m.len(), identity))
                    });
                    if all
                        && let (Some(stat), Some((cached, text))) =
                            (stat.as_ref(), cached_stats.get(&path))
                        && cached == stat
                        && meta
                            .as_ref()
                            .is_some_and(|m| m.is_file() && !m.file_type().is_symlink())
                    {
                        return Read {
                            found: Found::Text(text.to_string()),
                            identity,
                            stat: Some(*stat),
                            path,
                        };
                    }
                    Read {
                        found: project::find_tracked(&read_root, &path),
                        // Kept for a gone name: it pairs it with the listed one
                        // when tracking has only just been loaded.
                        identity,
                        stat,
                        path,
                    }
                })
                .collect();
            let differs = all
                || reads.iter().any(|read| match &read.found {
                    Found::Text(text) => {
                        seen.get(&read.path).map(String::as_str) != Some(editor_text(text).as_ref())
                    }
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
                    cx.notify();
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
                    if let Some(stat) = read.stat {
                        review
                            .file_stats
                            .insert(path.clone(), (stat, Arc::from(text.as_str())));
                    } else {
                        review.file_stats.remove(&path);
                    }
                    review.blocked.remove(&path);
                    if moved.brought.contains(&path) {
                        self.take_version(root, &path, &editor_text(&text), mark, cx);
                    } else {
                        self.observe_disk(root, &path, &text, mark, cx);
                    }
                }
                Found::Untracked(reason) => {
                    review.file_stats.remove(&path);
                    if based || review.changes.contains_key(&path) {
                        self.block(root, &path, reason, cx);
                    }
                }
                Found::Absent if based && !moved.removed.contains(&path) => {
                    review.file_stats.remove(&path);
                    self.observe_deletion(root, &path, mark, cx)
                }
                Found::Absent => {
                    review.file_stats.remove(&path);
                    self.forget_as_of(root, &path, mark, cx)
                }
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
        if !self.tracks_agent(root) && self.automatic(root) {
            self.forget_as_of(root, path, mark, cx);
            return;
        }
        self.bump(root, path);
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        let base = review
            .bases
            .get(path)
            .map(|b| b.to_string())
            .unwrap_or_default();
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
            let authors = review.authors.get(path).map(|authors| authors.seen.clone());
            authors.or_else(|| review.bases.get(path).map(|b| b.to_string()))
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
                    text: editor_text(text).into_owned(),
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

/// True when applying `edits` (sorted, non-overlapping, valid UTF-8 bounds)
/// directly to `before` yields `after` byte for byte — zero allocation.
pub(super) fn edits_match(before: &str, after: &str, edits: &[diff::Edit]) -> bool {
    let mut old_at = 0usize;
    let mut new_at = 0usize;
    for edit in edits {
        if edit.range.start < old_at
            || edit.range.end < edit.range.start
            || edit.range.end > before.len()
            || !before.is_char_boundary(edit.range.start)
            || !before.is_char_boundary(edit.range.end)
        {
            return false;
        }
        let unchanged = &before[old_at..edit.range.start];
        let Some(after_unchanged) = after.get(new_at..new_at + unchanged.len()) else {
            return false;
        };
        if after_unchanged != unchanged {
            return false;
        }
        new_at += unchanged.len();
        let Some(after_insert) = after.get(new_at..new_at + edit.insert.len()) else {
            return false;
        };
        if after_insert != edit.insert.as_str() {
            return false;
        }
        new_at += edit.insert.len();
        old_at = edit.range.end;
    }
    before[old_at..] == after[new_at..]
}
