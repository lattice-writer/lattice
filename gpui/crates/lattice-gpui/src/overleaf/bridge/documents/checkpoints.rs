//! The agreed copies a live document records as Overleaf settles its text,
//! held while a sync runs.

use super::*;

impl OverleafBridge {
    /// Record Overleaf's text for settled `doc` as the sync's agreed copy
    /// (after the running sync, if any), once the file on disk holds it: a
    /// co-author's edit reaches disk only with the editor's save, and an
    /// agreed copy ahead of disk would have sync push the older file back.
    /// A buffer that moved on since is the next sync's to carry.
    pub(super) fn checkpoint(&mut self, doc: &LiveDoc, cx: &mut Context<Self>) {
        // A project closing has already let its link go.
        let (Some(panel), Some(root), Some(_)) =
            (doc.editor.upgrade(), self.root.clone(), self.link.as_ref())
        else {
            return;
        };
        let epoch = self.project_epoch;
        let (path, text) = (doc.path.clone(), doc.ot.server_text().to_string());
        if panel.read(cx).saved_text() == text {
            return self.record_checkpoint(root, epoch, path, text);
        }
        if panel.read(cx).overleaf_text(cx) != text {
            return;
        }
        let save = panel.update(cx, |panel, cx| panel.save(cx));
        let editor = doc.editor.clone();
        self.documents.checkpoint_saves += 1;
        cx.spawn(async move |this, cx| {
            let saved = matches!(save.await, Ok(true));
            this.update(cx, |this, cx| {
                this.documents.checkpoint_saves -= 1;
                let saved = saved
                    && editor
                        .upgrade()
                        .is_some_and(|panel| panel.read(cx).saved_text() == text);
                if saved && this.root.as_ref() == Some(&root) && this.project_epoch == epoch {
                    this.record_checkpoint(root, epoch, path, text);
                }
            })
            .ok();
        })
        .detach();
    }

    fn record_checkpoint(&mut self, root: PathBuf, epoch: u64, path: String, text: String) {
        self.documents.checkpoints.push(root, epoch, path, text);
        if !self.syncing {
            self.write_checkpoints();
        }
    }

    /// Record the agreed copies waiting for the sync to be over.
    pub(super) fn write_checkpoints(&mut self) {
        let Some(root) = self.root.clone() else {
            self.documents.checkpoints.take_for(None, 0);
            return;
        };
        for (path, text) in self
            .documents
            .checkpoints
            .take_for(Some(&root), self.project_epoch)
        {
            if let Err(error) =
                lattice_core::overleaf::checkpoint_realtime_text(&root, &path, &text)
            {
                log::warn!("could not record {path} as agreed with Overleaf: {error}");
            }
        }
    }
}
