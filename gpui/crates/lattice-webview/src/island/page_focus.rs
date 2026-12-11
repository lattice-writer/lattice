//! The page's keyboard focus, as AppKit and GPUI each hold it.
//!
//! Giving the page the keyboard back from the host: after a window dialog
//! the page asked for (the Visual view's Wrap in environment… and Rename the
//! environment), the page's editor takes it again, as the Tauri app's
//! canvas focuses its editor once it applies the dialog's edit. A GPUI
//! focus alone leaves AppKit's first responder on GPUI's view, so the
//! page's own keys would never reach it.

use gpui::{App, Context, Focusable as _, Window};
use serde_json::json;

use super::{Island, IslandEvent};
use crate::{bridge::Outbound, keys, native::native_page_focused};

impl Island {
    /// Give the page AppKit's first responder and GPUI's focus.
    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(webview) = &self.webview else {
            return;
        };
        if let Err(error) = webview.read(cx).raw().focus() {
            log::warn!("{}: focus: {error}", self.config.name);
            return;
        }
        self.set_page_focused(true, window, cx);
    }

    /// Whether the page holds the window's keyboard, as the platform says;
    /// `None` where it cannot say.
    pub(super) fn native_focus(&self, cx: &App) -> Option<bool> {
        let webview = self.webview.as_ref()?;
        native_page_focused(webview.read(cx))
    }

    /// The page took or gave up the keyboard: GPUI's focus moves to the
    /// island with it, so the app's key context is the island's, and the
    /// page learns which of the keys typed in it are the app's.
    pub(super) fn set_page_focused(
        &mut self,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.page_focused != focused;
        self.page_focused = focused;
        if focused && let Some(webview) = &self.webview {
            let handle = webview.read(cx).focus_handle(cx);
            if !handle.is_focused(window) {
                window.focus(&handle, cx);
            }
            // A sandboxed page is told no shortcuts: it hands none back.
            if self.config.sandbox.is_some() {
                if changed {
                    cx.emit(IslandEvent::Focus(focused));
                }
                return;
            }
            // The island is the focused node now, so the key context stack
            // is the one its keys resolve in.
            // Sent on every focus: a page built again after a hibernation
            // starts without it, and the keymap may have changed meanwhile.
            let relay: Vec<String> = keys::relay_set(&window.context_stack(), cx)
                .into_iter()
                .collect();
            self.deliver(Outbound::event("host:relay", json!(relay)));
            self.stats.relay = relay;
        }
        if changed {
            cx.emit(IslandEvent::Focus(focused));
        }
    }

    /// Hand AppKit's first responder back to GPUI when GPUI's focus is no
    /// longer the page's but the page still has the keyboard.
    pub(super) fn sync_native_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(webview) = &self.webview else {
            return;
        };
        let handle = webview.read(cx).focus_handle(cx);
        if self.page_focused && !handle.is_focused(window) {
            // Only while the page's view still has it: another page's view
            // that has just taken it (a click from the Agent's composer into
            // the HTML preview) keeps it, or GPUI would show the preview
            // focused while its keys went to GPUI's view.
            if self.native_focus(cx) != Some(false)
                && let Err(error) = webview.read(cx).focus_parent()
            {
                log::warn!("{}: focus_parent: {error}", self.config.name);
            }
            self.page_focused = false;
        }
    }
}
