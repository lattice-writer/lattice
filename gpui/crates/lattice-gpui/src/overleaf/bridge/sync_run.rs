use super::*;

impl OverleafBridge {
    /// Sync now, or join the sync already running, and hear how it went:
    /// `Err` says why it failed or could not start.
    pub fn sync_reporting(
        &mut self,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (sender, receiver) = oneshot::channel();
        if self.staged {
            sender.send(Ok(())).ok();
            return receiver;
        }
        if self.syncing {
            self.queued_waiters.push(sender);
            return receiver;
        }
        if self.link().is_some() && self.agent_hold_not_ready(cx) {
            self.queued_waiters.push(sender);
            self.pending_manual_sync = true;
            self.sync(SyncOptions::default(), cx);
            return receiver;
        }
        self.sync(SyncOptions::default(), cx);
        self.attach_waiter(sender);
        receiver
    }

    fn attach_waiter(&mut self, sender: oneshot::Sender<Result<(), String>>) {
        if self.syncing {
            self.sync_waiters.push(sender);
        } else {
            sender
                .send(Err(t!("{action} failed", action = t!("Sync")).to_string()))
                .ok();
        }
    }

    /// The sync the queued waiters asked for, once the one before it ended.
    pub(super) fn run_queued(&mut self, cx: &mut Context<Self>) {
        let queued = std::mem::take(&mut self.queued_waiters);
        if queued.is_empty() {
            return;
        }
        self.sync(SyncOptions::default(), cx);
        for sender in queued {
            self.attach_waiter(sender);
        }
    }

    /// Sync now (the toolbar's button, the palette, Review's Apply), or as
    /// live mode's own. The window saves its editors first.
    pub fn sync(&mut self, options: SyncOptions, cx: &mut Context<Self>) {
        if self.staged {
            return;
        }
        let (Some(root), Some(_)) = (self.root.clone(), self.link()) else {
            return;
        };
        if self.syncing {
            return;
        }
        if self.agent_hold_not_ready(cx) {
            let store = crate::history::review_mode::store::store(cx);
            store.update(cx, |st, cx| {
                st.retry_tracking_if_failed(&root, !options.automatic, cx);
                st.ensure(&root, cx);
            });
            if options.automatic {
                self.local_pending = true;
                self.hold_whole_files_for_retry(options.include_whole_files);
            } else {
                notices::info(
                    t!("Overleaf Review"),
                    t!("Waiting for Track changes to finish scanning local edits."),
                    cx,
                );
            }
            return;
        }
        // Every automatic start (a dropped channel, a rejoin, a flush), not
        // only the poll's, waits out a 429's cool-down: the edit stays owed
        // and the poll sends it once the cool-down is over.
        if options.automatic
            && self
                .rate_limited_until
                .is_some_and(|until| until > Instant::now())
        {
            self.transport_retry = true;
            self.hold_whole_files_for_retry(options.include_whole_files);
            return;
        }
        if options.automatic {
            self.last_auto_sync = Some(Instant::now());
        }
        self.pending_manual_sync = false;
        self.syncing = true;
        self.local_pending = false;
        cx.notify();
        let trace = crate::app_log::trace::Trace::start(
            "Overleaf",
            options.action(),
            Some(if options.automatic {
                t!("automatic").to_string()
            } else {
                t!("requested").to_string()
            }),
            "Sync",
            cx,
        );
        self.sync_trace = Some(trace);
        let entities = self.entity_list.clone();
        let run_root = root.clone();
        // The live document is the channel's to carry, and a whole-file
        // document being edited waits until the writer leaves it.
        let run_live = self.sync_live_paths(&options, cx);
        self.whole_files.sync_started(&run_live);
        let observed = options.observed_remote_version;
        let finish = options.finish_merge;
        let run = cx.background_spawn(async move {
            if finish {
                sync::finish_merge(&run_root)
            } else {
                sync::sync(&run_root, &run_live, observed, entities)
            }
        });
        self.sync_task = Some(cx.spawn(async move |this, cx| {
            let (result, expired) = run.await;
            this.update(cx, |this, cx| {
                this.syncing = false;
                this.after_sync_documents(result.is_ok(), cx);
                let outcome = result.as_ref().map(|_| ()).map_err(Clone::clone);
                for waiter in this.sync_waiters.drain(..) {
                    waiter.send(outcome.clone()).ok();
                }
                if expired {
                    super::session_changed(cx);
                }
                if let Some(mut trace) = this.sync_trace.take() {
                    finished::trace_outcome(&mut trace, &result, &options, cx);
                }
                this.whole_files.synced(result.is_ok());
                match result {
                    Ok(result) => {
                        this.version_read = Some(Instant::now());
                        crate::history::review_mode::store::after_sync(&root, &result, cx);
                        this.synced(root, result, options, cx)
                    }
                    Err(error) => this.failed(error, options, cx),
                }
                this.run_queued(cx);
                cx.notify();
            })
            .ok();
        }));
    }
}
