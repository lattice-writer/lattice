//! Review on a linked Overleaf project: its comment threads and its
//! suggestions ("tracked changes"), the Tauri app's `use-overleaf-comments.ts`,
//! `use-overleaf-track-changes.ts` and `use-open-doc-review.ts`.
//!
//! The conversation lives behind REST (`lattice_core::overleaf::threads`, and
//! where each thread is anchored, `comment_anchors`), re-read whole whenever
//! the channel says a thread changed: Overleaf spreads thread state over six
//! socket events, and rebuilding it from them is how a panel drifts from the
//! browser. The live document's own comments and suggestions come with its
//! join and ride along on every operation that moves its text
//! (`lattice_core::overleaf_rt::tracked`), ours and everyone else's; what an
//! edit sent as a suggestion makes of them is worked out here, provisionally,
//! and replaced by Overleaf's own ranges once the document is quiet.
//!
//! Whether typing goes out as suggestions is Overleaf's setting, followed
//! here, never set: the project's track-changes state for this account, or
//! always for an account that may only review.

use lattice_editor::write::ReadOnly;
use std::collections::HashMap;
use std::time::Duration;

use lattice_core::overleaf::{OverleafCommentAnchor, OverleafThread};
use lattice_core::overleaf_rt::{
    CommentRange, OtOp, Permission, Suggester, TrackChangesCapability, TrackedChange, tracked,
};

use super::*;

mod actions;
mod capability;
pub use actions::PromoteLocalHunksRequest;
pub use capability::OverleafTrackChangesAvailability;

/// Threads are re-read this long after the last event that changed one.
const REREAD_AFTER: Duration = Duration::from_millis(400);
/// Provisional suggestions are swapped for Overleaf's once the document has
/// been quiet this long.
const SUGGESTIONS_REFRESH: Duration = Duration::from_millis(400);

/// An Accept or Reject clicked while a suggestion still had a `provisional:` id;
/// resolved and executed automatically as soon as Overleaf returns real ids.
#[derive(Clone, Debug)]
struct PendingDecision {
    path: String,
    doc_id: String,
    snapshots: Vec<TrackedChange>,
    accept: bool,
}

/// The live document's comments and suggestions, in UTF-16 units of its
/// text as it reads here.
#[derive(Clone, Debug, Default)]
pub struct DocReview {
    pub comments: Vec<CommentRange>,
    pub changes: Vec<TrackedChange>,
    /// Threads our own edits detached since the document was joined.
    detached: Vec<Detached>,
}

/// A thread whose whole passage an edit of ours deleted, which Overleaf
/// keeps detached (an empty quote). Overleaf's editor re-attaches such a
/// thread when Undo or a paste brings the passage back
/// (`track-detached-comments.ts`); so does this, more strictly: only the
/// exact text, back where it was, while the document stays joined, and once
/// per detach.
#[derive(Clone, Debug)]
struct Detached {
    thread_id: String,
    /// Where the passage was, carried across every edit since.
    position: i64,
    /// The passage, exactly as the thread quoted it.
    text: String,
    /// It is back: re-attach once nothing of ours is in flight.
    restored: bool,
}

#[derive(Default)]
pub(super) struct ReviewState {
    threads: Vec<OverleafThread>,
    anchors: Vec<OverleafCommentAnchor>,
    /// Threads have been read at least once for this project.
    loaded: bool,
    error: Option<SharedString>,
    read_generation: u64,
    reading: Option<Task<()>>,
    /// Joined documents' review, by document id.
    docs: HashMap<String, DocReview>,
    /// Overleaf's track-changes setting for this account.
    track_changes: bool,
    /// Per-project opt-in synced from `.research/overleaf.json`.
    pub(super) sync_track_changes: bool,
    /// Whether the connected project supports Track Changes.
    pub(super) capability: TrackChangesCapability,
    pub(super) capability_checked_at: Option<String>,
    pub(super) last_probe_attempt: Option<std::time::Instant>,
    capability_generation: u64,
    checking_capability: bool,
    capability_task: Option<Task<()>>,
    capability_retry_task: Option<Task<()>>,
    /// Accept/Reject clicks waiting for provisional ids to resolve.
    pending_decisions: Vec<PendingDecision>,
    /// Which document's pending decision currently owns `busy`, if any.
    pending_decision_busy_doc: Option<String>,
    permission: Option<Permission>,
    user_id: Option<String>,
    /// Suggestion authors' names, by Overleaf user id.
    authors: HashMap<String, String>,
    /// What an action is waiting on: a change id, a thread id, or "all".
    busy: Option<String>,
    /// Monotonic token identifying the current owner of `busy`.
    busy_token: u64,
    /// Per-document suggestion refresh tasks so switching tabs never cancels
    /// another document's pending-decision resolution.
    refresh: HashMap<String, Task<()>>,
    /// Per-document retry counts preserved across task replacements while a
    /// pending decision waits for server IDs.
    refresh_attempts: HashMap<String, usize>,
}

