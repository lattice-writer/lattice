//! The open document edited live with Overleaf: the Tauri app's
//! `use-overleaf-realtime.ts`, on lattice-core's OT engine
//! (`overleaf_rt::ot`).
//!
//! In live mode, with the channel up, the document in the editor the writer
//! works in is joined: typing goes out as operations a quarter of a second
//! after the first unsent keystroke (one in flight at a time, the rest
//! queued behind it), and a co-author's operations come into the buffer as
//! they land, out of its undo history. Only that document is live; another
//! one is left once everything typed in it has been answered, waiting at
//! most 15 s, and its still-open editor keeps taking co-authors' operations
//! meanwhile, so going back to it carries on where it was.
//!
//! Joining reconciles the buffer with Overleaf's text through the copy the
//! last sync agreed on (`agreed_text`): equal to Overleaf's, the buffer's
//! difference is typing to send; equal to the buffer's, Overleaf's text is
//! taken; anything else is two sides that moved, which regular sync merges,
//! so the document is not joined. Leaving a document everything reached
//! records Overleaf's text as the sync's agreed copy
//! (`checkpoint_realtime_text`) once the file on disk holds it, so the next
//! sync has nothing to merge; a sync running then is waited out first, as
//! both write the sync's state. A buffer with conflict markers is never
//! joined, nor its typing sent: regular sync keeps them on this Mac.
//!
//! The regular sync leaves the live document to the channel (`live_paths`).
//! A document with work unanswered when the channel drops is held for the
//! reconnect (`resume`). So is one whose send's outcome is unknown with the
//! channel still up (`markOutcomeUnknown`): the operation may have landed,
//! so regular sync must not touch the file; it is joined again from its
//! version at once, and Overleaf's replay says whether the edit is there.
//! Until a replay proves it the file stays paused, and the writer is told
//! why. Anything else that cannot be proven (an operation that does not
//! fit, an update Overleaf refuses) drops the document back to regular
//! sync, which reconciles it.

use std::time::Duration;

use gpui::{Entity, WeakEntity};
use lattice_core::overleaf_rt::{
    Submission,
    ot::{OtDesync, OtDocument, OtSend},
};

use super::*;
use crate::{editor_panel::EditorPanel, history::conflicts::has_conflict_markers};

mod checkpoints;
mod joining;
mod leave;
mod resume;
mod reviewing;
mod switching;
mod uncertain;
mod unpromoted;

/// Typing goes out this long after the first unsent keystroke.
const SEND_AFTER: Duration = Duration::from_millis(250);
/// A document left with work in flight is waited on this long.
const DRAIN: Duration = Duration::from_secs(15);
/// Overleaf's hash rides on an update at most this often.
const HASH_EVERY: Duration = Duration::from_secs(5);

struct LiveDoc {
    path: String,
    doc_id: String,
    editor: WeakEntity<EditorPanel>,
    ot: OtDocument,
    /// The coalescing timer, while typing waits to go out.
    send: Option<Task<()>>,
    /// Left, waiting for the work in flight to be answered.
    draining: Option<Task<()>>,
    /// When an update last carried Overleaf's hash.
    hashed_at: Option<std::time::Instant>,
}

/// Where a file stands with Overleaf, for the status bar's save slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverleafSaveState {
    /// Live, and Overleaf has every edit.
    Live,
    /// Live, with an edit Overleaf has not acknowledged yet.
    Sending,
    /// A sync is running.
    Syncing,
    /// The live channel dropped: edits wait on this Mac.
    Offline,
    /// Edits go when the writer (or live mode's poll) syncs.
    Manual,
    /// The link is paused.
    Paused,
}

