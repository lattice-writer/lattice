//! The Browser panel's address field (`browser_panel/address.rs`), end to
//! end (`super`): the panel before any page, and an address typed on one.
//! Which text reads as an address and which as a search is the unit
//! tests', so these steps open no search page.

use std::time::Duration;

use anyhow::Result;
use gpui::{App, AsyncApp, Entity, Focusable as _, Keystroke};
use serde_json::json;

use super::{super::Steps, site::Site};
use crate::{
    browser_panel::{BrowserPanel, ToggleBrowserPanel},
    scenario::Run,
    shell::browser_flow::VIEW,
};

impl Run {
    /// The panel before any page: the toggle brings it on screen with no
    /// page drawn, a note saying what its address field does and the
    /// keyboard in that field; toggled off, it gives the keyboard to the
    /// document in front, and the first link below finds it closed.
    pub(super) async fn browser_empty(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        panel: &Entity<BrowserPanel>,
    ) -> Result<()> {
        self.with_window(cx, |_, window, cx| {
            window.dispatch_action(Box::new(ToggleBrowserPanel), cx)
        })?;
        let shown = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        let typing = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                self.browser_typing(panel, cx)
            })
            .await;
        self.settle_workspace(cx).await?;
        let (address, typed, drawn) = cx.update(|cx| {
            let panel = panel.read(cx);
            (
                panel.state(cx).address,
                panel.address_field().read(cx).value().to_string(),
                panel.island().read(cx).native_visible(cx),
            )
        });
        self.browser_shot(cx, "browser-empty").await?;
        self.with_window(cx, |_, window, cx| {
            window.dispatch_action(Box::new(ToggleBrowserPanel), cx)
        })?;
        let hidden = self
            .wait_for(cx, Duration::from_secs(3), |shell, cx| {
                !shell.read(cx).view_on_screen(VIEW, cx)
            })
            .await;
        let let_go = cx.update(|cx| !self.browser_typing(panel, cx));
        steps.check(
            "the Browser panel toggled on before any page draws no page and holds the keyboard in its empty address field, and toggled off gives the keyboard back",
            shown && typing && address.is_none() && typed.is_empty() && !drawn && hidden && let_go,
            json!({ "shown": shown, "typing": typing, "address": address, "typed": typed, "page_drawn": drawn, "hidden": hidden, "let_go": let_go }),
        );
        Ok(())
    }

    /// The address field on a page: it shows the page's address, Escape
    /// drops what the writer typed there, and an address typed without its
    /// scheme opens on Return over `http`, as a local one does, with the
    /// keyboard back on the page.
    pub(super) async fn browser_typed_address(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        site: &Site,
        panel: &Entity<BrowserPanel>,
    ) -> Result<()> {
        let field = cx.update(|cx| panel.read(cx).address_field().clone());
        let paper = site.url("/paper");
        let showing = cx.update(|cx| field.read(cx).value().to_string());

        // The writer presses in the field and types, then thinks better of it.
        self.with_window(cx, |_, window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            self.browser_typing(panel, cx)
        })
        .await;
        self.with_window(cx, |_, window, cx| {
            field.update(cx, |field, cx| field.set_value("attention is", window, cx))
        })?;
        self.browser_key(cx, "escape")?;
        let escaped = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                !self.browser_typing(panel, cx) && field.read(cx).value() == paper.as_str()
            })
            .await;
        let after_escape = cx.update(|cx| field.read(cx).value().to_string());

        // Then types the test site's address without its scheme.
        let typed = site.url("/typed");
        let bare = typed.trim_start_matches("http://").to_string();
        self.with_window(cx, |_, window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx))
        })?;
        self.wait_for(cx, Duration::from_secs(3), |_, cx| {
            self.browser_typing(panel, cx)
        })
        .await;
        self.with_window(cx, |_, window, cx| {
            field.update(cx, |field, cx| field.set_value(bare.clone(), window, cx))
        })?;
        self.browser_key(cx, "enter")?;
        let page = self.browser_page(cx, panel, "Typed").await;
        let shown = self
            .wait_for(cx, Duration::from_secs(3), |_, cx| {
                field.read(cx).value() == typed.as_str()
            })
            .await;
        let let_go = cx.update(|cx| !self.browser_typing(panel, cx));
        self.browser_shot(cx, "browser-typed").await?;
        steps.check(
            "the address field shows the page's address, Escape drops what was typed there, and an address typed without its scheme opens on Return, the keyboard back with the page",
            showing == paper
                && escaped
                && page["title"] == "Typed"
                && page["address"] == typed.as_str()
                && shown
                && let_go,
            json!({ "showing": showing, "after_escape": after_escape, "typed": bare, "page": page, "shown": shown, "let_go": let_go }),
        );
        Ok(())
    }

    /// Whether the Browser panel's address field holds the keyboard.
    fn browser_typing(&self, panel: &Entity<BrowserPanel>, cx: &mut App) -> bool {
        let field = panel.read(cx).address_field().clone();
        self.window
            .update(cx, |_, window, cx| {
                field.read(cx).focus_handle(cx).is_focused(window)
            })
            .unwrap_or(false)
    }

    /// `keys` pressed in the window, as the keyboard sends them.
    fn browser_key(&self, cx: &mut AsyncApp, keys: &'static str) -> Result<()> {
        let keystroke = Keystroke::parse(keys).map_err(|error| anyhow::anyhow!("{error}"))?;
        self.with_window(cx, move |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
    }
}
