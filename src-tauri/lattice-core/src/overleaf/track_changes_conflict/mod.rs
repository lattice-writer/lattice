//! Conflict detection and per-hunk promotion between local Track Changes
//! (`.research/review/`) and Overleaf's live Review suggestions.
//!
//! When a user disables Overleaf Review sync to work Lattice-only, or holds
//! unreviewed Agent edits locally while Overleaf Review sync is on, turning
//! sync back on (or moving an edit to Overleaf) must never silently overwrite
//! co-author suggestions or diverged remote text. Every local hunk is
//! classified first, and only clean hunks (or explicitly resolved ones) are
//! submitted with `meta.tc`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::api::Remote;
use super::doc_push::{
    await_applied, await_applied_outcome, connect_channel, doc_hash, lands_as_sent,
    AwaitAppliedError,
};
use crate::overleaf_rt::{
    ot, OtOp, RealtimeClient, RealtimeEvent, Submission, TrackChangesCapability, TrackedChange,
};
use crate::runtime as rt;

/// Ensures the short-lived Overleaf realtime channel always shuts down,
/// preventing leaked WebSockets and background heartbeat tasks on early `?` returns.
pub(super) struct ChannelGuard(RealtimeClient);

impl std::ops::Deref for ChannelGuard {
    type Target = RealtimeClient;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for ChannelGuard {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// One local tracked-change hunk, using UTF-8 byte offsets in local texts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalHunkInput {
    pub base_from: usize,
    pub base_to: usize,
    pub from: usize,
    pub to: usize,
    pub removed: String,
    pub added: String,
}

/// How a single local hunk relates to Overleaf's current text and open suggestions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum HunkSyncStatus {
    /// Overleaf still holds `removed` at the mapped offset with no overlapping suggestion.
    CleanToSend { remote_pos_utf16: usize },
    /// Overleaf already holds `added` as ordinary text with no overlapping suggestion.
    AlreadySyncedPlain { remote_pos_utf16: usize },
    /// The hunk touches or overlaps one or more open Overleaf suggestions.
    OverlapsCoauthorSuggestion {
        remote_pos_utf16: usize,
        remote_slice: String,
        suggestions: Vec<TrackedChange>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adjacent_remote_replace: bool,
    },
    /// Overleaf text differs from both `removed` and `added` at the mapped offset.
    DivergedFromRemote {
        remote_pos_utf16: usize,
        remote_slice: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        adjacent_remote_replace: bool,
    },
}

impl HunkSyncStatus {
    fn remote_pos(&self) -> usize {
        match self {
            Self::CleanToSend { remote_pos_utf16 }
            | Self::AlreadySyncedPlain { remote_pos_utf16 }
            | Self::OverlapsCoauthorSuggestion { remote_pos_utf16, .. }
            | Self::DivergedFromRemote { remote_pos_utf16, .. } => *remote_pos_utf16,
        }
    }

    fn remote_span_end(&self, fallback: usize) -> usize {
        match self {
            Self::OverlapsCoauthorSuggestion { remote_pos_utf16, remote_slice, .. }
            | Self::DivergedFromRemote { remote_pos_utf16, remote_slice, .. } => {
                remote_pos_utf16.saturating_add(utf16_len(remote_slice))
            }
            Self::CleanToSend { remote_pos_utf16 }
            | Self::AlreadySyncedPlain { remote_pos_utf16 } => (*remote_pos_utf16).max(fallback),
        }
    }
}

/// Classification for one hunk by index in the caller's input list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HunkConflictReport {
    pub index: usize,
    pub status: HunkSyncStatus,
}

/// How the writer chose to resolve conflicts when moving local hunks to Overleaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictResolution {
    /// Submit the local edit as an Overleaf suggestion (reverting already-plain
    /// text first if needed).
    KeepMineAsSuggestion,
    /// Keep Overleaf's text/suggestions untouched and align the local hunk to match.
    KeepTheirs,
    /// Keep Overleaf's text/suggestions and append the local addition as a suggestion.
    KeepBoth,
    /// Leave Overleaf untouched and accept the local hunk as plain baseline.
    AcceptLocalOnly,
}