#[derive(Default)]
pub(super) struct DocumentsState {
    live: Option<LiveDoc>,
    /// Draining documents left behind by a switch: by id.
    leaving: Vec<LiveDoc>,
    /// The editor the writer works in, live or not, and its file.
    shown: Option<WeakEntity<EditorPanel>>,
    shown_path: Option<String>,
    joining: Option<joining::Joining>,
    join_generation: u64,
    /// Updates for a document being joined or resumed, for the replay.
    early: Vec<RealtimeEvent>,
    /// Agreed copies to record once the running sync is over, by root.
    checkpoints: switching::Checkpoints,
    /// Saves still to land before their agreed copy is recorded.
    checkpoint_saves: usize,
    /// The window is leaving its project: nothing is joined meanwhile.
    switching: bool,
    /// The U+FFFD notice was shown this session.
    replaced_told: bool,
    /// Paths handed back to regular sync: not joined again until a sync
    /// has reconciled them. A buffer with conflict markers is not joined
    /// either, until they are resolved.
    suspended: BTreeSet<String>,
    /// Paths currently being promoted to Overleaf suggestions via a separate
    /// client; never cleared by `after_sync_documents`.
    promoting: BTreeSet<String>,
    /// Paths the writer chose to keep local ("Track new edits only") when
    /// enabling Overleaf Review sync; held out of live OT & REST sync until
    /// their local hunks are cleared or promoted.
    unpromoted: BTreeSet<String>,
    /// Subset of `unpromoted` whose local changes were accepted in Lattice
    /// without being promoted to Overleaf.
    accepted_unpromoted: BTreeSet<String>,
    /// Documents with work unanswered when the channel dropped, kept for
    /// the reconnect to carry on with.
    held: Vec<LiveDoc>,
    /// Joining the held documents again from their versions.
    resuming: Option<Task<()>>,
    /// Held documents whose last send's outcome is unknown: kept out of
    /// regular sync until a replay proves it, by id.
    uncertain: BTreeSet<String>,
    /// Why the shown document is paused, for the toolbar's tooltip.
    detail: Option<(String, SharedString)>,
}

impl DocumentsState {
    pub(super) fn clear_suspended(&mut self, path: &str) {
        self.suspended.remove(path);
    }

    pub(super) fn clear_promoting(&mut self) {
        self.promoting.clear();
    }

    pub(super) fn clear_unpromoted(&mut self) {
        self.unpromoted.clear();
    }

    pub(super) fn set_unpromoted(&mut self, paths: BTreeSet<String>) {
        self.unpromoted = paths;
    }

    pub(super) fn clear_accepted_unpromoted(&mut self) {
        self.accepted_unpromoted.clear();
    }

    pub(super) fn set_accepted_unpromoted(&mut self, paths: BTreeSet<String>) {
        self.accepted_unpromoted = paths;
    }

    pub(super) fn is_suspended(&self, path: &str) -> bool {
        self.suspended.contains(path)
    }

    pub(super) fn is_held(&self, path: &str) -> bool {
        self.held.iter().any(|doc| doc.path == path)
    }

    pub(super) fn has_held(&self) -> bool {
        !self.held.is_empty()
    }

    pub(super) fn is_resuming(&self) -> bool {
        self.resuming.is_some()
    }

    pub(super) fn is_promoting(&self, path: &str) -> bool {
        self.promoting.contains(path)
    }

    pub(super) fn clear_non_uncertain_detail(&mut self) {
        let held = &self.held;
        let uncertain = &self.uncertain;
        self.detail.take_if(|(path, _)| {
            !held
                .iter()
                .any(|doc| &doc.path == path && uncertain.contains(&doc.doc_id))
        });
    }

    pub(super) fn shown_has_conflict_markers(&self, path: &str, cx: &App) -> bool {
        let Some(editor) = self.shown.as_ref().and_then(WeakEntity::upgrade) else {
            return false;
        };
        let panel = editor.read(cx);
        panel.relative() == path && has_conflict_markers(&panel.overleaf_text(cx))
    }

    /// Drop every live, joining, held, and queued document/checkpoint state
    /// before leaving a channel during a direct relink to another project.
    pub(super) fn discard_for_relink(&mut self) {
        self.live = None;
        self.joining = None;
        self.leaving.clear();
        self.held.clear();
        self.resuming = None;
        self.early.clear();
        self.uncertain.clear();
        self.detail = None;
        self.checkpoints.clear();
        self.suspended.clear();
        self.promoting.clear();
        self.unpromoted.clear();
        self.accepted_unpromoted.clear();
    }
}

impl OverleafBridge {
    /// The project-relative path of the document edited live, if any.
    pub fn live_file(&self) -> Option<&str> {
        self.documents.live.as_ref().map(|doc| doc.path.as_str())
    }

    /// The live document's text, as live editing has it, if it is `path`.
    pub fn live_text(&self, path: &str) -> Option<&str> {
        let doc = self.documents.live.as_ref()?;
        (doc.path == path).then(|| doc.ot.text())
    }

