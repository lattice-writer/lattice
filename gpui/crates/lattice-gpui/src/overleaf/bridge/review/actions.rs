//! What the writer does to review (`use-overleaf-comments.ts`,
//! `use-overleaf-track-changes.ts`): a new comment, a reply, an edit or a
//! delete of their own message, resolving, reopening or deleting a thread,
//! and accepting or rejecting suggestions.
//!
//! The REST actions run off the app thread and end in a fresh read of the
//! threads; a failure is said in the review panels (`review_error`). A new
//! comment is posted first and anchored after, as Overleaf's own editor
//! does: a thread with a message and no anchor is one the panel lists as no
//! longer in the document, while an anchor with no thread shows nothing.

use crate::leave::permit_or_say;
use lattice_editor::write::same_file;
use std::path::Path;

use lattice_core::overleaf_rt::tracked;

use super::*;

/// Parameters for [`OverleafBridge::promote_local_hunks`].
pub struct PromoteLocalHunksRequest {
    pub expected_token: (std::path::PathBuf, u64, String),
    pub path: String,
    pub base: String,
    pub current: String,
    pub hunks: Vec<lattice_core::overleaf::LocalHunkInput>,
    pub resolution: Option<lattice_core::overleaf::ConflictResolution>,
    pub require_sync_enabled: bool,
}

impl OverleafBridge {
    /// Run `work` (a REST call) for `busy` (a thread or change id, "all"),
    /// then read the threads again; `after` runs on success.
    fn review_rest(
        &mut self,
        busy: String,
        work: impl FnOnce(&Path, &Path) -> Result<(), String> + Send + 'static,
        after: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.review_rest_or(busy, work, after, |_, _| {}, cx);
    }

