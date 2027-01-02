use super::*;

impl ReviewModes {
    pub fn is_overleaf_sync_active(&self, root: &Path) -> bool {
        self.overleaf_sync_owners
            .get(root)
            .is_some_and(|owners| !owners.is_empty())
    }

    pub fn has_overleaf_agent_hold(&self, root: &Path) -> bool {
        self.overleaf_agent_hold_owners
            .get(root)
            .is_some_and(|owners| !owners.is_empty())
    }

    /// Record a local Accept decision on `path` while Overleaf Review sync is
    /// active so Overleaf Review sync never mistakes local Accept for promotion.
    /// Returns `true` when counted against Overleaf Review sync.
    pub fn note_local_accept(&mut self, root: &Path, path: &str, was_agent_pending: bool) -> bool {
        if !self.is_overleaf_sync_active(root) {
            return false;
        }
        if let Some(review) = self.projects.get_mut(root)
            && review.active
        {
            *review
                .local_accept_counts
                .entry(path.to_string())
                .or_insert(0) += 1;
            review.local_accept_seq = review.local_accept_seq.wrapping_add(1);
            let accept_gen = review.local_accept_seq;
            review
                .local_accept_gens
                .insert(path.to_string(), accept_gen);
            review.undone_local_accepts.remove(path);
            review.locally_accepted_any.insert(path.to_string());
            if was_agent_pending {
                *review
                    .local_agent_accept_counts
                    .entry(path.to_string())
                    .or_insert(0) += 1;
                review.locally_accepted_agent.insert(path.to_string());
            }
            return true;
        }
        false
    }

    /// Reverse one previously counted local Accept decision on `path`.
    /// Does not record `undone_local_accepts` when no count existed (for
    /// example after sync-off or enable already cleared accept tracking).
    pub fn undo_local_accept(&mut self, root: &Path, path: &str, was_agent: bool) {
        if let Some(review) = self.projects.get_mut(root) {
            if was_agent {
                let remove_agent = match review.local_agent_accept_counts.get_mut(path) {
                    Some(count) => {
                        *count = count.saturating_sub(1);
                        *count == 0
                    }
                    None => false,
                };
                if remove_agent {
                    review.local_agent_accept_counts.remove(path);
                    review.locally_accepted_agent.remove(path);
                }
            }
            let remove = match review.local_accept_counts.get_mut(path) {
                Some(count) => {
                    *count = count.saturating_sub(1);
                    *count == 0
                }
                None => false,
            };
            if remove {
                review.local_accept_counts.remove(path);
                review.local_agent_accept_counts.remove(path);
                review.local_accept_gens.remove(path);
                review.locally_accepted_any.remove(path);
                review.locally_accepted_agent.remove(path);
                review.undone_local_accepts.insert(path.to_string());
            }
        }
    }

    pub fn is_locally_accepted_agent(&self, root: &Path, path: &str) -> bool {
        self.projects
            .get(root)
            .is_some_and(|review| review.locally_accepted_agent.contains(path))
    }

    pub fn locally_accepted_agent_paths(&self, root: &Path) -> BTreeSet<String> {
        self.projects
            .get(root)
            .map(|review| review.locally_accepted_agent.clone())
            .unwrap_or_default()
    }

    pub fn locally_accepted_snapshot(&self, root: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
        self.projects.get(root).map_or_else(
            || (BTreeSet::new(), BTreeSet::new()),
            |review| {
                (
                    review.locally_accepted_any.clone(),
                    review.locally_accepted_agent.clone(),
                )
            },
        )
    }

    pub fn drain_overleaf_review_events(
        &mut self,
        root: &Path,
    ) -> (BTreeSet<String>, Vec<(String, String)>) {
        let renames = self
            .pending_overleaf_renames
            .remove(root)
            .unwrap_or_default();
        let undone = self
            .projects
            .get_mut(root)
            .map(|review| std::mem::take(&mut review.undone_local_accepts))
            .unwrap_or_default();
        (undone, renames)
    }

    pub fn local_accept_gen(&self, root: &Path, path: &str) -> Option<u64> {
        self.projects
            .get(root)
            .and_then(|review| review.local_accept_gens.get(path).copied())
    }

