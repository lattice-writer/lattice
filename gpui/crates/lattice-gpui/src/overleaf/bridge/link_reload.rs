use super::*;

impl OverleafBridge {
    /// Serialize preference writes to `.research/overleaf.json` per root in FIFO order.
    pub(super) fn queued_pref_write<T: Send + 'static>(
        &mut self,
        root: &Path,
        work: impl FnOnce() -> T + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<T> {
        use futures::FutureExt as _;
        let before = self.pref_write_tail.get(root).cloned();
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
        self.pref_write_tail
            .insert(root.to_path_buf(), tail.shared());
        task
    }

    /// Snapshot identifying the exact open project root, switch/relink epoch,
    /// and linked Overleaf project id (prevents A→B→A and relink races).
    pub fn project_token(&self) -> Option<(PathBuf, u64, String)> {
        let root = self.root.clone()?;
        let project_id = self.any_link()?.project_id.clone();
        Some((root, self.project_epoch, project_id))
    }

    /// True when `token` still matches the currently open and linked project.
    pub fn matches_project_token(&self, token: &(PathBuf, u64, String)) -> bool {
        self.root.as_deref() == Some(token.0.as_path())
            && self.project_epoch == token.1
            && self
                .any_link()
                .is_some_and(|link| link.project_id == token.2)
    }