    /// `review_rest`, with `failed` told the failure as the panels say it.
    fn review_rest_or(
        &mut self,
        busy: String,
        work: impl FnOnce(&Path, &Path) -> Result<(), String> + Send + 'static,
        after: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        failed: impl FnOnce(SharedString, &mut gpui::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root.clone() else {
            let error = t!("The commented file is no longer open live with Overleaf. Try again.");
            return failed(error.into(), cx);
        };
        if self.review.busy.is_some() {
            let error: SharedString =
                t!("Overleaf is still busy with the last change. Try again in a moment.").into();
            self.review.error = Some(error.clone());
            cx.notify();
            failed(error, cx);
            return;
        }
        self.review.busy_token += 1;
        let busy_token = self.review.busy_token;
        self.review.busy = Some(busy);
        self.review.pending_decision_busy_doc = None;
        self.review.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { work(&super::super::super::config_dir(), &root) })
                .await;
            this.update(cx, |this, cx| {
                if this.review.busy_token == busy_token {
                    this.review.busy = None;
                }
                match done {
                    Ok(()) => after(this, cx),
                    Err(error) => {
                        let (error, _) = super::super::super::settled::<()>(Err(error));
                        this.review.error = error.err().map(SharedString::from);
                        if let Some(error) = this.review.error.clone() {
                            failed(error, cx);
                        }
                    }
                }
                this.reread_threads(Duration::ZERO, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The document a thread is anchored in, for the endpoints keyed by it.
    fn thread_doc(&self, thread_id: &str) -> Result<String, String> {
        let live = self.review.docs.iter().find_map(|(doc_id, review)| {
            review
                .comments
                .iter()
                .any(|comment| comment.thread_id == thread_id)
                .then(|| doc_id.clone())
        });
        live.or_else(|| {
            self.review
                .anchors
                .iter()
                .find(|anchor| anchor.thread_id == thread_id)
                .map(|anchor| anchor.doc_id.clone())
        })
        .ok_or_else(|| {
            t!("This comment is no longer attached to any text, so Overleaf has nowhere to apply this.").to_string()
        })
    }

    fn refuse(&mut self, error: String, cx: &mut Context<Self>) {
        self.review.error = Some(error.into());
        cx.notify();
    }

    /// Reply `content` to a thread; `done` runs once Overleaf has it.
    pub fn reply_to_thread(
        &mut self,
        thread_id: &str,
        content: String,
        done: impl FnOnce(&mut gpui::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let thread = thread_id.to_string();
        self.review_rest(
            thread_id.to_string(),
            move |config, root| {
                lattice_core::overleaf::reply_to_thread(config, root, &thread, &content)
            },
            |_, cx| done(cx),
            cx,
        );
    }

    pub fn edit_message(
        &mut self,
        thread_id: &str,
        message_id: &str,
        content: String,
        done: impl FnOnce(&mut gpui::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (thread, message) = (thread_id.to_string(), message_id.to_string());
        self.review_rest(
            thread_id.to_string(),
            move |config, root| {
                lattice_core::overleaf::edit_message(config, root, &thread, &message, &content)
            },
            |_, cx| done(cx),
            cx,
        );
    }

    pub fn delete_message(&mut self, thread_id: &str, message_id: &str, cx: &mut Context<Self>) {
        let (thread, message) = (thread_id.to_string(), message_id.to_string());
        self.review_rest(
            thread_id.to_string(),
            move |config, root| {
                lattice_core::overleaf::delete_message(config, root, &thread, &message)
            },
            |_, _| {},
            cx,
        );
    }

    pub fn set_thread_resolved(&mut self, thread_id: &str, resolved: bool, cx: &mut Context<Self>) {
        let doc = match self.thread_doc(thread_id) {
            Ok(doc) => doc,
            Err(error) => return self.refuse(error, cx),
        };
        let thread = thread_id.to_string();
        self.review_rest(
            thread_id.to_string(),
            move |config, root| {
                lattice_core::overleaf::resolve_thread(config, root, &doc, &thread, resolved)
            },
            |_, _| {},
            cx,
        );
    }

    pub fn delete_thread(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        let doc = match self.thread_doc(thread_id) {
            Ok(doc) => doc,
            Err(error) => return self.refuse(error, cx),
        };
        let thread = thread_id.to_string();
        let gone = thread.clone();
        self.review_rest(
            thread_id.to_string(),
            move |config, root| lattice_core::overleaf::delete_thread(config, root, &doc, &thread),
            move |this, _| {
                for review in this.review.docs.values_mut() {
                    review.comments.retain(|comment| comment.thread_id != gone);
                }
            },
            cx,
        );
    }

    /// Start a thread on UTF-16 `from..to` of the live document `path`,
    /// saying `content`; `done` runs once Overleaf has its message, told
    /// whether the thread was anchored on the passage too, or with why
    /// nothing was posted.
    pub fn add_comment(
        &mut self,
        path: &str,
        from: i64,
        quote: String,
        content: String,
        done: impl FnOnce(Result<bool, SharedString>, &mut gpui::App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let doc_id = match self.doc_of_path(path) {
            Some(doc_id) if self.live_file() == Some(path) => doc_id,
            _ => {
                let error =
                    t!("The commented file is no longer open live with Overleaf. Try again.");
                self.refuse(error.to_string(), cx);
                return done(Err(error.into()), cx);
            }
        };
        if content.trim().is_empty() || quote.is_empty() {
            let error = t!("The selected text changed. Select it again before commenting.");
            return done(Err(error.into()), cx);
        }
        let thread_id = object_id();
        let thread = thread_id.clone();
        let (done, failed) = {
            let done = std::rc::Rc::new(std::cell::Cell::new(Some(done)));
            let failing = done.clone();
            (
                move |anchored, cx: &mut gpui::App| {
                    if let Some(done) = done.take() {
                        done(Ok(anchored), cx);
                    }
                },
                move |error, cx: &mut gpui::App| {
                    if let Some(done) = failing.take() {
                        done(Err(error), cx);
                    }
                },
            )
        };
        self.review_rest_or(
            thread_id.clone(),
            move |config, root| {
                lattice_core::overleaf::reply_to_thread(config, root, &thread, &content)
            },
            move |this, cx| {
                let anchored = match this.anchor_comment(&doc_id, &thread_id, from, &quote, cx) {
                    Ok(()) => true,
                    Err(error) => {
                        this.review.error = Some(error.into());
                        false
                    }
                };
                done(anchored, cx);
            },
            failed,
            cx,
        );
    }

    /// Accept the live document's suggestions `ids` (Overleaf's endpoint;
    /// the text does not change). Provisional ids trigger an immediate range
    /// refresh and execute automatically once Overleaf returns server ids.
    pub fn accept_changes(&mut self, path: &str, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some((doc_id, review)) = self
            .doc_of_path(path)
            .and_then(|doc_id| Some((doc_id.clone(), self.review.docs.get(&doc_id)?)))
        else {
            return;
        };
        let snapshots: Vec<_> = review
            .changes
            .iter()
            .filter(|change| ids.contains(&change.id))
            .cloned()
            .collect();
        let has_provisional = snapshots.iter().any(tracked::is_provisional);
        if has_provisional || self.settled_version(&doc_id).is_none() {
            if !snapshots.is_empty() {
                if self.review.busy.is_some() {
                    let error =
                        t!("Overleaf is still busy with the last change. Try again in a moment.");
                    self.refuse(error.to_string(), cx);
                    return;
                }
                self.review.pending_decisions.push(PendingDecision {
                    path: path.to_string(),
                    doc_id: doc_id.clone(),
                    snapshots,
                    accept: true,
                });
                self.review.busy_token += 1;
                self.review.busy = Some(if ids.len() > 1 {
                    "all".to_string()
                } else {
                    ids.concat()
                });
                self.review.pending_decision_busy_doc = Some(doc_id.clone());
                self.refresh_suggestions_now(doc_id, cx);
                cx.notify();
                return;
            }
            let error =
                t!("An edit is still on its way to Overleaf. Try accepting again in a moment.");
            return self.refuse(error.to_string(), cx);
        }
        let busy = if ids.len() > 1 {
            "all".to_string()
        } else {
            ids.concat()
        };
        let (doc, accepted) = (doc_id.clone(), ids.clone());
        self.review_rest(
            busy,
            move |config, root| lattice_core::overleaf::accept_changes(config, root, &doc, &ids),
            move |this, cx| {
                this.review_event(
                    RealtimeEvent::ChangesAccepted {
                        doc_id,
                        change_ids: accepted,
                    },
                    cx,
                )
            },
            cx,
        );
    }

    /// Whether `path` is being drafted, which a reject or promote waits for.
    pub(crate) fn is_drafted(&self, path: &str, cx: &gpui::App) -> bool {
        self.root.as_ref().is_some_and(|root| {
            let target = root.join(path);
            lattice_editor::draft::locked_files(cx)
                .iter()
                .any(|locked| same_file(locked, &target))
        })
    }

    /// Reject the live document's suggestions `ids`. Provisional ids trigger
    /// an immediate range refresh and execute automatically once resolved.
    pub fn reject_changes(&mut self, path: &str, ids: Vec<String>, cx: &mut Context<Self>) {
        // A reject takes text out of the file, which a timed draft holds
        // still.
        if let Some(root) = self.root.clone() {
            let rejected = root.join(path);
            if permit_or_say(&root, move |file| same_file(file, &rejected), cx).is_none() {
                return;
            }
        }
        let Some(doc_id) = self.doc_of_path(path) else {
            return;
        };
        let Some(review) = self.review.docs.get(&doc_id) else {
            return;
        };
        let changes: Vec<_> = review
            .changes
            .iter()
            .filter(|change| ids.contains(&change.id))
            .cloned()
            .collect();
        if changes.iter().any(tracked::is_provisional) {
            if self.review.busy.is_some() {
                let error =
                    t!("Overleaf is still busy with the last change. Try again in a moment.");
                self.refuse(error.to_string(), cx);
                return;
            }
            self.review.busy_token += 1;
            self.review.busy = Some(if ids.len() == 1 {
                ids[0].clone()
            } else {
                "all".to_string()
            });
            self.review.pending_decision_busy_doc = Some(doc_id.clone());
            self.review.pending_decisions.push(PendingDecision {
                path: path.to_string(),
                doc_id: doc_id.clone(),
                snapshots: changes,
                accept: false,
            });
            self.refresh_suggestions_now(doc_id, cx);
            cx.notify();
            return;
        }
        self.review.error = None;
        if let Err(error) = self.send_reject(&doc_id, changes, cx) {
            self.refuse(error, cx);
        }
    }

    /// Promote local tracked-change hunks of `path` to Overleaf suggestions
    /// (`meta.tc`). When `resolution` is `None` and conflicts exist (e.g., an
    /// overlapping co-author suggestion or diverged text), invokes `on_result`
    /// with `PromoteOutcome::Conflicts` without mutating Overleaf.
    pub fn promote_local_hunks(
        &mut self,
        request: PromoteLocalHunksRequest,
        on_result: impl FnOnce(
            Result<lattice_core::overleaf::PromoteOutcome, String>,
            &mut gpui::App,
        ) -> bool
        + 'static,
        cx: &mut Context<Self>,
    ) {
        let PromoteLocalHunksRequest {
            expected_token,
            path,
            base,
            current,
            hunks,
            resolution,
            require_sync_enabled,
        } = request;
        if !self.matches_project_token(&expected_token) {
            let msg = t!("The open project changed.").to_string();
            cx.defer(move |cx| {
                let _ = on_result(Err(msg), cx);
            });
            return;
        }
        if require_sync_enabled && !self.sync_track_changes_enabled() {
            if resolution.is_some() {
                self.end_promote(&path);
                self.reconsider_live(cx);
                cx.notify();
            }
            let msg = t!("Overleaf Review sync is turned off.").to_string();
            cx.defer(move |cx| {
                let _ = on_result(Err(msg), cx);
            });
            return;
        }
        let availability = self.track_changes_availability();
        if !availability.is_available() {
            if resolution.is_some() {
                self.end_promote(&path);
                self.reconsider_live(cx);
                cx.notify();
            }
            let msg = availability
                .reason()
                .unwrap_or_else(|| t!("Overleaf Review sync is currently unavailable.").into())
                .to_string();
            cx.defer(move |cx| {
                let _ = on_result(Err(msg), cx);
            });
            return;
        }
        if self.is_drafted(&path, cx) {
            if resolution.is_some() {
                self.end_promote(&path);
                self.reconsider_live(cx);
                cx.notify();
            }
            let msg = t!("This file is currently locked by a timed draft. Wait for it to finish before moving edits to Overleaf.").to_string();
            cx.defer(move |cx| {
                let _ = on_result(Err(msg), cx);
            });
            return;
        }
        if !self.can_start_promote_for(&path, resolution.is_some()) {
            if resolution.is_some() {
                self.end_promote(&path);
                self.reconsider_live(cx);
                cx.notify();
            }
            let msg =
                t!("An edit is still on its way to Overleaf. Try again in a moment.").to_string();
            cx.defer(move |cx| {
                let _ = on_result(Err(msg), cx);
            });
            return;
        }
        self.begin_promote(&path, cx);
        let promote_path = path.clone();
        let promote_root = expected_token.0.clone();
        let work_root = promote_root.clone();
        let promote_current = current.clone();
        let work = cx.background_spawn(async move {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                lattice_core::overleaf::promote_file_hunks(
                    &super::super::super::config_dir(),
                    &work_root,
                    &promote_path,
                    &base,
                    &promote_current,
                    &hunks,
                    resolution,
                )
            })) {
                Ok(result) => result,
                Err(_) => Err("Moving edits to Overleaf failed unexpectedly.".to_string()),
            }
        });
        cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let promoted = matches!(
                outcome,
                Ok(lattice_core::overleaf::PromoteOutcome::Promoted { .. })
            );
            let is_conflicts = matches!(
                outcome,
                Ok(lattice_core::overleaf::PromoteOutcome::Conflicts { .. })
            );
            let keep_promoting = resolution.is_none() && is_conflicts;
            let still_current = this
                .update(cx, |this, _| {
                    if !this.matches_project_token(&expected_token) {
                        return false;
                    }
                    if !keep_promoting {
                        this.end_promote(&path);
                    }
                    true
                })
                .unwrap_or(false);
            if !still_current {
                return;
            }
            let finalized = cx.update(|cx| on_result(outcome, cx));
            this.update(cx, |this, cx| {
                if !this.matches_project_token(&expected_token) {
                    return;
                }
                if promoted && finalized {
                    this.prune_cleared_unpromoted(cx);
                    if !this.is_agent_held(&path, cx) && !this.is_unpromoted(&path) {
                        this.documents.clear_suspended(&path);
                    }
                }
                if !keep_promoting {
                    this.reconsider_live(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// A new thread's id, minted here as Overleaf's own editor mints it: a
/// 24-hex-digit Mongo ObjectId (seconds since the epoch, then random).
fn object_id() -> String {
    let seconds = chrono::Utc::now().timestamp().max(0) as u32;
    let random = uuid::Uuid::new_v4().simple().to_string();
    format!("{seconds:08x}{}", &random[..16])
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_thread_id_is_a_24_digit_object_id() {
        let id = super::object_id();
        assert_eq!(id.len(), 24);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(id, super::object_id());
    }
}
