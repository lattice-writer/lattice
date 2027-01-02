use super::*;

impl OverleafBridge {
    /// The project changed or closed: nothing of its review stays.
    pub(in crate::overleaf::bridge) fn review_reset(&mut self) {
        let next_cap_gen = self.review.capability_generation + 1;
        self.review = ReviewState::default();
        self.review.capability_generation = next_cap_gen;
    }

    /// A document was joined: its comments and suggestions as Overleaf has
    /// them.
    pub(in crate::overleaf::bridge) fn review_doc_joined(
        &mut self,
        doc_id: &str,
        comments: Vec<CommentRange>,
        changes: Vec<TrackedChange>,
    ) {
        // A fresh join forgets what this one detached: positions carried
        // across a gap are no proof the passage came back where it was.
        self.review.docs.insert(
            doc_id.to_string(),
            DocReview {
                comments,
                changes,
                ..DocReview::default()
            },
        );
    }

    /// A document was let go: clear any pending decisions targeting it so
    /// `refresh_suggestions_after` never loops forever or keeps `busy` stuck.
    pub(in crate::overleaf::bridge) fn review_doc_left(&mut self, doc_id: &str) {
        self.review.docs.remove(doc_id);
        self.review.refresh.remove(doc_id);
        self.review.refresh_attempts.remove(doc_id);
        self.review
            .pending_decisions
            .retain(|decision| decision.doc_id != doc_id);
        if self.review.pending_decision_busy_doc.as_deref() == Some(doc_id) {
            self.review.pending_decision_busy_doc = None;
            self.review.busy = None;
        }
    }

    /// `ops` moved `doc_id`'s text: ours when `own` (suggestions when we
    /// track), else a collaborator's, sent as suggestions by `by` if any.
    pub(in crate::overleaf::bridge) fn review_moved(
        &mut self,
        doc_id: &str,
        ops: &[OtOp],
        own: bool,
        by: Option<Suggester>,
        cx: &mut Context<Self>,
    ) {
        if ops.is_empty() {
            return;
        }
        let by = if own {
            self.tracking().then(|| self.own_suggester())
        } else {
            by
        };
        let Some(review) = self.review.docs.get_mut(doc_id) else {
            return;
        };
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        // Op by op, so a detach is placed where its op left the passage's
        // point, and an insertion later in the same batch can bring it back.
        let mut comments = std::mem::take(&mut review.comments);
        let mut touched: Vec<String> = Vec::new();
        for op in ops {
            let op = std::slice::from_ref(op);
            let next = tracked::comments_after(&comments, op);
            for detached in &mut review.detached {
                if own && touches(&op[0], detached) {
                    touched.push(detached.thread_id.clone());
                }
                detached.position = point_after(detached.position, op);
            }
            if own {
                for (was, is) in comments.iter().zip(&next) {
                    if was.quote.is_empty() || !is.quote.is_empty() {
                        continue;
                    }
                    review
                        .detached
                        .retain(|detached| detached.thread_id != is.thread_id);
                    review.detached.push(Detached {
                        thread_id: is.thread_id.clone(),
                        position: is.position,
                        text: was.quote.clone(),
                        restored: false,
                    });
                }
            }
            comments = next;
        }
        review.comments = comments;
        // Only our own edits at a detached passage's place can bring it back
        // (or take it away again): never a co-author's.
        if !touched.is_empty() {
            let text = self
                .path_of_doc(doc_id)
                .and_then(|path| self.live_text(&path).map(str::to_string));
            let open: Vec<&str> = self
                .review
                .threads
                .iter()
                .filter(|thread| !thread.resolved)
                .map(|thread| thread.id.as_str())
                .collect();
            let decided: Vec<(String, bool)> = self
                .review
                .docs
                .get(doc_id)
                .into_iter()
                .flat_map(|review| {
                    review
                        .detached
                        .iter()
                        .filter(|detached| touched.contains(&detached.thread_id))
                        .map(|detached| {
                            let back = text.as_deref().is_some_and(|text| {
                                open.contains(&detached.thread_id.as_str())
                                    && still_detached(&review.comments, &detached.thread_id)
                                    && back_in_place(text, detached)
                            });
                            (detached.thread_id.clone(), back)
                        })
                })
                .collect();
            let Some(review) = self.review.docs.get_mut(doc_id) else {
                return;
            };
            for detached in &mut review.detached {
                if let Some((_, back)) = decided.iter().find(|(id, _)| *id == detached.thread_id) {
                    detached.restored = *back;
                }
            }
        }
        let Some(review) = self.review.docs.get_mut(doc_id) else {
            return;
        };
        review.changes = tracked::changes_after(&review.changes, ops, by.as_ref(), &now);
        if review.changes.iter().any(tracked::is_provisional) {
            self.refresh_suggestions_later(doc_id.to_string(), cx);
        }
    }

