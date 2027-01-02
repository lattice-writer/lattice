use super::*;

impl ReviewModes {
    fn adopt(&mut self, root: &Path, loaded: Option<Tracking>, cx: &mut Context<Self>) {
        let pending: Vec<String> = self
            .project(root)
            .map(|review| review.pending.keys().cloned().collect())
            .unwrap_or_default();
        for path in pending {
            if let Some(write) = self.flush_one(root, &path, cx) {
                write.detach();
            }
        }
        signed_writes::clear(root);
        let sync_active = self.is_overleaf_sync_active(root);
        let review = self.projects.entry(root.to_path_buf()).or_default();
        let same = review.active;
        review.active = loaded.is_some();
        review.changes.clear();
        review.authors.clear();
        review.blocked.clear();
        review.decided.clear();
        // An earlier session's originals are not this one's.
        review.steps.clear();
        review.seen_at.clear();
        review.identities.clear();
        review.rejections.clear();
        if loaded.is_none() && !sync_active {
            review.locally_accepted_any.clear();
            review.locally_accepted_agent.clear();
            review.local_accept_counts.clear();
            review.local_agent_accept_counts.clear();
            review.local_accept_gens.clear();
            review.undone_local_accepts.clear();
            self.pending_overleaf_renames.remove(root);
        }
        review.scanned = false;
        review.loaded = true;
        review.load_failed = false;
        review.start_failed = false;
        review.retry_after = None;
        review.head = None;
        review.head_at = 0;
        review.notice = None;
        match loaded {
            Some(loaded) => {
                let was_overleaf_marked = self.overleaf_marked.remove(root);
                review.bases = loaded
                    .bases
                    .into_iter()
                    .map(|(path, base)| (path, Arc::from(editor_text(&base).as_ref())))
                    .collect();
                review.hunks.clear();
                review.file_stats.clear();
                review.excluded = loaded.excluded.into_iter().collect();
                // Before any editor reports its text, so none is signed anew.
                review.authors = loaded.authors.into_iter().collect();
                review.session = Some(loaded.started_at.into());
                review.automatic = loaded.automatic;
                review.marked =
                    (!loaded.automatic && (!same || review.marked)) || was_overleaf_marked;
                self.reconcile(root, None, cx);
            }
            None => {
                review.bases.clear();
                review.hunks.clear();
                review.file_stats.clear();
                review.excluded.clear();
                review.session = None;
                review.automatic = false;
                review.marked = false;
            }
        }
        cx.notify();
    }

    /// Read whether changes are tracked in `root`; a later load or switch
    /// wins. With the setting on and tracking off, it starts.
    pub fn load(&mut self, root: &Path, cx: &mut Context<Self>) {
        let review = self.projects.entry(root.to_path_buf()).or_default();
        review.generation += 1;
        review.lifecycle_pending = true;
        review.load_failed = false;
        review.start_failed = false;
        let generation = review.generation;
        let read_root = root.to_path_buf();
        let read = self.queued(root, move || project::load_tracking(&read_root), cx);
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            this.update(cx, |this, cx| {
                if this.projects.get(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                if let Some(review) = this.projects.get_mut(&root) {
                    review.lifecycle_pending = false;
                }
                match loaded {
                    Ok(loaded) => {
                        let off = loaded.is_none();
                        this.adopt(&root, loaded, cx);
                        if off && (marks_agent_changes(cx) || this.has_overleaf_agent_hold(&root)) {
                            this.start(&root, true, cx);
                        }
                    }
                    Err(message) => {
                        if let Some(review) = this.projects.get_mut(&root) {
                            review.load_failed = true;
                            review.retry_after = Some(Instant::now() + Duration::from_secs(15));
                        }
                        report(&message, cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Read `root`'s tracking the first time it is asked about (or if an
    /// earlier entry was never loaded and is not currently loading/failed).
    pub fn ensure(&mut self, root: &Path, cx: &mut Context<Self>) {
        let needs_load = match self.projects.get(root) {
            None => true,
            Some(review) => !review.loaded && !review.lifecycle_pending && !review.load_failed,
        };
        if needs_load {
            self.load(root, cx);
        }
    }

    /// Turn tracking on: every file's text now becomes its base. What an
    /// open editor shows, unsaved edits included, is what the writer sees.
    pub fn start(&mut self, root: &Path, automatic: bool, cx: &mut Context<Self>) {
        let review = self.projects.entry(root.to_path_buf()).or_default();
        if review.active {
            return;
        }
        review.generation += 1;
        review.lifecycle_pending = true;
        review.start_failed = false;
        let generation = review.generation;
        let start_root = root.to_path_buf();
        let started = self.queued(
            root,
            move || project::start_tracking(&start_root, automatic),
            cx,
        );
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let started = started.await;
            this.update(cx, |this, cx| {
                if this.projects.get(&root).map(|review| review.generation) != Some(generation) {
                    return;
                }
                if let Some(review) = this.projects.get_mut(&root) {
                    review.lifecycle_pending = false;
                }
                match started {
                    Err(message) => {
                        if let Some(review) = this.projects.get_mut(&root) {
                            review.start_failed = true;
                            review.retry_after = Some(Instant::now() + Duration::from_secs(15));
                        }
                        report(&message, cx);
                        cx.notify();
                    }
                    Ok(loaded) => {
                        this.adopt(&root, Some(loaded), cx);
                        for (path, editor) in this.editors_in(&root, None, cx) {
                            if this.base_arc(&root, &path).is_some() {
                                let text = editor.read(cx).review_text(cx);
                                this.set_base(&root, &path, editor_text(&text).into_owned(), cx);
                            }
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Turn tracking off: the files stay as they are and the bases are
    /// deleted. With the setting on (or Overleaf Agent hold active), it goes
    /// on for the Agent's changes. When they could not be deleted, tracking is
    /// read back as the disk has it.
    pub fn stop(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.overleaf_marked.remove(root);
        let Some(review) = self.projects.get_mut(root) else {
            return;
        };
        if !review.active {
            return;
        }
        review.generation += 1;
        review.lifecycle_pending = true;
        let generation = review.generation;
        review.pending.clear();
        self.adopt(root, None, cx);
        let stop_root = root.to_path_buf();
        let stopped = self.queued(root, move || project::stop_tracking(&stop_root), cx);
        let root = root.to_path_buf();
        cx.spawn(async move |this, cx| {
            let stopped = stopped.await;
            this.update(cx, |this, cx| {
                let current =
                    this.projects.get(&root).map(|review| review.generation) == Some(generation);
                if current && let Some(review) = this.projects.get_mut(&root) {
                    review.lifecycle_pending = false;
                }
                match stopped {
                    Err(message) => {
                        report(&message, cx);
                        if current {
                            this.load(&root, cx);
                        }
                    }
                    Ok(())
                        if current
                            && (marks_agent_changes(cx) || this.has_overleaf_agent_hold(&root)) =>
                    {
                        this.start(&root, true, cx)
                    }
                    Ok(()) => {
                        if current {
                            cx.notify();
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