impl ReviewState {
    pub(super) fn clear_pending_decisions(&mut self) {
        if !self.pending_decisions.is_empty() {
            self.pending_decisions.clear();
        }
        if self.pending_decision_busy_doc.take().is_some() {
            self.busy = None;
        }
    }
}

impl OverleafBridge {
    /// Every comment thread in the project, newest conversation first.
    pub fn threads(&self) -> &[OverleafThread] {
        &self.review.threads
    }

    /// Threads are still being read for the first time.
    pub fn comments_loading(&self) -> bool {
        !self.review.loaded && self.review.reading.is_some()
    }

    /// The last review action's or read's failure, worded for the writer.
    pub fn review_error(&self) -> Option<&SharedString> {
        self.review.error.as_ref()
    }

    pub fn review_busy(&self) -> Option<&str> {
        self.review.busy.as_deref()
    }

    /// A suggestion author's name, when Overleaf has told us.
    pub fn author_name(&self, user_id: Option<&str>) -> Option<&str> {
        self.review.authors.get(user_id?).map(String::as_str)
    }

    /// Where thread `thread_id` is anchored: its file (none when Overleaf
    /// names a document this project does not know), UTF-16 position and
    /// quote; the live document's own ranges are the newest. The quote is
    /// empty when its passage was deleted (the thread is detached, and still
    /// acted on in its document); None when Overleaf has no anchor for it.
    pub fn thread_anchor(&self, thread_id: &str) -> Option<(Option<String>, i64, String)> {
        let live = self.review.docs.iter().find_map(|(doc_id, review)| {
            let range = review
                .comments
                .iter()
                .find(|comment| comment.thread_id == thread_id)?;
            Some((doc_id.clone(), range.position, range.quote.clone()))
        });
        let (doc_id, position, quote) = live.or_else(|| {
            let anchor = self
                .review
                .anchors
                .iter()
                .find(|anchor| anchor.thread_id == thread_id)?;
            Some((anchor.doc_id.clone(), anchor.position, anchor.quote.clone()))
        })?;
        Some((self.path_of_doc(&doc_id), position, quote))
    }

    /// The hue of a suggestion author named `name`, from the joined
    /// documents' suggestions.
    pub fn suggestion_hue_of(&self, name: &str) -> Option<u32> {
        self.review
            .docs
            .values()
            .flat_map(|review| &review.changes)
            .find(|change| self.author_name(change.user_id.as_deref()) == Some(name))
            .map(|change| change.hue)
    }

    /// The live document's comments and suggestions, if it is `path`.
    pub fn live_review(&self, path: &str) -> Option<&DocReview> {
        let doc_id = self.doc_of_path(path)?;
        (self.live_file() == Some(path))
            .then(|| self.review.docs.get(&doc_id))
            .flatten()
    }

    /// The comment threads anchored in `path`: the live document's own
    /// ranges when it is live, REST's anchors otherwise, each with its
    /// thread, unresolved ones only. A detached thread (its passage deleted,
    /// so its quote is empty) is anchored nowhere and gets no mark, as in
    /// Overleaf's editor.
    pub fn comments_in(&self, path: &str) -> Vec<(CommentRange, &OverleafThread)> {
        let thread = |id: &str| {
            self.review
                .threads
                .iter()
                .find(|thread| thread.id == id && !thread.resolved)
        };
        if let Some(review) = self.live_review(path) {
            return review
                .comments
                .iter()
                .filter(|range| !range.quote.is_empty())
                .filter_map(|range| Some((range.clone(), thread(&range.thread_id)?)))
                .collect();
        }
        let Some(doc_id) = self.doc_of_path(path) else {
            return Vec::new();
        };
        self.review
            .anchors
            .iter()
            .filter(|anchor| anchor.doc_id == doc_id && !anchor.quote.is_empty())
            .filter_map(|anchor| {
                let range = CommentRange {
                    thread_id: anchor.thread_id.clone(),
                    position: anchor.position,
                    quote: anchor.quote.clone(),
                };
                Some((range, thread(&anchor.thread_id)?))
            })
            .collect()
    }

    /// The channel joined the project: what this account may do, and
    /// whether it suggests; then the threads.
    pub(super) fn review_joined_project(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let project = client.project();
        self.review.permission = Some(project.permission);
        self.review.track_changes = project.track_changes;
        let capability = project.track_changes_capability;
        if capability != TrackChangesCapability::Unknown {
            self.review.capability = capability;
            self.review.capability_checked_at =
                Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
            self.review.last_probe_attempt = None;
        } else if project.track_changes {
            self.review.capability = TrackChangesCapability::Supported;
            self.review.last_probe_attempt = None;
        }
        let still_unknown = self.review.capability == TrackChangesCapability::Unknown;
        self.review.sync_track_changes =
            self.any_link().is_some_and(|link| link.sync_track_changes);
        self.review.user_id = project.user_id.clone();
        if still_unknown {
            self.maybe_refresh_stale_capability(cx);
        }
        self.reread_threads(Duration::ZERO, cx);
        self.read_authors(cx);
    }
}

mod events;
mod permissions;
#[cfg(test)]
mod tests;