    /// Our edits to `doc_id` are all with Overleaf: re-attach the threads
    /// whose passages came back, each checked again against the text as it
    /// is now. One anchor goes out per detach, whatever comes of it, and one
    /// per acknowledgement, since an anchor takes the wire.
    pub(in crate::overleaf::bridge) fn reattach_restored(
        &mut self,
        doc_id: &str,
        cx: &mut Context<Self>,
    ) {
        loop {
            let Some(detached) = self.review.docs.get(doc_id).and_then(|review| {
                review
                    .detached
                    .iter()
                    .find(|detached| detached.restored)
                    .cloned()
            }) else {
                return;
            };
            let Some(text) = self
                .path_of_doc(doc_id)
                .and_then(|path| self.live_text(&path).map(str::to_string))
            else {
                return;
            };
            let open = self
                .review
                .threads
                .iter()
                .any(|thread| thread.id == detached.thread_id && !thread.resolved);
            let due = open
                && self
                    .review
                    .docs
                    .get(doc_id)
                    .is_some_and(|review| still_detached(&review.comments, &detached.thread_id))
                && back_in_place(&text, &detached);
            let sent = due
                && match self.anchor_comment(
                    doc_id,
                    &detached.thread_id,
                    detached.position,
                    &detached.text,
                    cx,
                ) {
                    Ok(()) => true,
                    // The wire is taken again: the next acknowledgement retries.
                    Err(_) => return,
                };
            if let Some(review) = self.review.docs.get_mut(doc_id) {
                review
                    .detached
                    .retain(|other| other.thread_id != detached.thread_id);
            }
            if sent {
                return;
            }
        }
    }

    fn own_suggester(&self) -> Suggester {
        Suggester {
            user_id: self.review.user_id.clone(),
            hue: lattice_core::overleaf_rt::presence_hue(self.review.user_id.as_deref()),
        }
    }

