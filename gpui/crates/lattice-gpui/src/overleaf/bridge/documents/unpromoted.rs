use super::*;

impl OverleafBridge {
    pub(in crate::overleaf::bridge) fn can_start_promote_for(
        &self,
        path: &str,
        allow_existing_promote: bool,
    ) -> bool {
        if self.syncing || (!allow_existing_promote && self.documents.promoting.contains(path)) {
            return false;
        }
        if self
            .doc_of_path(path)
            .is_some_and(|id| self.documents.uncertain.contains(&id))
        {
            return false;
        }
        if self.live_file() == Some(path) && self.live_sending() {
            return false;
        }
        if self.documents.leaving.iter().any(|doc| doc.path == path) {
            return false;
        }
        if self.documents.held.iter().any(|doc| doc.path == path) {
            return false;
        }
        true
    }

    /// Release a held promotion reservation (e.g. when the conflict dialog is
    /// cancelled or replaced) and reconsider live ownership.
    pub(crate) fn cancel_promote(
        &mut self,
        token: &(PathBuf, u64, String),
        path: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.matches_project_token(token) {
            return;
        }
        self.end_promote(path);
        self.reconsider_live(cx);
        cx.notify();
    }

    /// Reserve `path` for promotion, cancelling any in-flight join and leaving
    /// any settled live session. Unlike `suspended`, `promoting` is never
    /// wiped by `after_sync_documents`.
    pub(in crate::overleaf::bridge) fn begin_promote(
        &mut self,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        self.documents.promoting.insert(path.to_string());
        let target_doc_id = self.doc_of_path(path);
        if self
            .documents
            .joining
            .as_ref()
            .is_some_and(|joining| target_doc_id.as_deref() == Some(joining.doc_id.as_str()))
            && let Some(joining) = self.documents.joining.take()
        {
            self.take_early(&joining.doc_id);
        }
        if self
            .documents
            .live
            .as_ref()
            .is_some_and(|doc| doc.path == path)
            && let Some(doc) = self.documents.live.take()
        {
            self.leave(doc, cx);
        }
    }

    pub(in crate::overleaf::bridge) fn end_promote(&mut self, path: &str) {
        self.documents.promoting.remove(path);
    }

    pub(in crate::overleaf::bridge) fn promoting_paths(&self) -> impl Iterator<Item = &String> {
        self.documents.promoting.iter()
    }

    pub fn is_unpromoted(&self, path: &str) -> bool {
        self.documents.unpromoted.contains(path)
    }

    pub fn unpromoted_paths(&self) -> Vec<String> {
        self.documents.unpromoted.iter().cloned().collect()
    }

    pub fn accepted_unpromoted_paths(&self) -> Vec<String> {
        self.documents.accepted_unpromoted.iter().cloned().collect()
    }

    /// Hold `paths` out of live editing and REST sync because the writer chose
    /// "Track new edits only" when enabling Overleaf Review sync.
    pub(crate) fn mark_unpromoted(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        for path in paths {
            let target_doc_id = self.doc_of_path(&path);
            if self
                .documents
                .joining
                .as_ref()
                .is_some_and(|joining| target_doc_id.as_deref() == Some(joining.doc_id.as_str()))
                && let Some(joining) = self.documents.joining.take()
            {
                self.take_early(&joining.doc_id);
            }
            self.documents.unpromoted.insert(path.clone());
            if self
                .documents
                .live
                .as_ref()
                .is_some_and(|doc| doc.path == path)
                && let Some(doc) = self.documents.live.take()
            {
                self.leave(doc, cx);
            }
        }
        self.reconsider_live(cx);
        cx.notify();
    }

