//! Pre-check state machine, capability refresh lifecycle, and per-project
//! Track Changes sync toggles for Overleaf Review.
//!
//! Turning Overleaf Review sync ON tags **only** this account's own edits with
//! `meta.tc`; it never mutates Overleaf's project-wide `trackChangesState` for
//! co-authors. Co-author tags remain actionable via `accept_changes` /
//! `reject_changes` regardless of whether this toggle is ON or OFF.

use std::time::Duration;

use gpui::{App, Context, SharedString};
use lattice_core::overleaf::{self, OverleafLink, OverleafStatus, SyncVia};
use lattice_core::overleaf_rt::{Permission, TrackChangesCapability};
use lattice_i18n::t;
use lattice_settings::OverleafSyncMode;

use super::*;
use crate::overleaf::ChannelStatus;

/// Re-check `PlanUnsupported` / `ChannelOffline` automatically if older than this.
pub(super) const STALE_CHECK_AFTER: Duration = Duration::from_secs(15 * 60);

/// Ordered fail-closed pre-check state for syncing local Track Changes with Overleaf Review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverleafTrackChangesAvailability {
    NotLinked,
    GitBridge,
    SyncPaused,
    SignedOut,
    SessionExpired,
    HostMismatch { host: SharedString },
    ManualSyncMode,
    Checking,
    ChannelOffline { reason: SharedString },
    ReadOnly,
    PlanUnsupported,
    Available { remote_on: bool, can_accept: bool },
}

impl OverleafTrackChangesAvailability {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    pub fn can_open_settings(&self) -> bool {
        matches!(
            self,
            Self::GitBridge
                | Self::SyncPaused
                | Self::SignedOut
                | Self::SessionExpired
                | Self::HostMismatch { .. }
                | Self::ManualSyncMode
                | Self::ChannelOffline { .. }
        )
    }

    /// Plain-language note shown under the greyed-out toggle (or reviewer-role
    /// note when available with `Permission::Review`).
    pub fn reason(&self) -> Option<SharedString> {
        match self {
            Self::NotLinked => Some(t!("Link this project to Overleaf to sync tracked changes.").into()),
            Self::GitBridge => Some(
                t!("Overleaf Review sync isn’t available with Git bridge sync. Switch to Overleaf sync in Settings › Overleaf.")
                    .into(),
            ),
            Self::SyncPaused => Some(
                t!("Overleaf syncing is paused. Resume syncing to use Overleaf Review.").into(),
            ),
            Self::SignedOut => Some(
                t!("Sign in to Overleaf in Settings › Overleaf to check Track Changes.").into(),
            ),
            Self::SessionExpired => Some(
                t!("Your Overleaf session expired. Reconnect in Settings › Overleaf to check Track Changes.")
                    .into(),
            ),
            Self::HostMismatch { host } => Some(
                t!(
                    "Sign in to {host} in Settings › Overleaf to check Track Changes.",
                    host = host.as_ref()
                )
                .into(),
            ),
            Self::ManualSyncMode => Some(
                t!("Switch Overleaf sync mode to Live sync so tracked changes sync in real time.")
                    .into(),
            ),
            Self::Checking => Some(t!("Checking Overleaf Track Changes support…").into()),
            Self::ChannelOffline { reason } => Some(
                t!(
                    "Overleaf live channel is offline ({reason}). Reconnect or click Refresh.",
                    reason = reason.as_ref()
                )
                .into(),
            ),
            Self::ReadOnly => Some(
                t!("Your Overleaf account has read-only access to this project.").into(),
            ),
            Self::PlanUnsupported => Some(
                t!("Track Changes isn’t available on this Overleaf project (requires a paid or institutional Overleaf plan for the project owner). Local Track Changes still works.")
                    .into(),
            ),
            Self::Available { can_accept: false, .. } => Some(
                t!("Reviewer role: your edits sync as suggestions, but only editors/owners can accept changes.")
                    .into(),
            ),
            Self::Available { can_accept: true, .. } => None,
        }
    }
}