    pub fn forget_locally_accepted_paths(&mut self, root: &Path, paths: &[String]) {
        if let Some(review) = self.projects.get_mut(root) {
            for path in paths {
                review.locally_accepted_any.remove(path);
                review.locally_accepted_agent.remove(path);
                review.local_accept_counts.remove(path);
                review.local_agent_accept_counts.remove(path);
                review.local_accept_gens.remove(path);
                review.undone_local_accepts.remove(path);
            }
        }
    }

    pub fn forget_locally_accepted_paths_if_gen(&mut self, root: &Path, entries: &[(String, u64)]) {
        if let Some(review) = self.projects.get_mut(root) {
            for (path, expected_gen) in entries {
                if review.local_accept_gens.get(path).copied() == Some(*expected_gen) {
                    review.locally_accepted_any.remove(path);
                    review.locally_accepted_agent.remove(path);
                    review.local_accept_counts.remove(path);
                    review.local_agent_accept_counts.remove(path);
                    review.local_accept_gens.remove(path);
                    review.undone_local_accepts.remove(path);
                }
            }
        }
    }

    pub fn requeue_overleaf_review_events(
        &mut self,
        root: &Path,
        undone: BTreeSet<String>,
        mut renames: Vec<(String, String)>,
    ) {
        let newer_renames = self
            .pending_overleaf_renames
            .get(root)
            .cloned()
            .unwrap_or_default();
        if !renames.is_empty() {
            let entry = self
                .pending_overleaf_renames
                .entry(root.to_path_buf())
                .or_default();
            renames.append(entry);
            *entry = renames;
        }
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        for path in undone {
            let mut mapped = path;
            let mut overwritten = false;
            for (from, to) in &newer_renames {
                if let Some(next) = map_rename_path(&mapped, from, to) {
                    mapped = next;
                } else if from != to && matches_rename_prefix(&mapped, to) {
                    overwritten = true;
                    break;
                }
            }
            if !overwritten && !review.local_accept_counts.contains_key(&mapped) {
                review.undone_local_accepts.insert(mapped);
            }
        }
    }

    pub fn clear_locally_accepted(&mut self, root: &Path) {
        self.pending_overleaf_renames.remove(root);
        if let Some(review) = self.projects.get_mut(root) {
            review.locally_accepted_any.clear();
            review.locally_accepted_agent.clear();
            review.local_accept_counts.clear();
            review.local_agent_accept_counts.clear();
            review.local_accept_gens.clear();
            review.undone_local_accepts.clear();
        }
    }

    pub fn set_overleaf_review_tracking(
        &mut self,
        owner: EntityId,
        root: &Path,
        sync_enabled: bool,
        hold_agent: bool,
        cx: &mut Context<Self>,
    ) {
        self.overleaf_sync_known.insert(root.to_path_buf());
        if sync_enabled {
            self.overleaf_sync_owners
                .entry(root.to_path_buf())
                .or_default()
                .insert(owner);
        } else if let Some(owners) = self.overleaf_sync_owners.get_mut(root) {
            owners.remove(&owner);
            if owners.is_empty() {
                self.overleaf_sync_owners.remove(root);
            }
        }
        if !self.is_overleaf_sync_active(root) {
            self.pending_overleaf_renames.remove(root);
        }
        if hold_agent {
            self.overleaf_agent_hold_owners
                .entry(root.to_path_buf())
                .or_default()
                .insert(owner);
            let status = self.projects.get(root).map(|review| {
                (
                    review.loaded,
                    review.lifecycle_pending,
                    review.load_failed,
                    review.start_failed,
                    review.active,
                )
            });
            match status {
                Some((_, _, true, _, _)) | Some((_, _, _, true, _)) => {
                    self.retry_tracking_if_failed(root, true, cx);
                }
                Some((true, false, false, false, active)) => {
                    if !active {
                        self.start(root, true, cx);
                    }
                }
                _ => self.ensure(root, cx),
            }
        } else {
            if let Some(owners) = self.overleaf_agent_hold_owners.get_mut(root) {
                owners.remove(&owner);
                if owners.is_empty() {
                    self.overleaf_agent_hold_owners.remove(root);
                }
            }
            self.settle_off(root, cx);
        }
    }
}
