//! A hidden page owes the host something until it has answered: the edits it
//! writes on `doc:flush`, a deck's uncommitted edit, the Agent's call in
//! flight. The island is held out of the recency trim (`Island::hold_hibernation`)
//! for as long as any is owed, and trimmed again when the last is paid.

use std::time::Duration;

use gpui::Context;

use super::StructuredDocument;

/// The longest a page is given to answer `doc:flush` before it is trimmed
/// anyway, so a page that never answers does not stay built forever.
const FLUSH_WAIT: Duration = Duration::from_secs(5);

impl StructuredDocument {
    /// The page was asked to flush on being hidden: hold it until it says so.
    pub(super) fn owe_flush(&mut self, cx: &mut Context<Self>) {
        self.flush_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLUSH_WAIT).await;
            this.update(cx, |this, cx| this.flushed(cx)).ok();
        }));
        self.sync_hold(cx);
    }

    /// The page answered `doc:flush` (or the wait ran out).
    pub(super) fn flushed(&mut self, cx: &mut Context<Self>) {
        self.flush_wait = None;
        self.sync_hold(cx);
    }

    /// Hold the island while the page owes anything; let it go when not.
    pub(super) fn sync_hold(&mut self, cx: &mut Context<Self>) {
        let owes =
            self.flush_wait.is_some() || self.deck_pending_edits() || self.agent_calls.in_flight();
        if let Some(island) = &self.island {
            island.update(cx, |island, cx| island.hold_hibernation(owes, cx));
        }
    }
}
