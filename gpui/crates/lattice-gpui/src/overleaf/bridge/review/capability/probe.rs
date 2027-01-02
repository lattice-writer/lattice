use super::*;

impl OverleafBridge {
    pub(in crate::overleaf::bridge) fn schedule_capability_retry(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.review.capability_retry_task.is_some() || self.review.checking_capability {
            return;
        }
        let cooldown = Duration::from_secs(30);
        let mut wait = Duration::ZERO;
        if let Some(attempt) = self.review.last_probe_attempt
            && attempt.elapsed() < cooldown
        {
            wait = wait.max(cooldown.saturating_sub(attempt.elapsed()));
        }
        if let Some(until) = self.rate_limited_until {
            let now = std::time::Instant::now();
            if until > now {
                wait = wait.max(until.saturating_duration_since(now));
            }
        }
        if wait.is_zero() {
            return;
        }
        let wait = wait + Duration::from_millis(50);
        self.review.capability_retry_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.review.capability_retry_task = None;
                if !this.live_track_changes_blocked() || !this.documents.has_held() {
                    return;
                }
                this.maybe_refresh_stale_capability(cx);
                if matches!(
                    this.track_changes_availability(),
                    OverleafTrackChangesAvailability::Checking
                ) {
                    this.schedule_capability_retry(cx);
                }
            })
            .ok();
        }));
    }

    /// Manual (and stale auto-) refresh of Overleaf Track Changes support.
    /// Coalesces concurrent checks with a generation guard.
    pub fn refresh_track_changes_capability(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            cx.notify();
            return;
        };
        self.review.capability_retry_task = None;
        self.review.capability_generation += 1;
        let generation = self.review.capability_generation;
        self.review.checking_capability = true;
        cx.notify();

        // If the channel failed permanently in Live mode, respawn `channel::hold`.
        if self.mode == OverleafSyncMode::Live {
            if self.channel == ChannelStatus::Error {
                self.channel_task = None;
                self.apply(cx);
            } else if self.channel != ChannelStatus::Live
                && let Some(retry) = &self.channel_retry
            {
                let _ = retry.unbounded_send(());
            }
        }

        let need_rest_probe = self
            .any_link()
            .is_some_and(|link| link.sync_via != SyncVia::Git && !link.paused);
        let expected_project_id = self.any_link().map(|link| link.project_id.clone());
        let expected_project_id_bg = expected_project_id.clone();
        let probe_root = root.clone();
        let read = cx.background_spawn(async move {
            let config = super::super::super::config_dir();
            let status = crate::overleaf::account::status().ok();
            let link = overleaf::project_link(&probe_root).ok().flatten();
            let probed = if need_rest_probe
                && status.as_ref().is_some_and(|s| s.connected && !s.expired)
                && link.as_ref().is_some_and(|l| {
                    Some(&l.project_id) == expected_project_id_bg.as_ref()
                        && super::hosts::link_matches_session(
                            status.as_ref().map_or("", |s| s.host.as_str()),
                            &l.host,
                        )
                }) {
                Some(overleaf::probe_track_changes_capability(
                    &config,
                    &probe_root,
                ))
            } else {
                None
            };
            (status, probed)
        });
        self.review.capability_task = Some(cx.spawn(async move |this, cx| {
            let (status, probed) = read.await;
            this.update(cx, |this, cx| {
                if this.review.capability_generation != generation {
                    return;
                }
                this.review.checking_capability = false;
                let was_active = this.link.as_ref().is_some_and(|l| l.active);
                if let Some(status) = status {
                    this.status = Some(status);
                    if let Some(existing) = this.link.as_mut() {
                        existing.active = !existing.link.paused
                            && (existing.link.sync_via == SyncVia::Git
                                || (this.status.as_ref().is_some_and(|s| s.connected && !s.expired)
                                    && super::hosts::link_matches_session(
                                        this.status.as_ref().map_or("", |s| s.host.as_str()),
                                        &existing.link.host,
                                    )));
                    }
                }
                let now_active = this.link.as_ref().is_some_and(|l| l.active);
                if was_active != now_active || (now_active && this.channel_task.is_none()) {
                    this.apply(cx);
                }
                if let Some(result) = probed {
                    let same_project = this.any_link().map(|l| l.project_id.as_str())
                        == expected_project_id.as_deref();
                    if same_project {
                    match result {
                        Ok(capability) => {
                            if capability != TrackChangesCapability::Unknown {
                                let now = chrono::Utc::now()
                                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                                this.review.capability = capability;
                                this.review.capability_checked_at = Some(now.clone());
                                this.review.last_probe_attempt = None;
                                if let Some(existing) = this.link.as_mut() {
                                    existing.link.track_changes_capability =
                                        Some(capability.as_str().to_string());
                                    existing.link.track_changes_checked_at = Some(now);
                                }
                                let save_root = root.clone();
                                let save_root_bg = save_root.clone();
                                if let Some(expected_pid) = expected_project_id.clone() {
                                    this.queued_pref_write(
                                        &save_root,
                                        move || {
                                            let _ = overleaf::record_track_changes_capability_for_project(
                                                &save_root_bg,
                                                &expected_pid,
                                                capability,
                                            );
                                        },
                                        cx,
                                    )
                                    .detach();
                                }
                            } else {
                                // Do not persist or stamp `capability_checked_at` on `Unknown`;
                                // use an in-memory 30 s cooldown instead.
                                this.review.last_probe_attempt = Some(std::time::Instant::now());
                            }
                        }
                        Err(error) => {
                            let (settled_err, expired) =
                                super::super::super::settled::<()>(Err(error));
                            this.review.last_probe_attempt = Some(std::time::Instant::now());
                            if expired {
                                crate::overleaf::session_changed(cx);
                            } else if let Some(msg) = settled_err.err() {
                                this.review.error = Some(msg.into());
                            }
                        }
                    }
                    }
                }
                this.maybe_resume_held(cx);
                if this.live_track_changes_blocked()
                    && this.documents.has_held()
                    && matches!(
                        this.track_changes_availability(),
                        OverleafTrackChangesAvailability::Checking
                    )
                {
                    this.schedule_capability_retry(cx);
                }
                this.reconsider_live(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Trigger a single background refresh if state is `PlanUnsupported`,
    /// `ChannelOffline`, or `Checking` (unknown capability), and the last check
    /// is older than [`STALE_CHECK_AFTER`].
    pub fn maybe_refresh_stale_capability(&mut self, cx: &mut Context<Self>) {
        if self.review.checking_capability
            || self
                .rate_limited_until
                .is_some_and(|u| u > std::time::Instant::now())
            || self
                .review
                .last_probe_attempt
                .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        let availability = self.track_changes_availability();
        let retry_checking = matches!(availability, OverleafTrackChangesAvailability::Checking)
            && self.channel == ChannelStatus::Live
            && self.status.is_some();
        let is_offline = matches!(
            availability,
            OverleafTrackChangesAvailability::ChannelOffline { .. }
        );
        let should_retry = is_offline
            || matches!(
                availability,
                OverleafTrackChangesAvailability::PlanUnsupported
            )
            || retry_checking;
        if !should_retry {
            return;
        }
        let stale = is_offline
            || match self.last_capability_check() {
                None => true,
                Some(at) => chrono::DateTime::parse_from_rfc3339(at)
                    .map(|ts| {
                        let age = chrono::Utc::now().signed_duration_since(ts);
                        age.num_seconds() >= STALE_CHECK_AFTER.as_secs() as i64
                    })
                    .unwrap_or(true),
            };
        if stale {
            self.refresh_track_changes_capability(cx);
        }
    }
}
