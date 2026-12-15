//! What the host does with a server's `workspace/didChangeWatchedFiles`
//! registrations: watch the folders they name and tell the server of changes.

use futures::StreamExt as _;
use gpui::{Context, Task};
use lsp::notification;

use super::{LspHost, State, sent};
use crate::lsp::watch::{Plan, changes_of};

/// Files settle for this long before the server is told, so a build or an
/// environment sync reads as one change.
const WATCH_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// The folders watched for the server's registrations, and the task that
/// tells it what changed there.
pub(super) struct Watching {
    pub(super) _watcher: notify::RecommendedWatcher,
    pub(super) _task: Task<()>,
}

impl LspHost {
    pub(super) fn register(
        &mut self,
        registrations: Vec<lsp::Registration>,
        cx: &mut Context<Self>,
    ) {
        for registration in registrations {
            if registration.method != "workspace/didChangeWatchedFiles" {
                continue;
            }
            let options = registration
                .register_options
                .and_then(|options| {
                    serde_json::from_value::<lsp::DidChangeWatchedFilesRegistrationOptions>(options)
                        .ok()
                })
                .map(|options| options.watchers);
            if let Some(watchers) = options {
                self.registrations.insert(registration.id, watchers);
            }
        }
        self.rewatch(cx);
    }

    pub(super) fn unregister(
        &mut self,
        unregistrations: Vec<lsp::Unregistration>,
        cx: &mut Context<Self>,
    ) {
        for unregistration in unregistrations {
            self.registrations.remove(&unregistration.id);
        }
        self.rewatch(cx);
    }

    /// Watch what the server's registrations name, and tell it of changes
    /// once a burst of them settles.
    pub(super) fn rewatch(&mut self, cx: &mut Context<Self>) {
        self.watching = None;
        let plan = Plan::new(self.registrations.values().flatten(), &self.root);
        if plan.is_empty() {
            return;
        }
        let (events, mut incoming) = futures::channel::mpsc::unbounded();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                events.unbounded_send(event).ok();
            }
        });
        let Ok(mut watcher) = watcher else {
            return;
        };
        for dir in &plan.dirs {
            // A folder that is not there yet (an environment not created) is
            // simply not watched; the server registers again when it is.
            if let Err(error) =
                notify::Watcher::watch(&mut watcher, dir, notify::RecursiveMode::Recursive)
            {
                log::debug!("not watching {}: {error}", dir.display());
            }
        }
        let task = cx.spawn(async move |this, cx| {
            while let Some(first) = incoming.next().await {
                let mut batch = vec![first];
                cx.background_executor().timer(WATCH_SETTLE).await;
                while let Ok(event) = incoming.try_recv() {
                    batch.push(event);
                }
                let mut told: Vec<lsp::FileEvent> = Vec::new();
                for (path, change) in batch.iter().flat_map(changes_of) {
                    if let Some(event) = plan.event(&path, change) {
                        told.retain(|known| known.uri != event.uri);
                        told.push(event);
                    }
                }
                if told.is_empty() {
                    continue;
                }
                this.update(cx, |this, _| this.tell_changed(told)).ok();
            }
        });
        self.watching = Some(Watching {
            _watcher: watcher,
            _task: task,
        });
    }

    pub(super) fn tell_changed(&mut self, changes: Vec<lsp::FileEvent>) {
        if let State::Running(running, _) = &self.state {
            sent(
                &running.dead,
                running
                    .server
                    .notify::<notification::DidChangeWatchedFiles>(
                        lsp::DidChangeWatchedFilesParams { changes },
                    ),
            );
        }
    }

    /// What a server registered goes with it: a new one registers again.
    pub(super) fn forget_watches(&mut self) {
        self.registrations.clear();
        self.watching = None;
    }
}
