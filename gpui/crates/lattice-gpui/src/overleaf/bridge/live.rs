//! Live mode's timing: a change here pushed once the writer pauses (with a
//! cheap local check first), a whole-file document's held until the writer
//! leaves it, Overleaf polled for co-authors' work (often while the channel
//! is down or blind, rarely once it carries documents, never from a window
//! off screen), and Manual mode's badge for new work there.

use futures::{FutureExt as _, StreamExt as _};

use super::*;
use crate::structured::StructuredKind;

/// A board, sheet or deck: its editor rewrites the whole file on every
/// change, so each save would otherwise cost a project download
/// (`isWholeFileEditorPath`).
pub(in crate::overleaf) fn is_whole_file(path: &str) -> bool {
    StructuredKind::of(path).is_some()
}

/// Whole-file documents' uploads, held while they are edited.
mod whole_files;
pub(in crate::overleaf) use whole_files::WholeFiles;

impl OverleafBridge {
    /// Files changed on disk under the project (the watcher's report): in
    /// live mode, a change to push once the writer pauses. A sync's own
    /// writes are reported too, so a report is only a reason to look: the
    /// probe before the push reads the files against the copy the sync
    /// agreed on, so they cost one small request and no sync.
    pub fn files_changed(&mut self, paths: Option<&[String]>, cx: &mut Context<Self>) {
        // The rules hold from the next sync on, which in live mode this
        // change itself starts below; read even while staged, so the tree's
        // marks follow an edit made then.
        let rules = lattice_core::overleaf::IGNORE_FILE;
        if paths.is_none_or(|paths| paths.iter().any(|path| path.eq_ignore_ascii_case(rules))) {
            self.read_rules(cx);
        }
        if self.staged {
            return;
        }
        if self.mode != OverleafSyncMode::Live || self.link().is_none() {
            return;
        }
        // App folders and the version history never sync.
        let relevant = paths.is_none_or(|paths| {
            paths.iter().any(|path| {
                !(path.starts_with(".research/")
                    || path.starts_with(".git/")
                    || path.starts_with(".omp/"))
            })
        });
        if !relevant {
            return;
        }
        let Some(paths) = paths else {
            self.schedule_push(cx);
            return;
        };
        // A whole-file editor's saves wait for a document boundary, or the
        // idle fallback, instead of a project download after every change.
        let (whole, other): (Vec<&String>, Vec<&String>) =
            paths.iter().partition(|path| is_whole_file(path));
        if !whole.is_empty() {
            let mut left = false;
            for path in whole {
                self.whole_files.saved(path);
                if !self.whole_files.editing.contains(path) {
                    self.whole_files.boundary.insert(path.clone());
                    left = true;
                }
            }
            if left {
                self.arm_boundary_flush(cx);
            }
            self.whole_files.idle_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WHOLE_FILE_IDLE).await;
                this.update(cx, |this, cx| this.flush_whole_files(None, cx))
                    .ok();
            }));
        }
        if other.iter().any(|path| {
            !(path.starts_with(".research/")
                || path.starts_with(".git/")
                || path.starts_with(".omp/"))
        }) {
            self.schedule_push(cx);
        }
    }

    /// The whole-file documents in the shown editor are `editing` now (one,
    /// or none); those just left go up once their last writes settle.
    pub fn whole_files_shown(&mut self, editing: BTreeSet<String>, cx: &mut Context<Self>) {
        let left: Vec<String> = self
            .whole_files
            .editing
            .difference(&editing)
            .cloned()
            .collect();
        self.whole_files.editing = editing;
        let drafts = &self.whole_files.editing;
        self.whole_files.drafts.retain(|path| drafts.contains(path));
        let mut any = false;
        for path in left {
            if self.whole_files.deferred.contains(&path) {
                self.whole_files.boundary.insert(path);
                any = true;
            }
        }
        if any {
            self.arm_boundary_flush(cx);
        }
    }

    /// `path`, shown in a deck, has an edit its page has not committed yet
    /// (or no longer has one).
    pub fn set_whole_file_draft(&mut self, path: &str, draft: bool) {
        if draft && self.whole_files.editing.contains(path) {
            self.whole_files.drafts.insert(path.to_string());
        } else {
            self.whole_files.drafts.remove(path);
        }
    }

    /// A flush held by a 429's cool-down: its whole files go with the
    /// poll's retry once the cool-down is over.
    pub(super) fn hold_whole_files_for_retry(&mut self, paths: BTreeSet<String>) {
        self.whole_files.boundary.extend(paths);
    }

    pub(super) fn arm_boundary_flush(&mut self, cx: &mut Context<Self>) {
        self.whole_files.boundary_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WHOLE_FILE_SETTLE).await;
            this.update(cx, |this, cx| {
                this.whole_files.boundary_task = None;
                let mut paths = std::mem::take(&mut this.whole_files.boundary);
                if std::mem::take(&mut this.whole_files.flush_all) {
                    paths.extend(this.whole_files.deferred.iter().cloned());
                }
                this.flush_whole_files(Some(paths), cx);
            })
            .ok();
        }));
    }

    /// Flush every held whole-file document once the writes under way
    /// settle (`save().then(flushDeferredWholeFileSync)`): ⌘S, or the
    /// window losing focus. What those writes save is held by then too.
    pub fn flush_whole_files_soon(&mut self, cx: &mut Context<Self>) {
        if self.staged || self.mode != OverleafSyncMode::Live || self.link().is_none() {
            return;
        }
        self.whole_files.flush_all = true;
        self.arm_boundary_flush(cx);
    }

    /// Send the held whole-file documents (`paths`, or all of them) up now:
    /// ⌘S, leaving them, the idle fallback (`flushDeferredWholeFileSync`).
    /// One with an uncommitted page edit waits a little longer.
    pub fn flush_whole_files(&mut self, paths: Option<BTreeSet<String>>, cx: &mut Context<Self>) {
        if self.staged || self.mode != OverleafSyncMode::Live || self.link().is_none() {
            return;
        }
        let requested = paths.unwrap_or_else(|| self.whole_files.deferred.clone());
        let ready: BTreeSet<String> = requested
            .iter()
            .filter(|path| {
                self.whole_files.deferred.contains(*path)
                    && !self.whole_files.drafts.contains(*path)
            })
            .cloned()
            .collect();
        if ready.is_empty() {
            if requested
                .iter()
                .any(|path| self.whole_files.deferred.contains(path))
            {
                self.whole_files.boundary.extend(requested);
                self.arm_boundary_flush(cx);
            }
            return;
        }
        if self.syncing {
            // Once the running sync is over, the flush is the next one.
            self.whole_files.boundary.extend(ready);
            self.arm_boundary_flush(cx);
            return;
        }
        if self.agent_hold_not_ready(cx) {
            self.whole_files.boundary.extend(ready);
            if !self.agent_hold_tracking_failed(cx) {
                self.arm_boundary_flush(cx);
            }
            return;
        }
        self.push_whole_files(ready, cx);
    }

    /// Sync `ready` up, once a probe that reads the files here says
    /// something differs: a sync's own write of a board is reported like
    /// the writer's, and must not cost a project download.
    fn push_whole_files(&mut self, mut ready: BTreeSet<String>, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        // A probe still out goes again with these, as one.
        if self.whole_files.probe_task.take().is_some() {
            ready.extend(std::mem::take(&mut self.whole_files.probing));
        }
        let options = SyncOptions {
            automatic: true,
            include_whole_files: ready,
            ..Default::default()
        };
        let live = self.sync_live_paths(&options, cx);
        let probe_root = root.clone();
        let probe = cx.background_spawn(async move { sync::probe(&probe_root, Some(&live)) });
        let probing = options.include_whole_files.clone();
        let task = cx.spawn(async move |this, cx| {
            let (probe, expired) = probe.await;
            this.update(cx, |this, cx| {
                this.whole_files.probe_task = None;
                if matches!(&probe, Ok(probe) if probe.version_known) {
                    this.version_read = Some(Instant::now());
                }
                let unchanged = this.is_current(&root)
                    && !this.syncing
                    && matches!(&probe, Ok(probe) if probe.version_known && !probe.changed && !probe.local_changed);
                this.whole_files.probe_ended(unchanged);
                if expired {
                    super::super::session_changed(cx);
                }
                if !this.is_current(&root) {
                    return;
                }
                if this.syncing {
                    // A sync started meanwhile: the flush follows it.
                    this.whole_files
                        .boundary
                        .extend(options.include_whole_files);
                    this.arm_boundary_flush(cx);
                    return;
                }
                match probe {
                    Ok(_) if unchanged => {}
                    Ok(probe) => this.sync(
                        SyncOptions {
                            observed_remote_version: probe.remote_version,
                            ..options
                        },
                        cx,
                    ),
                    Err(_) => this.sync(options, cx),
                }
            })
            .ok();
        });
        self.whole_files.probe_task = Some(task);
        self.whole_files.probing = probing;
    }

    /// What a sync (or its probe) leaves alone: the documents the channel
    /// carries and, in a sync of live mode's own, whole-file documents
    /// still being edited, unless this one carries them; a deck's
    /// uncommitted edit stays out of every sync.
    pub(super) fn sync_live_paths(&self, options: &SyncOptions, cx: &App) -> BTreeSet<String> {
        let mut live = self.live_paths();
        live.extend(self.promoting_paths().cloned());
        live.extend(self.unpromoted_paths());
        // When Overleaf Review sync is opted in and auto-move for Agent edits is
        // off, hold files with pending Agent edits locally even across temporary
        // channel disconnects so they are never uploaded plain via REST sync.
        if self.sync_track_changes_enabled()
            && !self.auto_move_agent_edits_enabled(cx)
            && let (Some(root), Some(store)) = (
                self.root.as_deref(),
                crate::history::review_mode::store::try_store(cx),
            )
        {
            let st = store.read(cx);
            live.extend(st.agent_pending_paths(root));
            live.extend(
                st.locally_accepted_agent_paths(root)
                    .into_iter()
                    .filter(|p| root.join(p).is_file()),
            );
        }
        for path in &self.whole_files.editing {
            let carried = !options.automatic || options.include_whole_files.contains(path);
            if !carried || self.whole_files.drafts.contains(path) {
                live.insert(path.clone());
            }
        }
        live
    }

    /// Push after the quiet period, once a probe that reads the files here
    /// says something differs, waiting out the rest of the sync gap.
    pub(super) fn schedule_push(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.push_waiting = true;
        self.push_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PUSH_DEBOUNCE).await;
            enum PushWait {
                Ready,
                Sleep(Duration),
                Abort,
            }
            loop {
                let wait = this
                    .update(cx, |this, cx| {
                        if this.syncing {
                            return PushWait::Sleep(Duration::from_secs(1));
                        }
                        if this.agent_hold_not_ready(cx) {
                            if this.agent_hold_tracking_failed(cx) {
                                this.push_waiting = false;
                                return PushWait::Abort;
                            }
                            return PushWait::Sleep(Duration::from_millis(250));
                        }
                        let left = this.gap_left();
                        if left.is_zero() {
                            PushWait::Ready
                        } else {
                            PushWait::Sleep(left)
                        }
                    })
                    .unwrap_or(PushWait::Abort);
                match wait {
                    PushWait::Sleep(delay) => cx.background_executor().timer(delay).await,
                    PushWait::Ready => break,
                    PushWait::Abort => return,
                }
            }
            let probe_root = root.clone();
            let live = this
                .update(cx, |this, cx| {
                    this.sync_live_paths(
                        &SyncOptions {
                            automatic: true,
                            ..Default::default()
                        },
                        cx,
                    )
                })
                .unwrap_or_default();
            let (probe, expired) = cx
                .background_spawn(async move { sync::probe(&probe_root, Some(&live)) })
                .await;
            this.update(cx, |this, cx| {
                this.push_waiting = false;
                if matches!(&probe, Ok(probe) if probe.version_known) {
                    this.version_read = Some(Instant::now());
                }
                if expired {
                    super::super::session_changed(cx);
                }
                if this.root.as_deref() != Some(root.as_path()) {
                    return;
                }
                match probe {
                    Ok(probe) if probe.version_known && !probe.changed && !probe.local_changed => {
                        this.local_pending = false;
                    }
                    Ok(probe) => this.sync(
                        SyncOptions {
                            automatic: true,
                            observed_remote_version: probe.remote_version,
                            ..Default::default()
                        },
                        cx,
                    ),
                    // A probe that could not run means a full sync.
                    Err(_) => this.sync(
                        SyncOptions {
                            automatic: true,
                            ..SyncOptions::default()
                        },
                        cx,
                    ),
                }
            })
            .ok();
        }));
    }

    /// The rest of the gap since the last automatic sync.
    pub(super) fn gap_left(&self) -> Duration {
        let gap = if self.channel_live() {
            CHANNEL_SYNC_GAP
        } else {
            MIN_SYNC_GAP
        };
        let gap = self
            .last_auto_sync
            .map(|last| gap.saturating_sub(last.elapsed()))
            .unwrap_or_default();
        let cooling = self
            .rate_limited_until
            .map(|until| until.saturating_duration_since(Instant::now()))
            .unwrap_or_default();
        gap.max(cooling)
    }

    /// The poll's cadence while probes answer with a version.
    fn base_poll(&self) -> Duration {
        if self.channel_live() {
            CHANNEL_POLL
        } else {
            LIVE_POLL
        }
    }

    /// Live mode's poll: the probe every few seconds, the full sync only on
    /// a yes (`overleaf-live-poll.ts`). The first probe also reads the files
    /// here, so work left from before the project opened goes up.
    ///
    /// Off screen the loop rests: no probe until the window is shown again,
    /// which asks at once (as focus does, through `woken`). Without this an
    /// idle window behind others asked Overleaf every 3 s while its channel
    /// was down, for as long as it stayed open. Our own unsent work is the
    /// exception: a sync owed for a failed transfer or a change here keeps
    /// its retries going, so collaborators still get it.
    pub(super) fn live_poll(
        &mut self,
        mut woken: mpsc::UnboundedReceiver<()>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(root) = self.root.clone() else {
            return Task::ready(());
        };
        let mut wait = self.base_poll();
        cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                let (busy, live) = this
                    .update(cx, |this, cx| {
                        let owed = this.transport_retry || this.local_pending;
                        let resting = !this.window_visible && !owed;
                        let live = this.sync_live_paths(
                            &SyncOptions {
                                automatic: true,
                                ..Default::default()
                            },
                            cx,
                        );
                        let not_ready = this.agent_hold_not_ready(cx);
                        if not_ready
                            && this.agent_hold_tracking_failed(cx)
                            && let Some(store) = crate::history::review_mode::store::try_store(cx)
                        {
                            store.update(cx, |st, cx| {
                                st.retry_tracking_if_failed(&root, false, cx);
                            });
                        }
                        (this.syncing || resting || not_ready, live)
                    })
                    .unwrap_or((true, BTreeSet::new()));
                if !busy {
                    let probe_root = root.clone();
                    let local = first;
                    let (probe, expired) = cx
                        .background_spawn(async move {
                            sync::probe(&probe_root, local.then_some(&live))
                        })
                        .await;
                    if probe.is_ok() {
                        first = false;
                    }
                    let next = this.update(cx, |this, cx| {
                        if expired {
                            super::super::session_changed(cx);
                            this.reload_link(cx);
                        }
                        this.poll_answered(probe, local, &mut wait, cx)
                    });
                    if next.is_err() {
                        return;
                    }
                }
                // Asked while that probe ran: it already answered.
                while woken.try_recv().is_ok() {}
                let slept = Instant::now();
                let cadence = this.update(cx, |this, _| this.base_poll()).ok();
                let mut rest = wait;
                loop {
                    let mut timer = cx.background_executor().timer(rest).fuse();
                    futures::select_biased! {
                        _ = timer => {}
                        asked = woken.next() => {
                            if asked.is_none() {
                                return;
                            }
                            break;
                        }
                    }
                    // A push's probe or a sync read Overleaf's version while
                    // this waited: that answered what this probe would ask,
                    // so the wait runs again from it. Without this the poll
                    // asked again seconds after a push's probe had (LEO-14).
                    // Reads before the wait began are this probe's own or
                    // older, so a backoff after a failed probe is kept.
                    let Ok((read, base)) = this.update(cx, |this, _| {
                        (
                            this.version_read.filter(|read| *read > slept),
                            this.base_poll(),
                        )
                    }) else {
                        return;
                    };
                    // The channel came up (or went down) while this waited on
                    // the cadence it had then: the rest of the wait is on the
                    // new one. Without this a poll woken while the channel was
                    // still joining asked once more 3 s on, after it joined.
                    if cadence == Some(wait) && base != wait {
                        wait = base;
                    }
                    let waited = read.map_or_else(|| slept.elapsed(), |read| read.elapsed());
                    match wait.checked_sub(waited) {
                        Some(left) if !left.is_zero() => rest = left,
                        _ => break,
                    }
                }
            }
        })
    }

    /// What a live poll's probe calls for, and how long until the next.
    pub(super) fn poll_answered(
        &mut self,
        probe: Result<lattice_core::overleaf::OverleafProbe, String>,
        local: bool,
        wait: &mut Duration,
        cx: &mut Context<Self>,
    ) {
        let probe = match probe {
            Ok(probe) => Some(probe),
            // A refused probe is a probe without a version: sync on the slow
            // clock, and let the sync count the refusals and report them.
            Err(error)
                if outcome::is_project_refusal(&error)
                    && self.refusals < outcome::REFUSAL_RETRIES =>
            {
                None
            }
            Err(error) => {
                // A 429 means we are asking too often: ease off sharply.
                *wait = if outcome::is_rate_limited(&error) {
                    (*wait * 4).min(Duration::from_secs(300))
                } else {
                    (*wait * 2).clamp(self.base_poll(), Duration::from_secs(60))
                };
                return;
            }
        };
        let version_known = probe.as_ref().is_some_and(|probe| probe.version_known);
        *wait = if version_known {
            self.base_poll()
        } else {
            BLIND_POLL
        };
        if local && probe.as_ref().is_some_and(|probe| probe.local_changed) {
            self.local_pending = true;
        }
        let gap_elapsed = self.gap_left().is_zero();
        let owed = self.transport_retry || self.local_pending;
        let since_last = self.last_auto_sync.map(|last| last.elapsed());
        if owed && gap_elapsed {
            self.retry_owed(cx);
        } else if !version_known {
            // No change signal: sync on a slow clock instead.
            if since_last.is_none_or(|since| since >= BLIND_POLL) {
                self.sync(
                    SyncOptions {
                        automatic: true,
                        ..Default::default()
                    },
                    cx,
                );
            }
        } else if let Some(probe) = probe.filter(|probe| probe.changed && gap_elapsed) {
            self.sync(
                SyncOptions {
                    automatic: true,
                    observed_remote_version: probe.remote_version,
                    ..Default::default()
                },
                cx,
            );
        }
    }

    /// Send the sync that is owed, with the whole-file documents held for it.
    fn retry_owed(&mut self, cx: &mut Context<Self>) {
        // A sync still running would turn this one away: the documents held
        // for it stay held for the next retry.
        if self.syncing {
            return;
        }
        let held = std::mem::take(&mut self.whole_files.boundary);
        self.sync(
            SyncOptions {
                automatic: true,
                include_whole_files: held.clone(),
                ..Default::default()
            },
            cx,
        );
        // Not started (a sync began since the probe): they wait for the
        // next retry rather than being dropped.
        if !self.syncing {
            self.whole_files.boundary.extend(held);
        }
    }

    /// Send what a 429's cool-down holds the moment it is over: left to the
    /// poll, it went at the poll's next turn, up to 45 s later with the
    /// channel up. Only its start and end redraw: the status is a tooltip,
    /// built when it shows, so it reads the seconds left then, and a redraw
    /// each second would run every observer of the bridge for nothing.
    pub(super) fn wait_out_cooldown(&mut self, cx: &mut Context<Self>) -> Task<()> {
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                let left = this
                    .update(cx, |this, _| this.rate_limit_left())
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                if left.is_zero() {
                    break;
                }
                cx.background_executor().timer(left).await;
            }
            this.update(cx, |this, cx| {
                cx.notify();
                let owed = this.transport_retry || this.local_pending;
                if this.mode == OverleafSyncMode::Live && owed && this.gap_left().is_zero() {
                    this.retry_owed(cx);
                }
            })
            .ok();
        })
    }

    /// Manual mode only badges incoming work; a check that cannot run leaves
    /// the badge as it was.
    pub(super) fn badge_poll(&mut self, root: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let probe_root = root.clone();
                let (probe, _) = cx
                    .background_spawn(async move { sync::probe(&probe_root, None) })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if let Ok(probe) = probe
                        && this.remote_changes != probe.changed
                    {
                        this.remote_changes = probe.changed;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(BADGE_POLL).await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boards_sheets_and_decks_are_whole_file_documents() {
        assert!(is_whole_file("figures/plan.excalidraw"));
        assert!(is_whole_file("data.lattice-sheet"));
        assert!(!is_whole_file("main.tex"));
        assert!(!is_whole_file("notes.md"));
    }

    #[test]
    fn a_sync_settles_the_held_files_it_carried() {
        let mut files = WholeFiles {
            deferred: BTreeSet::from(["a.excalidraw".to_string(), "b.excalidraw".to_string()]),
            ..Default::default()
        };
        // `b.excalidraw` was still being edited, so the sync left it alone.
        files.sync_started(&BTreeSet::from(["b.excalidraw".to_string()]));
        files.synced(true);
        assert_eq!(files.deferred, BTreeSet::from(["b.excalidraw".to_string()]));
    }

    #[test]
    fn a_save_during_a_sync_stays_held() {
        let mut files = WholeFiles {
            deferred: BTreeSet::from(["deck.slides".to_string()]),
            ..Default::default()
        };
        files.sync_started(&BTreeSet::new());
        // Saved again, and an outside tool writes a board, while it runs.
        files.saved("deck.slides");
        files.saved("plan.excalidraw");
        files.synced(true);
        assert_eq!(
            files.deferred,
            BTreeSet::from(["deck.slides".to_string(), "plan.excalidraw".to_string()])
        );
    }

    #[test]
    fn a_save_while_the_probe_is_out_stays_held() {
        let mut files = WholeFiles {
            deferred: BTreeSet::from(["a.excalidraw".to_string(), "plan.excalidraw".to_string()]),
            probing: BTreeSet::from(["a.excalidraw".to_string(), "plan.excalidraw".to_string()]),
            ..Default::default()
        };
        files.saved("plan.excalidraw");
        files.probe_ended(true);
        assert_eq!(
            files.deferred,
            BTreeSet::from(["plan.excalidraw".to_string()])
        );
        assert!(files.probing.is_empty());
    }

    #[test]
    fn a_failed_sync_leaves_the_held_files_held() {
        let mut files = WholeFiles {
            deferred: BTreeSet::from(["a.excalidraw".to_string()]),
            ..Default::default()
        };
        files.sync_started(&BTreeSet::new());
        files.synced(false);
        assert_eq!(files.deferred, BTreeSet::from(["a.excalidraw".to_string()]));
    }
}