    /// Typing in the live document has not all reached Overleaf.
    pub fn live_sending(&self) -> bool {
        self.documents
            .live
            .as_ref()
            .is_some_and(|doc| doc.send.is_some() || !doc.ot.settled())
    }

    /// Some document's last send has no proven outcome, so regular sync is
    /// paused on it (`uncertain`), for a scenario that checks a drop was
    /// taken as one.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn unconfirmed(&self) -> bool {
        !self.documents.uncertain.is_empty()
    }

    /// `path` is live with typing still coalescing: its buffer is ahead of
    /// the positions review has for it until the typing is handed over.
    pub fn typing_unsent(&self, path: &str) -> bool {
        self.documents
            .live
            .as_ref()
            .is_some_and(|doc| doc.path == path && doc.send.is_some())
    }

    /// The editor the writer works in, live or not.
    pub(super) fn shown_editor(&self) -> Option<Entity<EditorPanel>> {
        self.documents.shown.as_ref()?.upgrade()
    }

    /// Where `path` stands with Overleaf, as the status bar's save slot
    /// words it (`overleafSaveState`); none when the project is not linked.
    pub fn save_state(&self, path: &str) -> Option<OverleafSaveState> {
        let link = self.link.as_ref()?;
        Some(if link.link.paused {
            OverleafSaveState::Paused
        } else if self.syncing {
            OverleafSaveState::Syncing
        } else if self.mode != OverleafSyncMode::Live {
            OverleafSaveState::Manual
        } else if self.channel == ChannelStatus::Live && self.live_file() == Some(path) {
            if self.live_sending() {
                OverleafSaveState::Sending
            } else {
                OverleafSaveState::Live
            }
        } else if self.channel == ChannelStatus::Error
            || (self.channel == ChannelStatus::Connecting && self.channel_detail.is_some())
        {
            // Reconnecting after a drop, or given up on: edits wait here.
            OverleafSaveState::Offline
        } else {
            OverleafSaveState::Manual
        })
    }

    /// The paths the channel carries, which regular sync leaves alone.
    pub(super) fn live_paths(&self) -> BTreeSet<String> {
        self.documents
            .live
            .iter()
            .chain(&self.documents.leaving)
            .chain(&self.documents.held)
            .map(|doc| doc.path.clone())
            .collect()
    }

    /// The writer works in `editor` now (or in none).
    pub fn editor_shown(&mut self, editor: Option<&Entity<EditorPanel>>, cx: &mut Context<Self>) {
        let shown = editor.map(Entity::downgrade);
        if self.documents.shown == shown {
            return;
        }
        self.documents.shown = shown;
        self.documents.shown_path = editor.map(|editor| editor.read(cx).relative().to_string());
        let editing = self
            .documents
            .shown_path
            .clone()
            .filter(|path| live::is_whole_file(path))
            .into_iter()
            .collect();
        self.whole_files_shown(editing, cx);
        self.reconsider_live(cx);
        // The toolbar's explanation and the menu bar follow the shown file.
        cx.notify();
    }

    /// The shown editor holds a file the channel cannot carry: one Overleaf
    /// keeps whole (no document id), or a board, sheet or deck.
    pub(super) fn shown_not_live(&self) -> bool {
        let Some(path) = self.documents.shown_path.as_deref() else {
            return false;
        };
        live::is_whole_file(path) || self.doc_of_path(path).is_none()
    }

    /// Why the shown document is paused, while it is.
    pub(super) fn documents_detail(&self) -> Option<SharedString> {
        let (path, detail) = self.documents.detail.as_ref()?;
        (self.documents.shown_path.as_deref() == Some(path.as_str())).then(|| detail.clone())
    }

    /// Join the shown editor's document when live editing is on, after
    /// leaving any other.
    pub(super) fn reconsider_live(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted_live(cx);
        if wanted.as_ref().map(|(editor, _, _)| editor) == self.live_editor() {
            return;
        }
        // A join still out is left once Overleaf answers it.
        if let Some(joining) = self.documents.joining.take() {
            self.take_early(&joining.doc_id);
        }
        if let Some(doc) = self.documents.live.take() {
            self.leave(doc, cx);
        }
        if let Some((editor, path, doc_id)) = wanted {
            // Back to a document still draining: it carries on, room and all,
            // in its own editor or in a reopened tab holding its text. Any
            // other is joined once the drain is over (`finish_leaving`).
            let draining = self
                .documents
                .leaving
                .iter()
                .position(|doc| doc.doc_id == doc_id);
            let revive = draining.filter(|&at| {
                let doc = &self.documents.leaving[at];
                doc.editor == editor
                    || (doc.editor.upgrade().is_none()
                        && editor
                            .upgrade()
                            .is_some_and(|panel| panel.read(cx).overleaf_text(cx) == doc.ot.text()))
            });
            match (draining, revive) {
                (_, Some(at)) => {
                    let mut doc = self.documents.leaving.remove(at);
                    doc.draining = None;
                    doc.editor = editor.clone();
                    let typed = editor
                        .upgrade()
                        .is_some_and(|panel| panel.read(cx).overleaf_text(cx) != doc.ot.text());
                    self.documents.live = Some(doc);
                    if typed {
                        self.flush_typing(cx);
                    }
                }
                (Some(_), None) => {}
                (None, _) => self.join(editor, path, doc_id, cx),
            }
        }
        cx.notify();
    }

    /// The editor, path and document id to be live now, if any.
    /// The editor of the document live, or being joined.
    fn live_editor(&self) -> Option<&WeakEntity<EditorPanel>> {
        let live = self.documents.live.as_ref().map(|doc| &doc.editor);
        live.or(self
            .documents
            .joining
            .as_ref()
            .map(|joining| &joining.editor))
    }

    fn wanted_live(&self, cx: &App) -> Option<(WeakEntity<EditorPanel>, String, String)> {
        if self.staged
            || self.documents.switching
            || self.mode != OverleafSyncMode::Live
            || self.channel != ChannelStatus::Live
            || self.client.is_none()
            || self.link().is_none()
        {
            return None;
        }
        let weak = self.documents.shown.clone()?;
        // A running sync may be reconciling this file: a fresh join waits
        // (`after_sync_documents` asks again); one live or joining stays.
        if self.syncing && self.live_editor() != Some(&weak) {
            return None;
        }
        let editor = weak.upgrade()?;
        let path = editor.read(cx).relative().to_string();
        let held = self.documents.held.iter().any(|doc| doc.path == path);
        if held
            || self.documents.suspended.contains(&path)
            || self.documents.promoting.contains(&path)
        {
            return None;
        }
        // Fail closed when Overleaf Review sync is opted in but capability is
        // still unconfirmed or unsupported, so live OT never uploads plain text.
        if self.live_track_changes_blocked() {
            return None;
        }
        // Hold files with pending Agent edits or kept unpromoted local edits
        // out of live editing even across reconnects.
        if self.is_agent_held(&path, cx) || self.is_unpromoted(&path) {
            return None;
        }
        // Left out of sync by the writer's `.overleafignore`: its edits
        // stay here, the live channel's included.
        if self.ignore.is_ignored(&path) {
            return None;
        }
        // Never publish conflict markers: regular sync keeps them here.
        if has_conflict_markers(&editor.read(cx).overleaf_text(cx)) {
            return None;
        }
        let doc_id = self.doc_of_path(&path)?;
        Some((weak, path, doc_id))
    }

    /// The writer typed in `editor`.
    pub fn editor_typed(&mut self, editor: &Entity<EditorPanel>, cx: &mut Context<Self>) {
        let Some(doc) = self.documents.live.as_mut() else {
            return;
        };
        if doc.editor != editor.downgrade() || doc.send.is_some() {
            return;
        }
        // From the first unsent keystroke, never pushed back.
        doc.send = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEND_AFTER).await;
            this.update(cx, |this, cx| this.flush_typing(cx)).ok();
        }));
        cx.notify();
    }

    /// Hand the live document's unsent typing to the OT state, sending it
    /// when nothing is in flight.
    fn flush_typing(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.documents.live.as_mut() else {
            return;
        };
        doc.send = None;
        let path = doc.path.clone();
        // Never flush Agent edits, unpromoted local edits, or plain edits
        // while Overleaf Review sync is opted in but unavailable.
        if self.is_agent_held(&path, cx)
            || self.is_unpromoted(&path)
            || self.live_track_changes_blocked()
        {
            if let Some(doc) = self.documents.live.take() {
                self.leave(doc, cx);
            }
            cx.notify();
            return;
        }
        let Some(doc) = self.documents.live.as_mut() else {
            return;
        };
        let Some(panel) = doc.editor.upgrade() else {
            return;
        };
        let buffer = panel.read(cx).overleaf_text(cx);
        if has_conflict_markers(&buffer) {
            let doc_id = doc.doc_id.clone();
            self.drop_live(&doc_id, None, cx);
            return;
        }
        let typed = doc.ot.local(&buffer);
        if typed.replaced {
            let stored = doc.ot.text().to_string();
            panel.update(cx, |panel, cx| panel.take_overleaf_text(&stored, false, cx));
            if !self.documents.replaced_told {
                self.documents.replaced_told = true;
                notices::show(
                    Notice::new(
                        ToastLevel::Info,
                        t!(
                            "Overleaf can't store emoji and some other special characters, so they were replaced with � — the same thing everyone else in the project sees."
                        ),
                    ),
                    cx,
                );
            }
        }
        let id = doc.doc_id.clone();
        self.review_moved(&id, &typed.ops, true, None, cx);
        if let Some(send) = typed.send {
            self.send_ops(&id, send, Vec::new(), cx);
        }
        cx.notify();
    }

    /// Send `doc_id`'s operation.
    fn send_ops(
        &mut self,
        doc_id: &str,
        send: OtSend,
        dup_if_source: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        if let Some(path) = self.doc_mut(doc_id).map(|doc| doc.path.clone())
            && (self.is_unpromoted(&path) || self.is_agent_held(&path, cx))
        {
            if let Some(doc) = self.documents.live.take_if(|doc| doc.doc_id == doc_id) {
                let _ = doc;
            }
            if let Some(at) = self
                .documents
                .leaving
                .iter()
                .position(|doc| doc.doc_id == doc_id)
            {
                self.documents.leaving.remove(at);
            }
            self.release_doc(doc_id);
            cx.notify();
            return;
        }
        if self.live_track_changes_blocked() {
            if let Some(path) = self.doc_mut(doc_id).map(|doc| doc.path.clone()) {
                let reason = self
                    .track_changes_availability()
                    .reason()
                    .unwrap_or_else(|| t!("Overleaf Review sync is currently unavailable.").into());
                self.documents.detail = Some((path, reason));
            }
            if let Some(doc) = self.documents.live.take_if(|doc| doc.doc_id == doc_id) {
                let _ = doc;
            }
            if let Some(at) = self
                .documents
                .leaving
                .iter()
                .position(|doc| doc.doc_id == doc_id)
            {
                self.documents.leaving.remove(at);
            }
            self.release_doc(doc_id);
            cx.notify();
            return;
        }
        // Overleaf's setting, followed: typing goes out as suggestions.
        let tracked = self.tracking();
        let permission = client.project().permission;
        if !(if tracked {
            permission.can_suggest()
        } else {
            permission.can_write()
        }) {
            // Refused before it went out: nothing landed, so regular sync
            // reconciles the file.
            return self.drop_live(doc_id, None, cx);
        }
        let Some(doc) = self.doc_mut(doc_id) else {
            return;
        };
        doc.ot.note_submitted(Some(&client.public_id()));
        // The hash describes the text once this update lands as sent, so it
        // rides only on one with nothing queued behind it, now and then.
        let due = doc.hashed_at.is_none_or(|at| at.elapsed() >= HASH_EVERY);
        let hash = doc
            .ot
            .sent_text()
            .filter(|_| due)
            .map(lattice_core::overleaf_rt::ot::doc_hash);
        if hash.is_some() {
            doc.hashed_at = Some(std::time::Instant::now());
        }
        let doc_id = doc.doc_id.clone();
        let asked = client.clone();
        let sending = lattice_core::runtime::spawn(async move {
            let submission = Submission {
                dup_if_source: &dup_if_source,
                hash: hash.as_deref(),
            };
            asked
                .send_ops(&doc_id, send.version, send.ops, tracked, submission)
                .await
        });
        let doc_id = doc.doc_id.clone();
        cx.spawn(async move |this, cx| {
            let failure = match sending.await {
                Ok(Ok(())) => return,
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            // The connection closed under it: the drop it reports next
            // holds the document for the reconnect, as unanswered work.
            if client.current_entities().is_some() {
                // A failed answer is not a rejection: the server may have
                // applied the operation before the answer was lost.
                this.update(cx, |this, cx| this.outcome_unknown(&doc_id, failure, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// What the channel said about a document.
    pub(super) fn document_event(&mut self, event: RealtimeEvent, cx: &mut Context<Self>) {
        self.keep_early(&event);
        match event {
            RealtimeEvent::DocAck { doc_id, version } => {
                let Some(doc) = self.doc_mut(&doc_id) else {
                    return;
                };
                match doc.ot.acknowledge(Some(version)) {
                    Ok(next) => {
                        let path = doc.path.clone();
                        let draining = doc.draining.is_some();
                        let settled = doc.ot.settled();
                        self.proven(&doc_id, &path);
                        if let Some(send) = next {
                            self.send_ops(&doc_id, send, Vec::new(), cx);
                        } else if draining && settled {
                            self.finish_leaving(&doc_id, cx);
                        } else if settled {
                            self.reattach_restored(&doc_id, cx);
                        }
                    }
                    Err(desync) => self.drop_live(&doc_id, Some(drift_notice(&desync)), cx),
                }
            }
            RealtimeEvent::DocUpdate {
                doc_id,
                version,
                ops,
                source,
                suggested_by,
            } => {
                let own = self.client.as_ref().map(|client| client.public_id());
                let is_live = self
                    .documents
                    .live
                    .as_ref()
                    .is_some_and(|doc| doc.doc_id == doc_id);
                if is_live {
                    // Typing not yet handed over goes first, so the update is
                    // transformed against it.
                    if self
                        .documents
                        .live
                        .as_ref()
                        .is_some_and(|doc| doc.send.is_some())
                    {
                        self.flush_typing(cx);
                    }
                }
                let Some(doc) = self.doc_mut(&doc_id) else {
                    return;
                };
                let mine = source.as_deref().is_some_and(|source| {
                    own.as_deref() == Some(source)
                        || doc.ot.submitted_via().iter().any(|id| id == source)
                });
                if mine {
                    return;
                }
                match doc.ot.remote(&ops, version) {
                    Ok(applied) if !applied.is_empty() => {
                        // A left document whose tab closed keeps them in its
                        // OT state only; regular sync brings the file up.
                        let fits = doc.editor.upgrade().is_none_or(|panel| {
                            panel
                                .update(cx, |panel, cx| panel.take_overleaf_ops(&applied, true, cx))
                        });
                        if fits {
                            self.review_moved(&doc_id, &applied, false, suggested_by, cx);
                        } else {
                            // The buffer moved under the channel (a reload,
                            // an outside write): keep what is here, and say
                            // so where the toolbar explains the file.
                            let path = doc.path.clone();
                            self.documents.detail = Some((path, changed_outside_notice().into()));
                            self.drop_live(&doc_id, None, cx);
                        }
                    }
                    Ok(_) => {}
                    Err(desync) => self.drop_live(&doc_id, Some(drift_notice(&desync)), cx),
                }
            }
            RealtimeEvent::OtError { doc_id, message } => {
                let notice = t!(
                    "Overleaf rejected a live update ({detail}). Falling back to syncing.",
                    detail = &message
                )
                .to_string();
                self.drop_live(&doc_id, Some(notice), cx);
            }
            other => self.review_event(other, cx),
        }
        cx.notify();
    }

    /// `doc_id`'s server version when it has nothing of ours outstanding
    /// (sent, queued, or waiting to go out): what a REST action on it, or a
    /// read-back of its ranges, may be built on.
    pub(super) fn settled_version(&mut self, doc_id: &str) -> Option<i64> {
        let doc = self.doc_mut(doc_id)?;
        (doc.ot.settled() && doc.send.is_none()).then(|| doc.ot.version())
    }

    /// The copy of `doc_id` being edited or drained. There is at most one:
    /// a document still draining is revived, or waited out, rather than
    /// joined again (`reconsider_live`).
    fn doc_mut(&mut self, doc_id: &str) -> Option<&mut LiveDoc> {
        self.documents
            .live
            .iter_mut()
            .chain(self.documents.leaving.iter_mut())
            .find(|doc| doc.doc_id == doc_id)
    }
}

fn drift_notice(desync: &OtDesync) -> String {
    let _ = desync;
    t!("This document drifted from Overleaf's copy, so live editing stopped. Syncing will reconcile it.").to_string()
}

/// The buffer moved outside live editing: local work was kept.
pub(super) fn changed_outside_notice() -> String {
    t!("This file changed outside live editing. Local work was kept; regular Overleaf sync will reconcile it.").to_string()
}