/// Pure priority evaluator so every pre-check state can be unit-tested cleanly.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_availability(
    link: Option<&OverleafLink>,
    status: Option<&OverleafStatus>,
    mode: OverleafSyncMode,
    channel: ChannelStatus,
    channel_detail: Option<&SharedString>,
    checking: bool,
    permission: Option<Permission>,
    capability: TrackChangesCapability,
    remote_on: bool,
) -> OverleafTrackChangesAvailability {
    let Some(link) = link else {
        return OverleafTrackChangesAvailability::NotLinked;
    };
    if link.sync_via == SyncVia::Git {
        return OverleafTrackChangesAvailability::GitBridge;
    }
    if link.paused {
        return OverleafTrackChangesAvailability::SyncPaused;
    }
    match status {
        Some(status) if status.expired => return OverleafTrackChangesAvailability::SessionExpired,
        Some(status) if !status.connected => return OverleafTrackChangesAvailability::SignedOut,
        Some(status) if !super::hosts::link_matches_session(&status.host, &link.host) => {
            return OverleafTrackChangesAvailability::HostMismatch {
                host: link.host.clone().into(),
            };
        }
        None => return OverleafTrackChangesAvailability::Checking,
        Some(_) => {}
    }
    if mode != OverleafSyncMode::Live {
        return OverleafTrackChangesAvailability::ManualSyncMode;
    }
    if checking || channel == ChannelStatus::Connecting {
        return OverleafTrackChangesAvailability::Checking;
    }
    if channel != ChannelStatus::Live {
        let reason = channel_detail
            .cloned()
            .unwrap_or_else(|| t!("disconnected").into());
        return OverleafTrackChangesAvailability::ChannelOffline { reason };
    }
    let effective_permission =
        permission.unwrap_or_else(|| Permission::parse(link.permission.as_deref()));
    if effective_permission == Permission::Unknown {
        return OverleafTrackChangesAvailability::Checking;
    }
    if effective_permission == Permission::ReadOnly {
        return OverleafTrackChangesAvailability::ReadOnly;
    }
    let effective_capability = if capability != TrackChangesCapability::Unknown {
        capability
    } else {
        TrackChangesCapability::parse(link.track_changes_capability.as_deref())
    };
    if effective_capability == TrackChangesCapability::Unsupported {
        return OverleafTrackChangesAvailability::PlanUnsupported;
    }
    if effective_capability == TrackChangesCapability::Unknown && !remote_on {
        return OverleafTrackChangesAvailability::Checking;
    }
    OverleafTrackChangesAvailability::Available {
        remote_on,
        can_accept: effective_permission.can_write(),
    }
}

impl OverleafBridge {
    /// Current fail-closed availability state for syncing Track Changes with Overleaf.
    pub fn track_changes_availability(&self) -> OverleafTrackChangesAvailability {
        evaluate_availability(
            self.any_link(),
            self.status.as_ref(),
            self.mode,
            self.channel,
            self.channel_detail.as_ref(),
            self.review.checking_capability,
            self.review.permission,
            self.review.capability,
            self.review.track_changes,
        )
    }

    /// True when the user has opted into per-project Overleaf Review sync.
    pub fn sync_track_changes_enabled(&self) -> bool {
        self.any_link().is_some_and(|link| link.sync_track_changes)
    }

    /// True while Overleaf Review sync with Agent hold is enabled but local
    /// `ReviewModes` has not finished loading and scanning `root` yet.
    pub(crate) fn agent_hold_not_ready(&self, cx: &App) -> bool {
        if !self.sync_track_changes_enabled() || self.auto_move_agent_edits_enabled(cx) {
            return false;
        }
        let Some(root) = self.root.as_deref() else {
            return false;
        };
        crate::history::review_mode::store::try_store(cx)
            .is_none_or(|st| !st.read(cx).ready_for_prune(root))
    }

