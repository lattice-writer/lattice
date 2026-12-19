//! The Browser panel (`gpui/docs/browser.md`): web pages the writer follows a
//! link to or types into its address field, docked in the window as one of
//! its panels, in an island made for outside pages ([`Island::web`]) under a
//! bar of its own ([`bar`]). Its pages keep their website data in the
//! panel's own store ([`store`]), on macOS.
//!
//! The panel shows what it is sent ([`BrowserPanel::load`]) and what its
//! address field opens ([`address`]); the window decides which links come
//! here (`shell/browser_flow.rs`) and opens what the panel hands it
//! ([`BrowserPanelEvent`]) with the system.

mod address;
mod bar;
pub mod store;

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Window, actions, div, px,
};
use gpui_kit::component::{
    dock::{BasePanel, Panel, PanelEvent},
    input::{InputEvent, InputState},
};
use lattice_i18n::t;
#[cfg(target_os = "macos")]
use lattice_ui::components::ToastLevel;
use lattice_ui::{ActiveLattice as _, Icon, TextRole, TextRoleStyle as _};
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
}

pub struct BrowserPanel {
    focus_handle: FocusHandle,
    island: Entity<Island>,
    /// The bar's address field: the page's address, until the writer types
    /// an address or words to search for in it.
    address: Entity<InputState>,
    address_focus: FocusHandle,
    /// The address the field was last given, so text that differs from it
    /// is the writer's own.
    shown: String,
    /// Whether the panel has been sent a page. Until it has, it draws no
    /// page, so no web view is built to show nothing.
    has_page: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for BrowserPanel {}
impl EventEmitter<BrowserPanelEvent> for BrowserPanel {}

impl BrowserPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = WebPage {
            store: Some(store::identifier(cx)),
        };
        let island = cx.new(|cx| Island::web("browser", page, |palette| palette.panel, window, cx));
        let address = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("Search with Google or enter an address"))
        });
        let address_focus = address.read(cx).focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&island, window, Self::on_page),
            cx.subscribe_in(&address, window, Self::on_address),
        ];
        Self {
            focus_handle: cx.focus_handle(),
            island,
            address,
            address_focus,
            shown: String::new(),
            has_page: false,
            _subscriptions: subscriptions,
        }
    }

    fn on_page(
        &mut self,
        _: &Entity<Island>,
        event: &WebEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            WebEvent::Changed => {
                self.show_address(window, cx);
                cx.notify();
            }
            WebEvent::HandOff(link) => cx.emit(BrowserPanelEvent::HandOff(link.clone())),
            WebEvent::Saved(path) => cx.emit(BrowserPanelEvent::Saved(path.clone())),
            WebEvent::NotSaved(path) => cx.emit(BrowserPanelEvent::NotSaved(path.clone())),
        }
    }

    fn on_address(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => {
                let typed = self.address.read(cx).value().to_string();
                self.open_typed(&typed, window, cx);
            }
            // As a browser's address bar does, a press in the field selects
            // the address, so what the writer types replaces it.
            InputEvent::Focus => {
                self.address
                    .update(cx, |field, cx| field.select_all(window, cx));
            }
            // Left without Return: the page's address again.
            InputEvent::Blur => self.show_address(window, cx),
            _ => {}
        }
    }

    /// Show `address` (an `http` or `https` one; anything else is refused).
    pub fn load(&mut self, address: &str, cx: &mut Context<Self>) -> bool {
        let loaded = self
            .island
            .update(cx, |island, cx| island.load(address, cx));
        self.has_page |= loaded;
        loaded
    }

    /// Open `typed` as Return in the address field does: the address it
    /// reads as, else a Google search for it ([`address::address_for`]);
    /// blank text opens nothing. The keyboard goes back to the panel, and
    /// the field, let go, shows the page's address.
    fn open_typed(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(address) = address::address_for(typed) else {
            return;
        };
        if self.load(&address, cx) {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// Escape in the address field: drop what was typed and give the
    /// keyboard back to the panel, which shows the page's address again.
    fn leave_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.show_address(window, cx);
    }

    /// Show the page's address in the field, unless the writer is typing
    /// there: a page that moves on mid-typing leaves the typed text alone.
    fn show_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typing =
            self.address_focus.is_focused(window) && self.address.read(cx).value() != self.shown;
        if typing {
            return;
        }
        let shown = self.state(cx).address.unwrap_or_default();
        if self.address.read(cx).value() != shown {
            self.address
                .update(cx, |field, cx| field.set_value(shown.clone(), window, cx));
        }
        self.shown = shown;
    }

    /// Give the address field the keyboard when the panel has no page yet,
    /// as a browser's new tab does; a panel showing a page leaves the
    /// keyboard where it is.
    pub(crate) fn focus_address_if_empty(&self, window: &mut Window, cx: &mut App) {
        if self.has_page {
            return;
        }
        let field = self.address.clone();
        // Deferred, as the terminal's keyboard is (`focus_terminal`): the
        // panel just brought on screen is laid out by then.
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    /// Whether the keyboard is anywhere in the panel: its field or its page.
    pub(crate) fn holds_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The address field, for the scripted runs.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn address_field(&self) -> &Entity<InputState> {
        &self.address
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
    /// The address field until the panel has a page, so a panel brought
    /// forward empty (its tab pressed) takes typing there.
    fn focus_handle(&self, _: &App) -> FocusHandle {
        if self.has_page {
            self.focus_handle.clone()
        } else {
            self.address_focus.clone()
        }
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
        let content = if self.has_page {
            self.island.clone().into_any_element()
        } else {
            empty_note(cx)
        };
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
                    .child(content),
            )
    }
}

/// What the panel shows before its first page: what its address field does.
fn empty_note(cx: &App) -> AnyElement {
    let palette = cx.palette();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .px(px(24.))
        .text_center()
        .text_role(TextRole::Caption, cx)
        .text_color(palette.text_secondary)
        .child(Icon::GLOBE.element(px(28.), palette.text_secondary))
        .child(t!(
            "Type an address or words to search for above, then press Return."
        ))
        .into_any_element()
}