    /// What the channel said about review.
    pub(in crate::overleaf::bridge) fn review_event(
        &mut self,
        event: RealtimeEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            RealtimeEvent::ThreadsChanged => self.reread_threads(REREAD_AFTER, cx),
            RealtimeEvent::CommentAnchored { doc_id, range } => {
                // An anchor for a thread the document already has moves it,
                // as Overleaf's ranges tracker does (`moveCommentId`): how a
                // detached thread is attached again.
                if let Some(review) = self.review.docs.get_mut(&doc_id) {
                    review
                        .detached
                        .retain(|detached| detached.thread_id != range.thread_id);
                    match review
                        .comments
                        .iter_mut()
                        .find(|comment| comment.thread_id == range.thread_id)
                    {
                        Some(comment) => *comment = range,
                        None => review.comments.push(range),
                    }
                }
                self.reread_threads(REREAD_AFTER, cx);
            }
            RealtimeEvent::ChangesAccepted { doc_id, change_ids } => {
                if let Some(review) = self.review.docs.get_mut(&doc_id) {
                    review
                        .changes
                        .retain(|change| !change_ids.contains(&change.id));
                }
            }
            RealtimeEvent::TrackChangesToggled { on } => {
                self.review.track_changes = on;
                self.maybe_resume_held(cx);
                self.reconsider_live(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Read the threads and their anchors again, `after` from now; a newer
    /// read replaces one still waiting.
    pub(super) fn reread_threads(&mut self, after: Duration, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.review.read_generation += 1;
        let generation = self.review.read_generation;
        self.review.reading = Some(cx.spawn(async move |this, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let read = cx
                .background_spawn(async move {
                    let config = super::super::config_dir();
                    let threads = lattice_core::overleaf::threads(&config, &root)?;
                    let anchors = lattice_core::overleaf::comment_anchors(&config, &root)?;
                    Ok::<_, String>((threads, anchors))
                })
                .await;
            this.update(cx, |this, cx| {
                // Only the newest read settles.
                if this.review.read_generation != generation {
                    return;
                }
                this.review.reading = None;
                match read {
                    Ok((threads, anchors)) => {
                        this.review.threads = threads;
                        this.review.anchors = anchors;
                        this.review.loaded = true;
                        this.review.error = None;
                    }
                    Err(error) => {
                        let (error, _) = super::super::settled::<()>(Err(error));
                        this.review.error = error.err().map(SharedString::from);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Who wrote the project's suggestions (`/changes/users`).
    pub(super) fn read_authors(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    lattice_core::overleaf::change_authors(&super::super::config_dir(), &root)
                })
                .await;
            let Ok(body) = read else {
                return;
            };
            this.update(cx, |this, cx| {
                this.review.authors = parse_authors(&body);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Trigger an immediate range refresh (used when the user clicks Accept/Reject
    /// on a provisional change so they don't hit an error toast).
    pub(super) fn refresh_suggestions_now(&mut self, doc_id: String, cx: &mut Context<Self>) {
        self.refresh_suggestions_after(doc_id, Duration::ZERO, cx);
    }

    /// Swap `doc_id`'s provisional suggestions for Overleaf's own once the
    /// document has been quiet for [`SUGGESTIONS_REFRESH`]: joined again at
    /// its version, the answer counts only when nothing moved meanwhile.
    fn refresh_suggestions_later(&mut self, doc_id: String, cx: &mut Context<Self>) {
        self.refresh_suggestions_after(doc_id, SUGGESTIONS_REFRESH, cx);
    }

    fn refresh_suggestions_after(
        &mut self,
        doc_id: String,
        delay: Duration,
        cx: &mut Context<Self>,
    ) {
        const MAX_REFRESH_ATTEMPTS: usize = 15;
        let task_doc_id = doc_id.clone();
        let task = cx.spawn(async move |this, cx| {
            let mut wait = delay;
            loop {
                if !wait.is_zero() {
                    cx.background_executor().timer(wait).await;
                }
                let asked = this.update(cx, |this, cx| {
                    if !this.review.docs.contains_key(&doc_id) {
                        this.review.refresh_attempts.remove(&doc_id);
                        this.review
                            .pending_decisions
                            .retain(|d| d.doc_id != doc_id);
                        if this.review.pending_decision_busy_doc.as_deref() == Some(doc_id.as_str())
                        {
                            this.review.pending_decision_busy_doc = None;
                            this.review.busy = None;
                        }
                        cx.notify();
                        return None;
                    }
                    let has_pending_decision = this
                        .review
                        .pending_decisions
                        .iter()
                        .any(|d| d.doc_id == doc_id);
                    let pending = this.review.docs.get(&doc_id).is_some_and(|review| {
                        review.changes.iter().any(tracked::is_provisional)
                    }) || has_pending_decision;
                    if !pending {
                        this.review.refresh_attempts.remove(&doc_id);
                        return None;
                    }
                    let attempts = if has_pending_decision {
                        let entry = this
                            .review
                            .refresh_attempts
                            .entry(doc_id.clone())
                            .or_insert(0);
                        *entry += 1;
                        *entry
                    } else {
                        this.review.refresh_attempts.remove(&doc_id);
                        1
                    };
                    if has_pending_decision && attempts > MAX_REFRESH_ATTEMPTS {
                        this.review.refresh_attempts.remove(&doc_id);
                        this.review
                            .pending_decisions
                            .retain(|d| d.doc_id != doc_id);
                        if this.review.pending_decision_busy_doc.as_deref() == Some(doc_id.as_str())
                        {
                            this.review.pending_decision_busy_doc = None;
                            this.review.busy = None;
                        }
                        this.review.error = Some(
                            t!("An edit is still on its way to Overleaf. Try again in a moment.")
                                .into(),
                        );
                        cx.notify();
                        return None;
                    }
                    let next_wait = match attempts {
                        0..=3 => SUGGESTIONS_REFRESH,
                        4..=8 => Duration::from_secs(1),
                        _ => Duration::from_secs(2),
                    };
                    Some((
                        next_wait,
                        this.settled_version(&doc_id)
                            .and_then(|v| Some((this.client.clone()?, v))),
                    ))
                });
                let Ok(Some((next_wait, target))) = asked else {
                    break;
                };
                wait = next_wait;
                let Some((client, version)) = target else {
                    continue;
                };
                let id = doc_id.clone();
                let joined = lattice_core::runtime::spawn(async move {
                    client.join_doc(&id, Some(version)).await
                })
                .await;
                let done = this
                    .update(cx, |this, cx| {
                        let Ok(Ok(joined)) = joined else {
                            return false;
                        };
                        let quiet = joined.resumed
                            && joined.caught_up.is_empty()
                            && this.settled_version(&doc_id) == Some(version);
                        if !quiet {
                            return false;
                        }
                        if let Some(review) = this.review.docs.get_mut(&doc_id) {
                            review.changes = joined.changes.clone();
                            review.comments = joined.comments;
                        }
                        this.review.refresh_attempts.remove(&doc_id);
                        // Flush any Accept/Reject clicks waiting for real server IDs.
                        let ready: Vec<PendingDecision> = {
                            let mut rest = Vec::new();
                            let mut hit = Vec::new();
                            for item in this.review.pending_decisions.drain(..) {
                                if item.doc_id == doc_id {
                                    hit.push(item);
                                } else {
                                    rest.push(item);
                                }
                            }
                            this.review.pending_decisions = rest;
                            hit
                        };
                        let mut claimed = std::collections::HashSet::<String>::new();
                        let mut accept_ids: Vec<(String, Vec<String>)> = Vec::new();
                        let mut reject_ids: Vec<(String, Vec<String>)> = Vec::new();
                        let mut unmatched_any = false;
                        for decision in ready {
                            let mut matched_ids = Vec::new();
                            let mut pending_provisional: Vec<&TrackedChange> = Vec::new();
                            // Pass 1: claim all direct non-provisional IDs first so
                            // provisional heuristics cannot steal them.
                            for snap in &decision.snapshots {
                                if !tracked::is_provisional(snap) {
                                    if joined.changes.iter().any(|c| c.id == snap.id)
                                        && claimed.insert(snap.id.clone())
                                    {
                                        matched_ids.push(snap.id.clone());
                                    } else {
                                        unmatched_any = true;
                                    }
                                } else {
                                    pending_provisional.push(snap);
                                }
                            }
                            // Pass 2: match provisional snapshots strictly (unique
                            // candidate or unique exact position).
                            for snap in pending_provisional {
                                let candidates: Vec<&TrackedChange> = joined
                                    .changes
                                    .iter()
                                    .filter(|c| {
                                        !tracked::is_provisional(c)
                                            && !claimed.contains(&c.id)
                                            && c.deletion == snap.deletion
                                            && c.text == snap.text
                                            && c.user_id == snap.user_id
                                            && (c.position - snap.position).abs() <= 64
                                    })
                                    .collect();
                                let chosen = if candidates.len() == 1 {
                                    Some(candidates[0])
                                } else {
                                    let exact: Vec<&TrackedChange> = candidates
                                        .into_iter()
                                        .filter(|c| c.position == snap.position)
                                        .collect();
                                    (exact.len() == 1).then(|| exact[0])
                                };
                                if let Some(found) = chosen {
                                    claimed.insert(found.id.clone());
                                    matched_ids.push(found.id.clone());
                                } else {
                                    unmatched_any = true;
                                }
                            }
                            if !matched_ids.is_empty() {
                                if decision.accept {
                                    accept_ids.push((decision.path, matched_ids));
                                } else {
                                    reject_ids.push((decision.path, matched_ids));
                                }
                            }
                        }
                        if this.review.pending_decision_busy_doc.as_deref() == Some(doc_id.as_str())
                        {
                            this.review.pending_decision_busy_doc = None;
                            this.review.busy = None;
                        }
                        if let Some((path, _)) = accept_ids.first().cloned() {
                            let all: Vec<String> =
                                accept_ids.into_iter().flat_map(|(_, ids)| ids).collect();
                            this.accept_changes(&path, all, cx);
                        }
                        if let Some((path, _)) = reject_ids.first().cloned() {
                            let all: Vec<String> =
                                reject_ids.into_iter().flat_map(|(_, ids)| ids).collect();
                            this.reject_changes(&path, all, cx);
                        }
                        if unmatched_any {
                            crate::notices::error(
                                t!("Overleaf Review"),
                                t!("Some selected suggestions changed or could not be matched on Overleaf. Refresh and try again."),
                                cx,
                            );
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
            this.update(cx, |this, _| {
                this.review.refresh.remove(&doc_id);
            })
            .ok();
        });
        self.review.refresh.insert(task_doc_id, task);
    }
}

/// Where a detached thread's point ends up after `ops`: text typed before
/// it pushes it along, text typed at it lands after it (where its passage
/// comes back), and a deletion over it pulls it to where the deletion began.
pub(super) fn point_after(mut at: i64, ops: &[OtOp]) -> i64 {
    let units = |text: &str| text.encode_utf16().count() as i64;
    for op in ops {
        let p = op.p as i64;
        if let Some(inserted) = &op.i {
            if p < at {
                at += units(inserted);
            }
        } else if let Some(deleted) = &op.d {
            let end = p + units(deleted);
            if end <= at {
                at -= units(deleted);
            } else if p < at {
                at = p;
            }
        }
    }
    at
}

/// `op` edits where `detached`'s passage was: inserts there or into what
/// of it is back already, as Undo or a paste putting it back does, or
/// deletes from that span, which can make it no longer back.
pub(super) fn touches(op: &OtOp, detached: &Detached) -> bool {
    let p = op.p as i64;
    let length = detached.text.encode_utf16().count() as i64;
    match (&op.i, &op.d) {
        (Some(_), _) => p >= detached.position && p <= detached.position + length,
        (None, Some(deleted)) => {
            p < detached.position + length
                && p + deleted.encode_utf16().count() as i64 > detached.position
        }
        _ => false,
    }
}

/// Overleaf still has `thread_id` here, detached.
fn still_detached(comments: &[CommentRange], thread_id: &str) -> bool {
    comments
        .iter()
        .any(|comment| comment.thread_id == thread_id && comment.quote.is_empty())
}

/// `text` holds the detached passage exactly where it was.
pub(super) fn back_in_place(text: &str, detached: &Detached) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    let from = detached.position.max(0) as usize;
    let to = from + detached.text.encode_utf16().count();
    !detached.text.is_empty()
        && units
            .get(from..to)
            .is_some_and(|slice| String::from_utf16_lossy(slice) == detached.text)
}

/// `[{id, email, first_name, last_name}]`, or the same under `users`.
pub(super) fn parse_authors(body: &serde_json::Value) -> HashMap<String, String> {
    let users = body
        .as_array()
        .or_else(|| body.get("users").and_then(serde_json::Value::as_array));
    let text = |user: &serde_json::Value, key: &str| {
        user.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    users
        .into_iter()
        .flatten()
        .filter_map(|user| {
            let id = text(user, "id").or_else(|| text(user, "_id"))?;
            let name = [text(user, "first_name"), text(user, "last_name")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            let name = Some(name)
                .filter(|name| !name.is_empty())
                .or_else(|| text(user, "email"))?;
            Some((id, name))
        })
        .collect()
}