    /// True while Overleaf Review sync with Agent hold is enabled and local
    /// `ReviewModes` has failed to load or start tracking `root`.
    pub(in crate::overleaf::bridge) fn agent_hold_tracking_failed(&self, cx: &App) -> bool {
        if !self.sync_track_changes_enabled() || self.auto_move_agent_edits_enabled(cx) {
            return false;
        }
        let Some(root) = self.root.as_deref() else {
            return false;
        };
        crate::history::review_mode::store::try_store(cx)
            .is_some_and(|st| st.read(cx).tracking_failed(root))
    }

    pub(in crate::overleaf::bridge) fn maybe_resume_held(&mut self, cx: &mut Context<Self>) {
        if !self.live_track_changes_blocked()
            && self.channel == ChannelStatus::Live
            && self.documents.has_held()
            && !self.documents.is_resuming()
        {
            self.resume_held(cx);
        }
    }

    /// True when `path` holds pending local Agent edits (or Agent edits
    /// accepted locally without promotion) and auto-move is OFF.
    pub(in crate::overleaf::bridge) fn is_agent_held(&self, path: &str, cx: &App) -> bool {
        if !self.sync_track_changes_enabled() || self.auto_move_agent_edits_enabled(cx) {
            return false;
        }
        let Some(root) = self.root.as_deref() else {
            return false;
        };
        if self.agent_hold_not_ready(cx) {
            return true;
        }
        crate::history::review_mode::store::try_store(cx).is_some_and(|st| {
            let st = st.read(cx);
            st.agent_pending_paths(root).contains(path)
                || (st.is_locally_accepted_agent(root, path) && root.join(path).is_file())
        })
    }

    /// True when Overleaf Review sync is both opted into AND currently available.
    pub fn sync_track_changes_active(&self) -> bool {
        self.sync_track_changes_enabled() && self.track_changes_availability().is_available()
    }

    /// True when local Overleaf Review sync is opted in, Overleaf's own toggle
    /// is off, and Overleaf Review sync is not currently `Available` — fail
    /// closed so live OT cannot send plain edits bypassing `meta.tc`.
    pub(in crate::overleaf::bridge) fn live_track_changes_blocked(&self) -> bool {
        self.sync_track_changes_enabled()
            && !self.review.track_changes
            && !self.sync_track_changes_active()
    }

    /// True when Agent edits should automatically move to Overleaf suggestions.
    /// Strictly per-project from `.research/overleaf.json`.
    pub fn auto_move_agent_edits_enabled(&self, _cx: &App) -> bool {
        self.any_link()
            .is_some_and(|link| link.auto_move_agent_edits)
    }

    /// Timestamp of the last capability check, if recorded.
    pub fn last_capability_check(&self) -> Option<&str> {
        self.review.capability_checked_at.as_deref().or_else(|| {
            self.any_link()
                .and_then(|link| link.track_changes_checked_at.as_deref())
        })
    }

    /// True while a manual or automatic capability check is running.
    pub fn checking_capability(&self) -> bool {
        self.review.checking_capability
    }

    /// Ensure local `ReviewModes` mirrors Overleaf Review sync active state
    /// and tracks Agent edits whenever auto-move is off.
    pub(in crate::overleaf::bridge) fn sync_agent_hold_tracking(&self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let sync_enabled = self.sync_track_changes_enabled();
        let hold = sync_enabled && !self.auto_move_agent_edits_enabled(cx);
        let owner = cx.entity_id();
        let store = if !sync_enabled && !hold {
            let Some(store) = crate::history::review_mode::store::try_store(cx) else {
                return;
            };
            store
        } else {
            crate::history::review_mode::store::store(cx)
        };
        store.update(cx, |store, cx| {
            store.set_overleaf_review_tracking(owner, &root, sync_enabled, hold, cx);
        });
    }

