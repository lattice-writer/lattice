use super::*;

impl OverleafBridge {
    /// Leave `doc`: at once when everything reached Overleaf, else once it is
    /// answered, waiting at most [`DRAIN`].
    pub(super) fn leave(&mut self, mut doc: LiveDoc, cx: &mut Context<Self>) {
        // Never send buffered Agent edits, unpromoted local edits, or plain
        // edits while Overleaf Review sync is opted in but unavailable.
        let typed = if self.is_agent_held(&doc.path, cx)
            || self.is_unpromoted(&doc.path)
            || self.live_track_changes_blocked()
        {
            doc.send = None;
            None
        } else {
            // Typing still waiting to go out is handed over first.
            doc.send.take().and_then(|_| {
                let buffer = doc.editor.upgrade()?.read(cx).overleaf_text(cx);
                if has_conflict_markers(&buffer) {
                    return None;
                }
                doc.ot.local(&buffer).send
            })
        };
        if doc.ot.settled() {
            self.release_doc(&doc.doc_id);
            self.checkpoint(&doc, cx);
            return;
        }
        let doc_id = doc.doc_id.clone();
        let waiting = doc_id.clone();
        doc.draining = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAIN).await;
            this.update(cx, |this, cx| this.finish_leaving(&waiting, cx))
                .ok();
        }));
        self.documents.leaving.push(doc);
        if let Some(send) = typed {
            self.send_ops(&doc_id, send, Vec::new(), cx);
        }
    }

    /// A left document's wait is over: record its agreed copy when
    /// everything reached Overleaf, and let it go.
    pub(super) fn finish_leaving(&mut self, doc_id: &str, cx: &mut Context<Self>) {
        let Some(at) = self
            .documents
            .leaving
            .iter()
            .position(|doc| doc.doc_id == doc_id)
        else {
            return;
        };
        let doc = self.documents.leaving.remove(at);
        self.release_doc(&doc.doc_id);
        if doc.ot.settled() {
            self.checkpoint(&doc, cx);
        }
        self.reconsider_live(cx);
        cx.notify();
    }

    /// Leave `doc_id` on Overleaf, unless another copy of it (live,
    /// draining, held or being joined) still uses its room.
    pub(super) fn release_doc(&mut self, doc_id: &str) {
        if self.doc_in_use(doc_id) {
            return;
        }
        self.review_doc_left(doc_id);
        if let Some(client) = self.client.clone() {
            joining::leave_room(client, doc_id);
        }
    }

    /// A sync ended: the agreed copies it held back are written, and, when
    /// it `succeeded`, the shown document may be joined (a merge it made
    /// settled it). After a failed one, what it handed back stays out of
    /// live editing until a sync gets through.
    pub(in crate::overleaf::bridge) fn after_sync_documents(
        &mut self,
        succeeded: bool,
        cx: &mut Context<Self>,
    ) {
        self.write_checkpoints();
        if succeeded {
            self.documents.suspended.clear();
            // What the toolbar said of a file handed to sync is settled now;
            // any file still held (unproven or awaiting Track Changes) stays explained.
            if !self.live_track_changes_blocked() {
                let held = &self.documents.held;
                self.documents
                    .detail
                    .take_if(|(path, _)| !held.iter().any(|doc| &doc.path == path));
            }
        }
        self.reconsider_live(cx);
    }

    /// Stop editing `doc_id` live, without recording an agreed copy:
    /// regular sync reconciles it. `notice`, if any, says why.
    pub(super) fn drop_live(
        &mut self,
        doc_id: &str,
        notice: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.documents.live.take_if(|doc| doc.doc_id == doc_id) {
            self.documents.suspended.insert(doc.path);
        }
        if let Some(at) = self
            .documents
            .leaving
            .iter()
            .position(|doc| doc.doc_id == doc_id)
        {
            let doc = self.documents.leaving.remove(at);
            self.documents.suspended.insert(doc.path);
        }
        self.release_doc(doc_id);
        if let Some(notice) = notice {
            notices::show(
                Notice::new(ToastLevel::Warning, notice).key("overleaf-live-doc"),
                cx,
            );
        }
        self.sync(
            SyncOptions {
                automatic: true,
                ..Default::default()
            },
            cx,
        );
        cx.notify();
    }

    /// The channel dropped: documents everything reached are let go with
    /// their agreed copies. The rest are held for the reconnect when `hold`
    /// (the channel is coming back); otherwise they, and any still held, go
    /// back to regular sync, which is asked to run when there are any, and
    /// true is returned.
    pub(in crate::overleaf::bridge) fn documents_dropped(
        &mut self,
        hold: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        // A join still out is left once Overleaf answers it, if it can be.
        self.documents.joining = None;
        self.documents.resuming = None;
        self.documents.early.clear();
        let docs: Vec<LiveDoc> = self
            .documents
            .live
            .take()
            .into_iter()
            .chain(self.documents.leaving.drain(..))
            .collect();
        let mut handed = false;
        for mut doc in docs {
            if doc.ot.settled() {
                self.checkpoint(&doc, cx);
                self.review_doc_left(&doc.doc_id);
            } else if hold {
                // Typing still coalescing stays in the buffer, where the
                // resume picks it up.
                doc.send = None;
                doc.draining = None;
                self.documents.held.push(doc);
            } else {
                handed = true;
            }
        }
        if !hold && !self.documents.held.is_empty() {
            self.documents.held.clear();
            handed = true;
        }
        if !hold {
            self.documents.uncertain.clear();
            self.documents.detail = None;
            self.review.clear_pending_decisions();
        }
        cx.notify();
        handed
    }
}
