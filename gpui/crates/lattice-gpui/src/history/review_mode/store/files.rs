use super::*;

impl ReviewModes {
    /// Write `path`'s authors, and its base if that changed, a moment from now.
    pub(in crate::history::review_mode::store) fn save_soon(
        &mut self,
        root: &Path,
        path: &str,
        base: bool,
        cx: &mut Context<Self>,
    ) {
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
    pub(super) fn flush_one(
        &mut self,
        root: &Path,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let review = self.projects.get_mut(root)?;
        let (_, base_changed) = review.pending.remove(path)?;
        if !review.active {
            return None;
        }
        let base = base_changed
            .then(|| review.bases.get(path).map(|base| base.to_string()))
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
            if let Some(review) = self.projects.get_mut(root) {
                for (from, to) in changes {
                    rekey_locally_accepted(review, from, to);
                }
            }
            let maybe_linked_unloaded = !self.overleaf_sync_known.contains(root)
                && root.join(".research/overleaf.json").is_file();
            let track = self.is_overleaf_sync_active(root)
                || maybe_linked_unloaded
                || self
                    .projects
                    .get(root)
                    .is_some_and(|r| !r.locally_accepted_any.is_empty());
            if track {
                let entry = self
                    .pending_overleaf_renames
                    .entry(root.to_path_buf())
                    .or_default();
                for (from, to) in changes {
                    entry.push((from.clone(), to.clone()));
                }
                cx.notify();
            }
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
        // Writes noted under the old name and not read yet move with it.
        signed_writes::moving(&root.join(from)).to(&root.join(to));
        let track_rename = self.is_overleaf_sync_active(root);
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        if from != to {
            let keep = |p: &str| !matches_rename_prefix(p, to) || matches_rename_prefix(p, from);
            review.bases.retain(|p, _| keep(p));
            review.hunks.retain(|p, _| keep(p));
            review.file_stats.retain(|p, _| keep(p));
            review.blocked.retain(|p, _| keep(p));
            review.identities.retain(|p, _| keep(p));
            review.typed.retain(|p, _| keep(p));
            review.steps.retain(|p, _| keep(p));
            review.authors.retain(|p, _| keep(p));
            review.changes.retain(|p, _| keep(p));
            review.excluded.retain(|p| keep(p));
        }
        rekey_locally_accepted(review, from, to);
        let has_accepted = !review.locally_accepted_any.is_empty();
        let renamed = |path: &str| map_rename_path(path, from, to);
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
            if let Some(hunks) = review.hunks.remove(&path) {
                review.hunks.insert(moved.clone(), hunks);
            }
            if let Some(stat) = review.file_stats.remove(&path) {
                review.file_stats.insert(moved.clone(), stat);
            }
            if let Some(reason) = review.blocked.remove(&path) {
                review.blocked.insert(moved.clone(), reason);
            }
            if let Some(identity) = review.identities.remove(&path) {
                review.identities.insert(moved.clone(), identity);
            }
            if let Some(run) = review.typed.remove(&path) {
                review.typed.insert(moved.clone(), run);
            }
            if let Some(steps) = review.steps.remove(&path) {
                review.steps.insert(moved.clone(), steps);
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
        if track_rename || has_accepted {
            self.pending_overleaf_renames
                .entry(root.to_path_buf())
                .or_default()
                .push((from.to_string(), to.to_string()));
        }
    }
}