    /// Atomically enable Overleaf Review sync while keeping `paths` held as
    /// unpromoted local edits ("Track new edits only"), persisted across restarts.
    pub(crate) fn enable_sync_with_unpromoted(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        if self.sync_track_changes_enabled() {
            return Ok(());
        }
        let availability = self.track_changes_availability();
        if !availability.is_available() {
            return Err(availability
                .reason()
                .unwrap_or_else(|| t!("Overleaf Review sync is currently unavailable.").into()));
        }
        let Some(root) = self.root.clone() else {
            return Err(t!("Open a linked Overleaf project first.").into());
        };
        if self
            .pending_sync_write
            .as_ref()
            .is_some_and(|(pr, _, _, done)| pr == &root && done.is_none())
        {
            return Err(t!("Saving Overleaf Review setting; try again in a moment.").into());
        }
        let Some(project_id) = self.any_link().map(|l| l.project_id.clone()) else {
            return Err(t!("Open a linked Overleaf project first.").into());
        };
        let epoch = self.project_epoch;
        let prev_sync = self.review.sync_track_changes;
        let prev_unpromoted: BTreeSet<String> = self.unpromoted_paths().into_iter().collect();
        let prev_accepted_unpromoted: BTreeSet<String> =
            self.accepted_unpromoted_paths().into_iter().collect();
        self.unpromoted_write_backoff_until = None;
        self.last_unpromoted_error = None;
        self.review.sync_track_changes = true;
        if let Some(link_for) = self.link.as_mut() {
            link_for.link.sync_track_changes = true;
        }
        self.mark_unpromoted(paths, cx);
        let merged_unpromoted: BTreeSet<String> = self.unpromoted_paths().into_iter().collect();
        let merged_vec: Vec<String> = merged_unpromoted.iter().cloned().collect();
        self.pref_write_seq += 1;
        let seq = self.pref_write_seq;
        self.pending_sync_write = Some((root.clone(), seq, true, None));
        let prev_acc_set = prev_accepted_unpromoted.clone();
        self.pending_unpromoted_write =
            Some((root.clone(), seq, merged_unpromoted, prev_acc_set, None));
        if let Some(link_for) = self.link.as_mut() {
            link_for.link.unpromoted_track_changes_paths = merged_vec.clone();
        }
        // Clear pre-enable accept state BEFORE enabling `overleaf_sync_active`
        // so any local Accept made during the in-flight disk write is kept.
        if !prev_sync && let Some(store) = crate::history::review_mode::store::try_store(cx) {
            store.update(cx, |store, _| store.clear_locally_accepted(&root));
        }
        self.sync_agent_hold_tracking(cx);
        self.reconsider_live(cx);
        cx.notify();
        let write_root = root.clone();
        let project_id_bg = project_id.clone();
        let write = self.queued_pref_write(
            &root,
            move || {
                overleaf::set_sync_track_changes_with_unpromoted_for_project(
                    &write_root,
                    &project_id_bg,
                    true,
                    Some(merged_vec),
                )
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = write.await;
            this.update(cx, |this, cx| {
                let matches = this.project_epoch == epoch
                    && this
                        .pending_sync_write
                        .as_ref()
                        .is_some_and(|(pr, s, _, _)| pr == &root && *s == seq);
                if !matches {
                    return;
                }
                match result {
                    Ok(()) => {
                        if let Some(entry) = this.pending_sync_write.as_mut() {
                            entry.3 = Some(this.link_generation);
                        }
                        if let Some(entry) = this.pending_unpromoted_write.as_mut()
                            && entry.0 == root
                            && entry.1 == seq
                        {
                            entry.4 = Some(this.link_generation);
                        }
                    }
                    Err(err) => {
                        this.pending_sync_write = None;
                        this.pending_unpromoted_write = None;
                        this.review.sync_track_changes = prev_sync;
                        if let Some(link_for) = this.link.as_mut() {
                            link_for.link.sync_track_changes = prev_sync;
                            link_for.link.unpromoted_track_changes_paths =
                                prev_unpromoted.iter().cloned().collect();
                            link_for.link.accepted_unpromoted_paths =
                                prev_accepted_unpromoted.iter().cloned().collect();
                        }
                        this.documents.set_unpromoted(prev_unpromoted);
                        this.documents
                            .set_accepted_unpromoted(prev_accepted_unpromoted);
                        this.sync_agent_hold_tracking(cx);
                        this.reconsider_live(cx);
                        cx.notify();
                        crate::notices::error(t!("Overleaf Review"), err, cx);
                        this.reload_link(cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        Ok(())
    }

    /// Persist and apply the per-project Overleaf Review sync opt-in.
    /// Refuses enabling when the pre-check is not `Available`.
    pub fn set_sync_track_changes(
        &mut self,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        if enabled {
            let availability = self.track_changes_availability();
            if !availability.is_available() {
                return Err(availability.reason().unwrap_or_else(|| {
                    t!("Overleaf Review sync is currently unavailable.").into()
                }));
            }
        }
        let Some(root) = self.root.clone() else {
            return Err(t!("Open a linked Overleaf project first.").into());
        };
        let Some(expected_project_id) = self.any_link().map(|l| l.project_id.clone()) else {
            return Err(t!("Open a linked Overleaf project first.").into());
        };
        if self
            .pending_sync_write
            .as_ref()
            .is_some_and(|(pr, _, _, done)| pr == &root && done.is_none())
        {
            return Err(t!("Saving Overleaf Review setting; try again in a moment.").into());
        }
        let epoch = self.project_epoch;
        let prev_sync = self.review.sync_track_changes;
        self.pref_write_seq += 1;
        let seq = self.pref_write_seq;
        self.pending_sync_write = Some((root.clone(), seq, enabled, None));
        if enabled {
            self.unpromoted_write_backoff_until = None;
            self.last_unpromoted_error = None;
            if let Some(link_for) = self.link.as_mut() {
                link_for.link.sync_track_changes = true;
            }
            self.review.sync_track_changes = true;
            if !prev_sync && let Some(store) = crate::history::review_mode::store::try_store(cx) {
                store.update(cx, |store, _| store.clear_locally_accepted(&root));
            }
            self.sync_agent_hold_tracking(cx);
            self.reconsider_live(cx);
        }
        cx.notify();
        let write_root = root.clone();
        let write = self.queued_pref_write(
            &root,
            move || {
                overleaf::set_sync_track_changes_for_project(
                    &write_root,
                    &expected_project_id,
                    enabled,
                )
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = write.await;
            this.update(cx, |this, cx| {
                let matches = this.project_epoch == epoch
                    && this
                        .pending_sync_write
                        .as_ref()
                        .is_some_and(|(pr, s, _, _)| pr == &root && *s == seq);
                if !matches {
                    return;
                }
                match result {
                    Ok(()) => {
                        if let Some(entry) = this.pending_sync_write.as_mut() {
                            entry.3 = Some(this.link_generation);
                        }
                        if !enabled {
                            this.review.sync_track_changes = false;
                            this.unpromoted_write_backoff_until = None;
                            this.last_unpromoted_error = None;
                            this.documents.clear_unpromoted();
                            this.documents.clear_accepted_unpromoted();
                            this.pending_unpromoted_write = Some((
                                root.clone(),
                                seq,
                                BTreeSet::new(),
                                BTreeSet::new(),
                                Some(this.link_generation),
                            ));
                            if let Some(link_for) = this.link.as_mut() {
                                link_for.link.sync_track_changes = false;
                                link_for.link.unpromoted_track_changes_paths.clear();
                                link_for.link.accepted_unpromoted_paths.clear();
                            }
                            if let Some(store) = crate::history::review_mode::store::try_store(cx) {
                                store.update(cx, |store, cx| {
                                    store.clear_locally_accepted(&root);
                                    if !store.active(&root) {
                                        store.set_marked(&root, false, cx);
                                    }
                                });
                            }
                            this.documents.clear_non_uncertain_detail();
                            this.sync_agent_hold_tracking(cx);
                            this.maybe_resume_held(cx);
                            this.wake_after_agent_hold_clear(cx);
                            this.reconsider_live(cx);
                            cx.notify();
                        }
                    }
                    Err(err) => {
                        this.pending_sync_write = None;
                        if enabled {
                            this.review.sync_track_changes = prev_sync;
                            if let Some(link_for) = this.link.as_mut() {
                                link_for.link.sync_track_changes = prev_sync;
                            }
                            this.sync_agent_hold_tracking(cx);
                            this.reconsider_live(cx);
                        }
                        cx.notify();
                        crate::notices::error(t!("Overleaf Review"), err, cx);
                        this.reload_link(cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        Ok(())
    }

    pub fn has_pending_unpromoted_write(&self) -> bool {
        self.root.as_ref().is_some_and(|root| {
            self.pending_unpromoted_write
                .as_ref()
                .is_some_and(|(pr, _, _, _, done)| pr == root && done.is_none())
        })
    }

    /// Persist and apply the per-project auto-move-Agent-edits toggle.
    pub fn set_auto_move_agent_edits(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled && self.sync_track_changes_enabled() && self.has_pending_unpromoted_write() {
            crate::notices::error(
                t!("Overleaf Review"),
                t!("Saving Overleaf Review setting; try again in a moment."),
                cx,
            );
            return;
        }
        if let Some(root) = self.root.clone()
            && self
                .pending_auto_move_write
                .as_ref()
                .is_some_and(|(pr, _, _, done)| pr == &root && done.is_none())
        {
            crate::notices::error(
                t!("Overleaf Review"),
                t!("Saving Overleaf Review setting; try again in a moment."),
                cx,
            );
            return;
        }
        let prev_auto_move = self.link.as_ref().map(|l| l.link.auto_move_agent_edits);
        if !enabled && let Some(link_for) = self.link.as_mut() {
            link_for.link.auto_move_agent_edits = false;
        }
        if let Some(root) = self.root.clone()
            && let Some(expected_project_id) = self.any_link().map(|l| l.project_id.clone())
        {
            let epoch = self.project_epoch;
            self.pref_write_seq += 1;
            let seq = self.pref_write_seq;
            self.pending_auto_move_write = Some((root.clone(), seq, enabled, None));
            let write_root = root.clone();
            let write = self.queued_pref_write(
                &root,
                move || {
                    overleaf::set_auto_move_agent_edits_for_project(
                        &write_root,
                        &expected_project_id,
                        enabled,
                    )
                },
                cx,
            );
            cx.spawn(async move |this, cx| {
                let result = write.await;
                this.update(cx, |this, cx| {
                    let matches = this.project_epoch == epoch
                        && this
                            .pending_auto_move_write
                            .as_ref()
                            .is_some_and(|(pr, s, _, _)| pr == &root && *s == seq);
                    if !matches {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            if let Some(entry) = this.pending_auto_move_write.as_mut() {
                                entry.3 = Some(this.link_generation);
                            }
                            if enabled {
                                if let Some(link_for) = this.link.as_mut() {
                                    link_for.link.auto_move_agent_edits = true;
                                }
                                this.sync_agent_hold_tracking(cx);
                                this.wake_after_agent_hold_clear(cx);
                                this.reconsider_live(cx);
                                cx.notify();
                            }
                        }
                        Err(err) => {
                            this.pending_auto_move_write = None;
                            if !enabled
                                && let Some(prev) = prev_auto_move
                                && let Some(link_for) = this.link.as_mut()
                            {
                                link_for.link.auto_move_agent_edits = prev;
                            }
                            this.sync_agent_hold_tracking(cx);
                            this.reconsider_live(cx);
                            cx.notify();
                            crate::notices::error(t!("Overleaf Review"), err, cx);
                            this.reload_link(cx);
                        }
                    }
                })
                .ok();
            })
            .detach();
        } else if enabled {
            if let Some(link_for) = self.link.as_mut() {
                link_for.link.auto_move_agent_edits = true;
            }
            self.wake_after_agent_hold_clear(cx);
        }
        if !enabled {
            self.sync_agent_hold_tracking(cx);
            self.reconsider_live(cx);
        }
        cx.notify();
    }
}

mod probe;
#[cfg(test)]
mod tests;