    /// Hold locally accepted Agent/unpromoted edits, apply pending renames and
    /// undone local accepts, and (once `ready_for_prune`) release any
    /// `unpromoted` path whose local tracked changes were actually rejected
    /// (or deleted) rather than accepted locally.
    pub(crate) fn prune_cleared_unpromoted(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.documents.unpromoted.clear();
            self.documents.accepted_unpromoted.clear();
            return;
        };
        if !self.sync_track_changes_enabled() {
            return;
        }
        if self
            .pending_sync_write
            .as_ref()
            .is_some_and(|(pr, _, val, done)| pr == &root && !val && done.is_none())
        {
            return;
        }
        if self
            .unpromoted_write_backoff_until
            .is_some_and(|until| Instant::now() < until)
        {
            return;
        }
        if self
            .pending_unpromoted_write
            .as_ref()
            .is_some_and(|(pr, _, _, _, done)| pr == &root && done.is_none())
        {
            return;
        }
        let Some(store) = crate::history::review_mode::store::try_store(cx) else {
            return;
        };
        // Phase 1: always process renames, undone accepts, and new local
        // accepts even while `ready_for_prune` is false, so accepted edits
        // never stay unpersisted or race `sync_live_paths`.
        let prev_unpromoted = self.documents.unpromoted.clone();
        let prev_accepted_unpromoted = self.documents.accepted_unpromoted.clone();
        let (undone_accepts, renames) =
            store.update(cx, |st, _| st.drain_overleaf_review_events(&root));
        let mut rekeyed = false;
        for (from, to) in &renames {
            let map_path = |path: &str| -> Option<String> {
                if path == from.as_str() {
                    return Some(to.clone());
                }
                let rest = path.strip_prefix(from.as_str())?.strip_prefix('/')?;
                Some(format!("{to}/{rest}"))
            };
            let matches_target = |path: &str| -> bool {
                path == to.as_str()
                    || path
                        .strip_prefix(to.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            };
            if from != to {
                let keep = |p: &str| {
                    !matches_target(p)
                        || p == from.as_str()
                        || p.strip_prefix(from.as_str())
                            .is_some_and(|rest| rest.starts_with('/'))
                };
                let before_unp = self.documents.unpromoted.len();
                let before_acc = self.documents.accepted_unpromoted.len();
                self.documents.unpromoted.retain(|p| keep(p));
                self.documents.accepted_unpromoted.retain(|p| keep(p));
                if self.documents.unpromoted.len() != before_unp
                    || self.documents.accepted_unpromoted.len() != before_acc
                {
                    rekeyed = true;
                }
            }
            let next_unp: BTreeSet<String> = self
                .documents
                .unpromoted
                .iter()
                .map(|p| match map_path(p) {
                    Some(moved) => {
                        rekeyed = true;
                        moved
                    }
                    None => p.clone(),
                })
                .collect();
            let next_acc: BTreeSet<String> = self
                .documents
                .accepted_unpromoted
                .iter()
                .map(|p| match map_path(p) {
                    Some(moved) => {
                        rekeyed = true;
                        moved
                    }
                    None => p.clone(),
                })
                .collect();
            self.documents.unpromoted = next_unp;
            self.documents.accepted_unpromoted = next_acc;
        }
        let mut unaccepted = false;
        for path in &undone_accepts {
            if self.documents.accepted_unpromoted.remove(path) {
                unaccepted = true;
            }
        }
        let (accepted_any, accepted_agent) = store.read(cx).locally_accepted_snapshot(&root);
        let hold_agent_accepts =
            self.sync_track_changes_enabled() && !self.auto_move_agent_edits_enabled(cx);
        let mut newly_accepted: Vec<String> = Vec::new();
        for path in &accepted_any {
            if root.join(path).is_file()
                && self.documents.unpromoted.contains(path)
                && !self.documents.accepted_unpromoted.contains(path)
            {
                newly_accepted.push(path.clone());
            }
        }
        if hold_agent_accepts {
            for path in &accepted_agent {
                if root.join(path).is_file()
                    && !self.documents.accepted_unpromoted.contains(path)
                    && !newly_accepted.contains(path)
                {
                    newly_accepted.push(path.clone());
                }
            }
        }
        if !newly_accepted.is_empty() {
            for path in &newly_accepted {
                let target_doc_id = self.doc_of_path(path);
                if self.documents.joining.as_ref().is_some_and(|joining| {
                    target_doc_id.as_deref() == Some(joining.doc_id.as_str())
                }) && let Some(joining) = self.documents.joining.take()
                {
                    self.take_early(&joining.doc_id);
                }
                self.documents.unpromoted.insert(path.clone());
                self.documents.accepted_unpromoted.insert(path.clone());
                if self
                    .documents
                    .live
                    .as_ref()
                    .is_some_and(|doc| doc.path == *path)
                    && let Some(doc) = self.documents.live.take()
                {
                    self.leave(doc, cx);
                }
            }
        }
        // Phase 2: only prune cleared paths once tracking is loaded and scanned.
        let mut pruned = false;
        let mut to_forget: Vec<String> = Vec::new();
        let mut to_forget_gens: Vec<(String, u64)> = Vec::new();
        if store.read(cx).ready_for_prune(&root) {
            let still_changed: std::collections::BTreeSet<String> = {
                let st = store.read(cx);
                if !st.active(&root) {
                    std::collections::BTreeSet::new()
                } else {
                    st.changes(&root).into_iter().map(|(p, _)| p).collect()
                }
            };
            if !self.documents.unpromoted.is_empty() {
                let before = self.documents.unpromoted.len();
                let accepted_unpromoted = &self.documents.accepted_unpromoted;
                self.documents.unpromoted.retain(|path| {
                    let keep = still_changed.contains(path)
                        || ((accepted_unpromoted.contains(path) || accepted_any.contains(path))
                            && root.join(path).is_file());
                    if !keep {
                        to_forget.push(path.clone());
                    }
                    keep
                });
                let remaining_unpromoted = self.documents.unpromoted.clone();
                self.documents
                    .accepted_unpromoted
                    .retain(|path| remaining_unpromoted.contains(path));
                pruned = self.documents.unpromoted.len() != before;
            }
            for path in accepted_any.iter().chain(accepted_agent.iter()) {
                if !root.join(path).is_file()
                    && !still_changed.contains(path)
                    && !to_forget.contains(path)
                {
                    to_forget.push(path.clone());
                }
            }
            if !to_forget.is_empty() {
                let st = store.read(cx);
                for path in &to_forget {
                    if let Some(accept_gen) = st.local_accept_gen(&root, path) {
                        to_forget_gens.push((path.clone(), accept_gen));
                    }
                }
            }
        }
        let needs_write = pruned || !newly_accepted.is_empty() || rekeyed || unaccepted;
        if !needs_write {
            if !to_forget.is_empty() {
                store.update(cx, |st, _| {
                    st.forget_locally_accepted_paths(&root, &to_forget)
                });
            }
        } else {
            let remaining = self.documents.unpromoted.clone();
            let remaining_accepted = self.documents.accepted_unpromoted.clone();
            let remaining_vec: Vec<String> = remaining.iter().cloned().collect();
            let remaining_accepted_vec: Vec<String> = remaining_accepted.iter().cloned().collect();
            if let Some(link_for) = self.link.as_mut() {
                link_for.link.unpromoted_track_changes_paths = remaining_vec.clone();
                link_for.link.accepted_unpromoted_paths = remaining_accepted_vec.clone();
            }
            if let Some(project_id) = self.any_link().map(|l| l.project_id.clone()) {
                let epoch = self.project_epoch;
                self.pref_write_seq += 1;
                let seq = self.pref_write_seq;
                self.pending_unpromoted_write = Some((
                    root.clone(),
                    seq,
                    remaining.clone(),
                    remaining_accepted.clone(),
                    None,
                ));
                let write_root = root.clone();
                let write = self.queued_pref_write(
                    &root,
                    move || {
                        lattice_core::overleaf::set_unpromoted_and_accepted_paths(
                            &write_root,
                            &project_id,
                            remaining_vec,
                            remaining_accepted_vec,
                        )
                    },
                    cx,
                );
                cx.spawn(async move |this, cx| {
                    let result = write.await;
                    this.update(cx, |this, cx| {
                        let matches = this.project_epoch == epoch
                            && this
                                .pending_unpromoted_write
                                .as_ref()
                                .is_some_and(|(pr, s, _, _, _)| pr == &root && *s == seq);
                        if !matches {
                            return;
                        }
                        match result {
                            Ok(()) => {
                                this.unpromoted_write_backoff_until = None;
                                this.last_unpromoted_error = None;
                                if let Some(entry) = this.pending_unpromoted_write.as_mut() {
                                    entry.4 = Some(this.link_generation);
                                }
                                if !to_forget_gens.is_empty()
                                    && let Some(store) =
                                        crate::history::review_mode::store::try_store(cx)
                                {
                                    store.update(cx, |st, _| {
                                        st.forget_locally_accepted_paths_if_gen(
                                            &root,
                                            &to_forget_gens,
                                        );
                                    });
                                }
                                this.prune_cleared_unpromoted(cx);
                            }
                            Err(err) => {
                                this.pending_unpromoted_write = None;
                                this.unpromoted_write_backoff_until =
                                    Some(Instant::now() + Duration::from_secs(10));
                                this.documents.set_unpromoted(prev_unpromoted.clone());
                                this.documents
                                    .set_accepted_unpromoted(prev_accepted_unpromoted.clone());
                                if let Some(link_for) = this.link.as_mut() {
                                    link_for.link.unpromoted_track_changes_paths =
                                        prev_unpromoted.iter().cloned().collect();
                                    link_for.link.accepted_unpromoted_paths =
                                        prev_accepted_unpromoted.iter().cloned().collect();
                                }
                                if (!undone_accepts.is_empty() || !renames.is_empty())
                                    && let Some(store) =
                                        crate::history::review_mode::store::try_store(cx)
                                {
                                    store.update(cx, |st, _| {
                                        st.requeue_overleaf_review_events(
                                            &root,
                                            undone_accepts,
                                            renames,
                                        );
                                    });
                                }
                                let should_toast =
                                    this.last_unpromoted_error.as_deref() != Some(err.as_str());
                                this.last_unpromoted_error = Some(err.clone());
                                this.reconsider_live(cx);
                                cx.notify();
                                if should_toast {
                                    crate::notices::error(t!("Overleaf Review"), err, cx);
                                }
                                this.reload_link(cx);
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            } else if !to_forget.is_empty() {
                store.update(cx, |st, _| {
                    st.forget_locally_accepted_paths(&root, &to_forget)
                });
            }
            self.reconsider_live(cx);
            cx.notify();
        }
    }

    /// Wake polling, deferred whole-file flushes, pending manual syncs, and
    /// aborted pushes once Agent hold is no longer blocking `root`.
    pub(in crate::overleaf::bridge) fn wake_after_agent_hold_clear(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if !self.agent_hold_not_ready(cx) {
            if let Some(wake) = &self.poll_wake {
                let _ = wake.unbounded_send(());
            }
            if self.whole_files.has_boundary() && !self.whole_files.boundary_armed() {
                self.arm_boundary_flush(cx);
            }
            if self.pending_manual_sync && !self.syncing {
                self.pending_manual_sync = false;
                self.run_queued(cx);
            }
            if !self.staged
                && self.mode == OverleafSyncMode::Live
                && self.link().is_some()
                && self.local_pending
                && !self.syncing
                && !self.push_waiting
            {
                self.schedule_push(cx);
            }
        } else if self.pending_manual_sync && self.agent_hold_tracking_failed(cx) {
            self.pending_manual_sync = false;
            let err = t!("Waiting for Track changes to finish scanning local edits.").to_string();
            for waiter in self.queued_waiters.drain(..) {
                waiter.send(Err(err.clone())).ok();
            }
        }
    }

    /// Re-evaluate live document ownership after local Agent edits changed.
    pub fn reconsider_live_for_agent_changes(&mut self, cx: &mut Context<Self>) {
        self.prune_cleared_unpromoted(cx);
        self.reconsider_live(cx);
        self.wake_after_agent_hold_clear(cx);
    }
}
