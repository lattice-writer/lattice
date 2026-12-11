//! How long a hidden page is kept before it is torn down, and the teardown
//! itself ([`Island::hibernate`]); see the module docs of `island.rs`.

use std::time::Duration;

use gpui::{App, Context};

use super::{Island, IslandConfig, IslandEvent, IslandState};
use crate::registry::Registry;

impl Island {
    /// Keep a hidden page this long before tearing it down, rather than
    /// [`HIBERNATE_AFTER`]: a page that is slow to build again.
    pub fn set_hibernate_after(&mut self, after: Duration) {
        self.hibernate_after = after;
    }

    /// How long this island keeps a hidden page.
    pub fn hibernate_after(&self) -> Duration {
        self.hibernate_after
    }

    /// What [`crate::prewarm`] builds a page ahead from, while this island
    /// has no page and its config asks for one: its first show then takes
    /// the page already loaded. Handed out rather than built here, since the
    /// build needs the app while the island is being read.
    pub fn ahead_config(&self) -> Option<IslandConfig> {
        (self.webview.is_none() && self.config.prewarm).then(|| self.config.clone())
    }

    /// Only the [`KEEP_HIDDEN`] most recently hidden pages of islands with
    /// this set stay built; the rest hibernate at once, before their timer.
    /// A webview costs memory, and a window with many documents open would
    /// hold one per tab for the whole hidden period.
    pub fn keep_recent(&mut self, keep: bool) {
        self.keep_recent = keep;
    }

    /// Keep the page while hidden, or let it hibernate again: the owner's
    /// page is doing work the window needs (the Agent's running turn).
    pub fn hold_hibernation(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.hibernation_held == held {
            return;
        }
        self.hibernation_held = held;
        if held {
            self.hibernation = None;
        } else if !self.active && self.webview.is_some() {
            self.schedule_hibernation(cx);
            if self.keep_recent {
                App::defer(cx, Registry::trim_hidden);
            }
        }
    }

    /// Tear the page down now rather than after the hidden period; for the
    /// scripted checks and the recency trim ([`Island::keep_recent`]).
    pub fn hibernate(&mut self, cx: &mut Context<Self>) {
        if self.active || self.webview.is_none() || !self.config.hibernates || self.hibernation_held
        {
            return;
        }
        self.webview = None;
        if let Some(above) = self.above.take() {
            above.remove(cx);
        }
        self.handle = None;
        self._inbox = None;
        self._keyboard = None;
        self._drawn_poll = None;
        self._webview_subscriptions.clear();
        self.page_ready = false;
        self.page_focused = false;
        self.revealed = false;
        self.queue.clear();
        self.served.grants.borrow_mut().clear();
        self.state = IslandState::Hibernated;
        self.stats.hibernations += 1;
        log::debug!("{}: hibernated", self.config.name);
        cx.emit(IslandEvent::Hibernated);
        cx.notify();
    }

    pub(super) fn schedule_hibernation(&mut self, cx: &mut Context<Self>) {
        if !self.config.hibernates || self.hibernation_held {
            return;
        }
        let after = Registry::hibernate_after(cx).unwrap_or(self.hibernate_after);
        self.hibernation = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| {
                if !this.active {
                    this.hibernate(cx);
                }
            })
            .ok();
        }));
    }
}