/// Exact OT plan for promoting one hunk to Overleaf.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PromotePlan {
    /// Sent untracked first when converting `AlreadySyncedPlain` text back into a suggestion.
    pub revert_plain_ops: Vec<OtOp>,
    /// Sent with `meta.tc` so Overleaf records the change as a suggestion.
    pub tracked_ops: Vec<OtOp>,
    /// If set, the local buffer should take this replacement (`KeepTheirs` / `KeepBoth`).
    pub local_result_text: Option<String>,
    /// Whether the caller should advance the local Track Changes base for this hunk.
    pub accept_local_hunk: bool,
}

/// Result of attempting to promote hunks for a file via the Overleaf channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PromoteOutcome {
    Promoted {
        sent_count: usize,
        reverted_plain_count: usize,
        accepted_indices: Vec<usize>,
        #[serde(default)]
        updated_local_text: Option<String>,
        /// Exact replacement text per accepted hunk index in `local_base`,
        /// keeping subset promotions exact across `KeepTheirs` / `KeepBoth`.
        #[serde(default)]
        accepted_base_replacements: Vec<(usize, String)>,
    },
    Conflicts {
        doc_id: String,
        remote_text: String,
        reports: Vec<HunkConflictReport>,
    },
}

pub(super) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(super) fn utf16_slice(units: &[u16], start: usize, end: usize) -> String {
    let s = start.min(units.len());
    let e = end.min(units.len()).max(s);
    String::from_utf16_lossy(&units[s..e])
}

pub(super) fn normalize_doc_path(path: &str) -> String {
    path.replace('\\', "/")
}

pub(super) fn validate_hunks(
    local_base: &str, local_current: &str, hunks: &[LocalHunkInput],
) -> Result<(), String> {
    let mut base_spans: Vec<(usize, usize, usize)> = Vec::with_capacity(hunks.len());
    let mut cur_spans: Vec<(usize, usize, usize)> = Vec::with_capacity(hunks.len());
    for (idx, hunk) in hunks.iter().enumerate() {
        if hunk.base_from > hunk.base_to
            || hunk.base_to > local_base.len()
            || !local_base.is_char_boundary(hunk.base_from)
            || !local_base.is_char_boundary(hunk.base_to)
        {
            return Err(format!("Invalid base byte range for hunk {idx}."));
        }
        if hunk.from > hunk.to
            || hunk.to > local_current.len()
            || !local_current.is_char_boundary(hunk.from)
            || !local_current.is_char_boundary(hunk.to)
        {
            return Err(format!("Invalid current byte range for hunk {idx}."));
        }
        if &local_base[hunk.base_from..hunk.base_to] != hunk.removed.as_str() {
            return Err(format!("Local base text no longer matches removed slice for hunk {idx}."));
        }
        if &local_current[hunk.from..hunk.to] != hunk.added.as_str() {
            return Err(format!("Local text no longer matches added slice for hunk {idx}."));
        }
        base_spans.push((hunk.base_from, hunk.base_to, idx));
        cur_spans.push((hunk.from, hunk.to, idx));
    }
    let check_disjoint = |spans: &mut [(usize, usize, usize)], label: &str| -> Result<(), String> {
        spans.sort_by_key(|&(s, e, i)| (s, e, i));
        for pair in spans.windows(2) {
            let (s1, e1, _) = pair[0];
            let (s2, e2, _) = pair[1];
            let overlaps = if s1 == e1 && s2 == e2 {
                false
            } else if s1 == e1 {
                s2 < s1 && s1 < e2
            } else if s2 == e2 {
                s1 < s2 && s2 < e1
            } else {
                s2 < e1
            };
            if overlaps {
                return Err(format!(
                    "Two selected edits have overlapping {label} ranges. Resolve them one at a time."
                ));
            }
        }
        Ok(())
    };
    check_disjoint(&mut base_spans, "base")?;
    check_disjoint(&mut cur_spans, "current")?;
    Ok(())
}

mod analyze;
mod promote;

pub use analyze::analyze_hunks_against_remote;
pub use promote::{
    build_promote_ops, check_file_review_conflicts, compute_local_text_after_resolution,
    overleaf_older_text_from_changes, promote_file_hunks,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_promote;
