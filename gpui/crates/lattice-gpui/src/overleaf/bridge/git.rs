//! A project that syncs through Overleaf's git bridge (`overleaf::git_sync`)
//! rather than its web API. Git has no live channel, so there is no live
//! editing, no Overleaf comments, review, chat or presence, and nothing
//! syncs on its own: the project behaves as manual mode does, whatever the
//! shared setting says, and syncs straight away when asked, since git
//! itself is the review. The writer commits their own work; a sync never
//! does, and records no version of its own.
//!
//! A merge a sync stopped on blocks every later sync until it is finished or
//! cancelled, so its notice stays up, offering both, until one of them
//! succeeds.

use lattice_core::overleaf::SyncVia;
use lattice_i18n::join_list;

use crate::leave::permit_or_say;

use super::*;

/// The notice an open merge keeps up: a later sync's word on the merge
/// replaces the earlier.
const MERGE_KEY: &str = "overleaf-git-merge";

impl SyncOptions {
    /// What the sync is called in the log and in a failure's title:
    /// finishing a merge reports as itself, so a refusal reads "Finish merge
    /// failed".
    pub(super) fn action(&self) -> &'static str {
        if self.finish_merge {
            t!("Finish merge")
        } else {
            t!("Sync")
        }
    }
}

impl OverleafBridge {
    /// The project's link syncs through git (Settings › Overleaf).
    pub fn git_sync(&self) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.link.sync_via == SyncVia::Git)
    }

    /// The project is linked, and its channel carries Overleaf's comments,
    /// review, chat and presence: not one that syncs through git, which
    /// opens no channel, so its notes stay local annotations.
    pub fn collaborates(&self) -> bool {
        self.link().is_some() && !self.git_sync()
    }

    /// The sync mode in effect: the shared setting, except for git, which
    /// syncs only when asked.
    pub(super) fn wanted_mode(&self, cx: &App) -> OverleafSyncMode {
        if self.git_sync() {
            OverleafSyncMode::Manual
        } else {
            crate::settings::get(cx).overleaf_sync_mode
        }
    }

    /// Leave the channel, and with it the documents and presence it carried.
    pub(super) fn leave_channel(&mut self, cx: &mut Context<Self>) {
        self.channel_task = None;
        self.channel_retry = None;
        self.channel = ChannelStatus::Off;
        self.channel_detail = None;
        // Closing the project: what is unanswered syncs when it opens again.
        self.documents_dropped(false, cx);
        self.client = None;
        self.presence_dropped(cx);
    }

    /// Switch how the project's files travel (Settings › Overleaf). The link
    /// is read again afterwards, which leaves the channel for git or joins
    /// it for the web sync; the answer says whether the switch was saved.
    pub fn set_sync_via(
        &mut self,
        via: SyncVia,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (sender, receiver) = oneshot::channel();
        let Some(root) = self.root.clone().filter(|_| self.linked()) else {
            sender
                .send(Err(t!(
                    "Open the linked Overleaf project before changing how it syncs."
                )
                .to_string()))
                .ok();
            return receiver;
        };
        let run = cx.background_spawn(async move { sync::set_sync_via(&root, via) });
        cx.spawn(async move |this, cx| {
            let result = run.await;
            this.update(cx, |this, cx| {
                if result.is_ok() {
                    this.review_reset();
                    this.chat_reset();
                    notices::dismiss(MERGE_KEY, cx);
                    this.reload_link(cx);
                }
            })
            .ok();
            sender.send(result).ok();
        })
        .detach();
        receiver
    }

    /// Say that a git sync left a merge with Overleaf open, and offer the
    /// two ways out, or take the offer down once no merge is open. Files
    /// still marked up are named; a file git cannot mark up (a figure, a
    /// PDF) kept this Mac's version, which finishing the merge keeps.
    pub(super) fn report_merge(&self, result: &OverleafSyncResult, cx: &mut Context<Self>) {
        if !result.merge_open {
            if self.git_sync() {
                notices::dismiss(MERGE_KEY, cx);
            }
            return;
        }
        let marked: Vec<&str> = result
            .conflicts
            .iter()
            .filter(|conflict| conflict.markers)
            .map(|conflict| conflict.path.as_str())
            .collect();
        let detail = if marked.is_empty() {
            t!(
                "Every marked spot is resolved. Finish the merge to send it up, or cancel it to put the project back as it was before this sync."
            )
            .to_string()
        } else {
            t!(
                "Resolve the marked spots in {files}, then finish the merge to send it up. Cancel puts the project back as it was before this sync.",
                files = &join_list(&marked)
            )
        };
        let this = cx.entity().downgrade();
        let ask = move |event: fn() -> OverleafBridgeEvent| {
            let this = this.clone();
            move |_: &mut gpui::Window, cx: &mut App| {
                this.update(cx, |_, cx| cx.emit(event())).ok();
            }
        };
        notices::show(
            Notice::new(
                ToastLevel::Warning,
                t!("A merge with Overleaf is waiting on you"),
            )
            .detail(detail)
            .key(MERGE_KEY)
            .persistent()
            .action(
                NoticeAction::new(t!("Finish merge"), ask(|| OverleafBridgeEvent::FinishMerge))
                    .keep_open(),
            )
            .action(
                NoticeAction::new(t!("Cancel merge"), ask(|| OverleafBridgeEvent::CancelMerge))
                    .keep_open(),
            ),
            cx,
        );
    }

    /// Cancel the merge a git sync stopped on (the window saved its editors
    /// first, so no stale buffer writes the merge's text back over the
    /// restored files, which reach the editors through the watcher).
    pub fn cancel_merge(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.syncing || !self.git_sync() {
            return;
        }
        let project = root.clone();
        let Some(permit) = permit_or_say(&root, move |file| file.starts_with(&project), cx) else {
            return;
        };
        let run = cx.background_spawn({
            let root = root.clone();
            async move { sync::abort_merge(&permit, &root) }
        });
        cx.spawn(async move |this, cx| {
            let result = run.await;
            this.update(cx, |this, cx| {
                if !this.is_current(&root) {
                    return;
                }
                match result {
                    Ok(()) => {
                        notices::dismiss(MERGE_KEY, cx);
                        notices::show(
                            Notice::new(ToastLevel::Success, t!("Merge with Overleaf cancelled"))
                                .key(SYNC_KEY),
                            cx,
                        );
                        cx.emit(OverleafBridgeEvent::Incoming);
                    }
                    Err(error) => notices::error(
                        t!("{action} failed", action = t!("Cancel merge")),
                        error,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }
}