    /// Read the project's link and the session again (after a sync, a
    /// change in Settings, a sign-in or out), then run what it calls for.
    pub fn reload_link(&mut self, cx: &mut Context<Self>) {
        if self.staged {
            return;
        }
        self.link_generation += 1;
        let generation = self.link_generation;
        let session = super::session_generation(cx);
        if session != self.session_seen && self.channel == ChannelStatus::Error {
            self.channel_task = None;
        }
        self.session_seen = session;
        let Some(root) = self.root.clone() else {
            self.link = None;
            self.stop(cx);
            return;
        };
        let read = cx.background_spawn(async move {
            let status = super::account::status().ok();
            let link = sync::link(&root).ok().flatten();
            (status, link)
        });
        self.link_task = Some(cx.spawn(async move |this, cx| {
            let (status, link) = read.await;
            this.update(cx, |this, cx| {
                if this.link_generation != generation {
                    return;
                }
                let session_host = status.as_ref().map(|s| s.host.clone()).unwrap_or_default();
                let current_root = this.root.clone();
                let prev_project_id = this.any_link().map(|l| l.project_id.clone());
                let prev_avail = this.track_changes_availability();
                let prev_blocked = this.live_track_changes_blocked();
                let prev_tc_fields = this.any_link().map(|l| {
                    (
                        l.sync_track_changes,
                        l.auto_move_agent_edits,
                        l.track_changes_capability.clone(),
                        l.unpromoted_track_changes_paths.clone(),
                        l.accepted_unpromoted_paths.clone(),
                    )
                });
                let next_project_id = link.as_ref().map(|l| l.project_id.clone());
                if prev_project_id.is_some() && prev_project_id != next_project_id {
                    this.project_epoch += 1;
                    this.pending_sync_write = None;
                    this.pending_auto_move_write = None;
                    this.pending_unpromoted_write = None;
                    this.unpromoted_write_backoff_until = None;
                    this.last_unpromoted_error = None;
                    if let Some(root) = current_root.as_deref()
                        && let Some(store) = crate::history::review_mode::store::try_store(cx)
                    {
                        store.update(cx, |st, _| st.clear_locally_accepted(root));
                    }
                    this.cancel_sync(cx);
                    this.sync_waiters.clear();
                    this.queued_waiters.clear();
                    this.pending_manual_sync = false;
                    this.syncing = false;
                    this.remote_changes = false;
                    this.local_pending = false;
                    this.transport_retry = false;
                    this.refusals = 0;
                    this.rate_limited_until = None;
                    this.rate_limits = 0;
                    this.cooldown_task = None;
                    this.version_read = None;
                    this.declined_deletes.clear();
                    this.whole_files = Default::default();
                    this.warned_build_files.clear();
                    // Discard live/leaving/queued docs & checkpoints BEFORE leave_channel
                    // so documents_dropped cannot write project A's text into project B.
                    this.documents.discard_for_relink();
                    this.leave_channel(cx);
                    this.entities.clear();
                    this.entity_list = None;
                    this.toasted_failure = None;
                    this.rejoined = false;
                    this.review_reset();
                    this.chat_reset();
                }
                this.link = link.map(|mut link| {
                    if link.host.trim().is_empty() {
                        link.host = session_host.clone();
                    }
                    if let Some((pr, _, val, done_gen)) = this.pending_sync_write.clone()
                        && current_root.as_deref() == Some(pr.as_path())
                    {
                        if done_gen.is_none_or(|dg| generation <= dg) {
                            if val || done_gen.is_some() {
                                link.sync_track_changes = val;
                            }
                        } else {
                            this.pending_sync_write = None;
                        }
                    }
                    if let Some((pr, _, val, done_gen)) = this.pending_auto_move_write.clone()
                        && current_root.as_deref() == Some(pr.as_path())
                    {
                        if done_gen.is_none_or(|dg| generation <= dg) {
                            if !val || done_gen.is_some() {
                                link.auto_move_agent_edits = val;
                            }
                        } else {
                            this.pending_auto_move_write = None;
                        }
                    }
                    let keep_pending_unpromoted = if let Some((pr, _, val, acc, done_gen)) =
                        this.pending_unpromoted_write.clone()
                        && current_root.as_deref() == Some(pr.as_path())
                    {
                        if done_gen.is_none_or(|dg| generation <= dg) {
                            link.unpromoted_track_changes_paths = val.iter().cloned().collect();
                            link.accepted_unpromoted_paths = acc.iter().cloned().collect();
                            true
                        } else {
                            this.pending_unpromoted_write = None;
                            this.unpromoted_write_backoff_until = None;
                            this.last_unpromoted_error = None;
                            false
                        }
                    } else {
                        false
                    };
                    if !keep_pending_unpromoted {
                        this.documents.set_unpromoted(
                            link.unpromoted_track_changes_paths
                                .iter()
                                .cloned()
                                .collect(),
                        );
                        this.documents.set_accepted_unpromoted(
                            link.accepted_unpromoted_paths.iter().cloned().collect(),
                        );
                    }
                    // Hydrate persisted Track Changes state immediately.
                    this.review.sync_track_changes = link.sync_track_changes;
                    if let Some(cap) = link.track_changes_capability.as_deref() {
                        let parsed =
                            lattice_core::overleaf_rt::TrackChangesCapability::parse(Some(cap));
                        if parsed != lattice_core::overleaf_rt::TrackChangesCapability::Unknown {
                            this.review.capability = parsed;
                        }
                    }
                    if link.track_changes_checked_at.is_some() {
                        this.review.capability_checked_at = link.track_changes_checked_at.clone();
                    }
                    // Git sync needs no web session: its token is the
                    // credential.
                    let active = !link.paused
                        && (link.sync_via == lattice_core::overleaf::SyncVia::Git
                            || (status
                                .as_ref()
                                .is_some_and(|status| status.connected && !status.expired)
                                && link_matches_session(&session_host, &link.host)));
                    LinkFor { link, active }
                });
                this.status = status;
                let mode = this.wanted_mode(cx);
                let mode_changed = mode != this.mode;
                let tc_changed = this.any_link().map(|l| {
                    (
                        l.sync_track_changes,
                        l.auto_move_agent_edits,
                        l.track_changes_capability.clone(),
                        l.unpromoted_track_changes_paths.clone(),
                        l.accepted_unpromoted_paths.clone(),
                    )
                }) != prev_tc_fields;
                this.mode = mode;
                this.apply(cx);
                if this.link().is_some() {
                    this.maybe_refresh_stale_capability(cx);
                }
                this.sync_agent_hold_tracking(cx);
                if this.sync_track_changes_enabled() {
                    this.prune_cleared_unpromoted(cx);
                }
                this.maybe_resume_held(cx);
                this.wake_after_agent_hold_clear(cx);
                if mode_changed
                    || tc_changed
                    || prev_avail != this.track_changes_availability()
                    || prev_blocked != this.live_track_changes_blocked()
                {
                    this.reconsider_live(cx);
                }
                if let Some(resumed) = this.resuming.take()
                    && this.is_current(&resumed)
                    && this.link().is_some()
                {
                    cx.emit(OverleafBridgeEvent::Resumed);
                }
                cx.emit(OverleafBridgeEvent::RulesChanged);
                this.check_build_files(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The session changed somewhere (another window signed in or out, a
    /// request found it expired): read the link again.
    pub fn check_session(&mut self, cx: &mut Context<Self>) {
        if self.staged {
            return;
        }
        if super::session_generation(cx) != self.session_seen {
            self.reload_link(cx);
        }
    }
}
