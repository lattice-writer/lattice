//! The Browser panel (`gpui/docs/browser.md`): web pages the Agent opens,
//! docked in the window as one of its panels, in an island made for outside
//! pages ([`Island::web`]) under a bar of its own ([`bar`]). Its pages keep
//! their website data in the panel's own store ([`store`]), on macOS.
//!
//! The panel shows what it is sent ([`BrowserPanel::load`]); the window
//! decides which links come here (`shell/browser_flow.rs`) and opens what
//! the panel hands it ([`BrowserPanelEvent`]) with the system.

mod bar;
pub mod store;

use std::path::PathBuf;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Window, actions, div,
};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use lattice_i18n::t;
use lattice_ui::ActiveLattice as _;
#[cfg(target_os = "macos")]
use lattice_ui::components::ToastLevel;
use lattice_webview::{Island, WebEvent, WebPage, WebState};

#[cfg(target_os = "macos")]
use crate::notices::{self, Notice};

actions!(
    lattice,
    [
        /// Show or hide the Browser panel (macOS).
        ToggleBrowserPanel,
    ]
);

/// What the panel asks of its window.
#[derive(Clone, Debug)]
pub enum BrowserPanelEvent {
    /// Open the page's own address in the default browser (the bar's Open
    /// in Default Browser).
    OpenElsewhere(String),
    /// The page asks for a link to another app (`mailto:`), which it may
    /// follow without the writer's click: ask before the system opens it.
    HandOff(String),
    /// A download from the page was saved here.
    Saved(PathBuf),
    /// A download from the page could not be saved here.
    NotSaved(PathBuf),
    /// The bar's Close.
    Close,
}

pub struct BrowserPanel {
    focus_handle: FocusHandle,
    island: Entity<Island>,
    _island_events: Subscription,
}

impl EventEmitter<PanelEvent> for BrowserPanel {}
impl EventEmitter<BrowserPanelEvent> for BrowserPanel {}

impl BrowserPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = WebPage {
            store: Some(store::identifier(cx)),
        };
        let island = cx.new(|cx| Island::web("browser", page, |palette| palette.panel, window, cx));
        let _island_events = cx.subscribe(&island, |_, _, event: &WebEvent, cx| match event {
            WebEvent::Changed => cx.notify(),
            WebEvent::HandOff(address) => cx.emit(BrowserPanelEvent::HandOff(address.clone())),
            WebEvent::Saved(path) => cx.emit(BrowserPanelEvent::Saved(path.clone())),
            WebEvent::NotSaved(path) => cx.emit(BrowserPanelEvent::NotSaved(path.clone())),
        });
        Self {
            focus_handle: cx.focus_handle(),
            island,
            _island_events,
        }
    }

    /// Show `address` (an `http` or `https` one; anything else is refused).
    pub fn load(&mut self, address: &str, cx: &mut Context<Self>) -> bool {
        self.island
            .update(cx, |island, cx| island.load(address, cx))
    }

    /// The page's address and where its history can go.
    pub fn state(&self, cx: &App) -> WebState {
        self.island.read(cx).web_state(cx)
    }

    /// The page's island, for the scripted runs.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn island(&self) -> &Entity<Island> {
        &self.island
    }

    pub(crate) fn step_history(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.island
            .update(cx, |island, cx| island.step_history(forward, cx));
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.island.update(cx, |island, cx| island.reload(cx));
    }
}

/// Settings › Agent › Display › Website data's Clear Website Data: empty
/// the panel's store, so every window's panel loads its page again signed
/// out, and say so.
#[cfg(target_os = "macos")]
pub fn clear_website_data(cx: &mut App) {
    lattice_webview::clear_web_data(store::identifier(cx), cx, |cleared, cx| {
        if cleared {
            notices::show(
                Notice::new(ToastLevel::Success, t!("Website data cleared"))
                    .source(t!("Browser"))
                    .key("browser-data-cleared"),
                cx,
            );
        } else {
            notices::warning(t!("Couldn’t clear the Browser’s website data"), cx);
        }
    });
}

impl Focusable for BrowserPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for BrowserPanel {
    fn panel_name(&self) -> &'static str {
        "BrowserPanel"
    }

    fn closable(&self, _: &App) -> bool {
        true
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.island
            .update(cx, |island, cx| island.set_active(active, cx));
    }

    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.island
            .update(cx, |island, cx| island.set_active(false, cx));
    }
}

impl Panel for BrowserPanel {
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(t!("Browser").into())
    }

    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SharedString::from(t!("Browser"))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for BrowserPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let state = self.state(cx);
        let bar = self.bar(&state, cx);
        div()
            .id("browser-panel")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.panel)
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(self.island.clone()),
            )
    }
}
