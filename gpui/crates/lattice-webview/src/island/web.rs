//! Islands for outside pages: a web view showing websites rather than one of
//! Lattice's own pages ([`Island::web`]), for the Browser panel
//! (`gpui/docs/browser.md`).
//!
//! An outside page gets nothing of Lattice: no bridge, IPC handler, island
//! protocol, locale, sandbox or probe script, and the host posts it nothing
//! (`Island::deliver`). Only `http` and `https` load in it ([`link_kind`]).
//! A link to another app's scheme goes to the owner, which asks the writer
//! before handing it to the system ([`WebEvent::HandOff`]); a download is
//! saved in the Downloads folder with the page's own sign-ins
//! ([`WebEvent::Saved`]). Either goes at most once a second, so a page
//! cannot flood the writer with them; a popup loads in the same page
//! instead of a window. The page keeps its cookies and storage in the
//! website data store [`WebPage::store`] names, apart from every other web
//! view's, which keep nothing.
//!
//! With no bridge the page never says it is ready: the island counts it
//! ready, and emits [`IslandEvent::Ready`], once its first load commits.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, Context, EventEmitter, Hsla, SharedString, Task, WeakEntity, Window};
use gpui_webview::WebView;

use super::{
    Island, IslandConfig, IslandEvent, IslandState,
    build::{PendingWebView, grounded},
};
use crate::{
    native::{lab_ignore_occlusion, leave_typed_text_alone},
    protocol::{self, Bundle},
    registry::Registry,
    theme::IslandTheme,
};

#[cfg(target_os = "macos")]
mod macos;

/// The least time between two hand-offs to the system.
const HAND_OFF_GAP: Duration = Duration::from_secs(1);
/// How long after a step in its history the page's address is read again:
/// a step within one document (a page's own route) commits no load.
const STEP_SETTLE: Duration = Duration::from_millis(300);

/// What an outside page's island is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WebPage {
    /// The WebKit website data store its pages keep cookies, storage and
    /// caches in, by identifier (macOS 14). `None`, and every platform but
    /// macOS, keeps nothing past the page.
    pub store: Option<[u8; 16]>,
}

/// Where an outside page is, for its owner's bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebState {
    /// The page's `http` or `https` address; `None` before the first.
    pub address: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// What an outside page's island tells its owner, beside [`IslandEvent`].
#[derive(Clone, Debug)]
pub enum WebEvent {
    /// The page's address or history may have moved: read
    /// [`Island::web_state`].
    Changed,
    /// A link to another app's scheme (`mailto:`) for the system's handler.
    /// A page can follow one without the writer's click (a script or a
    /// frame), and the handler says nothing of that, so the owner asks the
    /// writer first.
    HandOff(String),
    /// WebKit saved a download from the page here, in the Downloads folder.
    Saved(PathBuf),
    /// WebKit could not finish saving a download from the page here.
    NotSaved(PathBuf),
}

/// How an outside page treats an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// `http` or `https`: loads in the page, and is the only kind the panel
    /// is sent.
    Web,
    /// `about:`, `data:` and `blob:`: what a page builds for its own frames,
    /// loaded where the page puts it, never opened as a link.
    Inline,
    /// Another app's scheme (`mailto:`): handed to the system.
    Elsewhere,
    /// Never loaded or handed on: a file on this computer, Lattice's own
    /// island protocol, a script, or no scheme at all.
    Refused,
}

/// How an outside page treats `address`.
pub fn link_kind(address: &str) -> LinkKind {
    let Some((scheme, _)) = address.split_once(':') else {
        return LinkKind::Refused;
    };
    let well_formed = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !well_formed {
        return LinkKind::Refused;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => LinkKind::Web,
        "about" | "data" | "blob" => LinkKind::Inline,
        "file" | "javascript" | "vbscript" => LinkKind::Refused,
        scheme if scheme == protocol::SCHEME => LinkKind::Refused,
        _ => LinkKind::Elsewhere,
    }
}

/// What the web view's handlers tell the island, from WebKit's callbacks.
enum Signal {
    /// A load committed or finished, at this address.
    Loaded(String),
    /// The page's title changed, as a page's own route does.
    Moved,
    /// A popup's address, to load in the page itself.
    Open(String),
    HandOff(String),
    Saved(PathBuf),
    NotSaved(PathBuf),
}

/// When the page last handed a link on or started a download, shared by
/// every handler that can: the popup handler must be `Send` and `Sync`.
#[derive(Clone, Default)]
struct HandOffGate(Arc<Mutex<Option<Instant>>>);

impl HandOffGate {
    /// Whether a hand-off may go now, counting it if so.
    fn pass(&self, address: &str) -> bool {
        let Ok(mut last) = self.0.lock() else {
            return false;
        };
        let now = Instant::now();
        if last.is_some_and(|at| now.duration_since(at) < HAND_OFF_GAP) {
            log::warn!("outside page: refused {address:?}, too soon after the last hand-off");
            return false;
        }
        *last = Some(now);
        true
    }
}

/// What WebKit says of a page's history.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct History {
    address: Option<String>,
    back: bool,
    forward: bool,
}

#[cfg(target_os = "macos")]
fn history(webview: &WebView) -> Option<History> {
    Some(macos::history(webview))
}

/// Wry reports no history on the other platforms.
#[cfg(not(target_os = "macos"))]
fn history(_: &WebView) -> Option<History> {
    None
}

/// An outside page's island's own state ([`Island`]'s `browsing`).
#[derive(Default)]
pub(super) struct Browsing {
    /// Set only on an outside page's island ([`Island::web`]).
    pub(super) page: Option<WebPage>,
    /// The last web address the page showed or was sent, which a page built
    /// again after hibernating opens at.
    address: Option<String>,
    _signals: Option<Task<()>>,
    _settle: Option<Task<()>>,
}

impl Island {
    /// An island for outside pages, keeping their website data in
    /// `page.store`, its ground `ground` in the theme of the moment. It
    /// shows nothing until it is sent an address ([`Island::load`]).
    pub fn web(
        name: impl Into<SharedString>,
        page: WebPage,
        ground: fn(&lattice_ui::Palette) -> Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = IslandConfig {
            name: name.into(),
            entry: "".into(),
            bundle: Bundle::default(),
            files: None,
            ground: Some(ground),
            reveal_on_ready: true,
            theme: IslandTheme::Variables,
            hibernates: true,
            prewarm: false,
            replenish: false,
            sandbox: None,
        };
        let mut island = Self::new(config, window, cx);
        island.browsing.page = Some(page);
        island
    }

    /// Whether the island shows outside pages ([`Island::web`]).
    pub fn is_web(&self) -> bool {
        self.browsing.page.is_some()
    }

    /// The web view builder for an outside page, opening at the address last
    /// shown or sent (`about:blank` before any).
    pub(super) fn web_builder(
        &mut self,
        page: WebPage,
        ground: Option<Hsla>,
        cx: &mut Context<Self>,
    ) -> PendingWebView {
        leave_typed_text_alone();
        let (signal, mut signals) = mpsc::unbounded::<Signal>();
        // The page has no bridge: the inbox's sender goes now, so the
        // island's inbox task ends as soon as it starts.
        let (_, inbox) = mpsc::unbounded::<(String, String)>();
        let gate = HandOffGate::default();
        // The downloads WebKit is saving, by their address, until the save
        // ends (Wry's macOS completion names no file).
        let saving: Arc<Mutex<HashMap<String, PathBuf>>> = Arc::default();
        let address = self
            .browsing
            .address
            .clone()
            .unwrap_or_else(|| "about:blank".into());
        let (on_navigate, navigate_gate) = (signal.clone(), gate.clone());
        let (on_popup, popup_gate) = (signal.clone(), gate.clone());
        let (download_gate, started) = (gate, saving.clone());
        let (on_saved, on_load, on_title) = (signal.clone(), signal.clone(), signal);
        let mut builder = wry::WebViewBuilder::new()
            .with_url(address)
            // Asked for the page's navigations and its frames' alike.
            .with_navigation_handler(move |url| match link_kind(&url) {
                LinkKind::Web | LinkKind::Inline => true,
                LinkKind::Elsewhere => {
                    if navigate_gate.pass(&url) {
                        on_navigate.unbounded_send(Signal::HandOff(url)).ok();
                    }
                    false
                }
                LinkKind::Refused => {
                    log::warn!("outside page: refused {url:?}");
                    false
                }
            })
            .with_new_window_req_handler(move |url, _| {
                match link_kind(&url) {
                    LinkKind::Web => {
                        on_popup.unbounded_send(Signal::Open(url)).ok();
                    }
                    LinkKind::Elsewhere if popup_gate.pass(&url) => {
                        on_popup.unbounded_send(Signal::HandOff(url)).ok();
                    }
                    // An empty popup (`window.open()`) the page would write
                    // into: it has no address to load here.
                    _ => {}
                }
                wry::NewWindowResponse::Deny
            })
            // `false` cancels the download in the page. WebKit saves the
            // rest itself (in the Downloads folder, under a name no other
            // file there has) with the page's cookies: another browser,
            // sent the address, would fetch it signed out, and a file the
            // page made (`blob:`, `data:`) exists only in the page.
            .with_download_started_handler(move |url, destination| match link_kind(&url) {
                LinkKind::Web | LinkKind::Inline if download_gate.pass(&url) => {
                    if let Ok(mut saving) = started.lock() {
                        saving.insert(url, destination.clone());
                    }
                    true
                }
                _ => false,
            })
            .with_download_completed_handler(move |url, _, saved| {
                let path = saving
                    .lock()
                    .ok()
                    .and_then(|mut saving| saving.remove(&url));
                if let Some(path) = path {
                    let signal = if saved {
                        Signal::Saved(path)
                    } else {
                        Signal::NotSaved(path)
                    };
                    on_saved.unbounded_send(signal).ok();
                }
            })
            .with_on_page_load_handler(move |_, url| {
                on_load.unbounded_send(Signal::Loaded(url)).ok();
            })
            .with_document_title_changed_handler(move |_| {
                on_title.unbounded_send(Signal::Moved).ok();
            })
            .with_incognito(page.store.is_none() || !cfg!(target_os = "macos"))
            .with_accept_first_mouse(true)
            .with_hotkeys_zoom(false)
            .with_back_forward_navigation_gestures(true)
            .with_devtools(cfg!(debug_assertions));
        #[cfg(target_os = "macos")]
        if let Some(store) = page.store {
            use wry::WebViewBuilderExtDarwin as _;
            builder = builder.with_data_store_identifier(store);
        }
        builder = grounded(builder, ground);
        if lab_ignore_occlusion() {
            builder = builder.with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled);
        }
        self.browsing._signals = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| {
            while let Some(signal) = signals.next().await {
                if this
                    .update(cx, |this, cx| this.on_signal(signal, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        PendingWebView {
            builder,
            inbox,
            token: String::new(),
        }
    }

    /// Where the outside page is now: WebKit's own address and history
    /// where the platform can say, else the address last shown or sent.
    pub fn web_state(&self, cx: &App) -> WebState {
        let history = self
            .webview
            .as_ref()
            .and_then(|webview| history(webview.read(cx)));
        let address = history
            .as_ref()
            .and_then(|history| history.address.clone())
            .filter(|address| link_kind(address) == LinkKind::Web)
            .or_else(|| self.browsing.address.clone());
        WebState {
            address,
            can_go_back: history.as_ref().is_some_and(|history| history.back),
            can_go_forward: history.as_ref().is_some_and(|history| history.forward),
        }
    }

    /// Load `address` in the outside page, now or when it is built; `false`,
    /// with nothing loaded, unless it is an `http` or `https` address.
    pub fn load(&mut self, address: &str, cx: &mut Context<Self>) -> bool {
        if !self.is_web() || link_kind(address) != LinkKind::Web {
            log::warn!("{}: will not load {address:?}", self.config.name);
            return false;
        }
        self.browsing.address = Some(address.to_string());
        if let Some(webview) = &self.webview {
            webview.update(cx, |webview, _| webview.load_url(address));
        }
        cx.emit(WebEvent::Changed);
        cx.notify();
        true
    }

    /// Step back (or forward, `forward`) in the outside page's history.
    pub fn step_history(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(webview) = &self.webview else {
            return;
        };
        #[cfg(target_os = "macos")]
        macos::step(webview.read(cx), forward);
        #[cfg(not(target_os = "macos"))]
        webview.update(cx, |webview, _| {
            let stepped = if forward {
                webview.forward()
            } else {
                webview.back()
            };
            if let Err(error) = stepped {
                log::warn!("outside page: history: {error}");
            }
        });
        self.browsing._settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STEP_SETTLE).await;
            this.update(cx, |this, cx| {
                this.keep_address(cx);
                cx.emit(WebEvent::Changed);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Load the outside page again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(webview) = &self.webview
            && let Err(error) = webview.read(cx).reload()
        {
            log::warn!("{}: reload: {error}", self.config.name);
        }
    }

    /// Keep WebKit's address as the one a page built again opens at: a
    /// page's own route (`history.pushState`), and a step within one
    /// document, commit no load.
    fn keep_address(&mut self, cx: &App) {
        if let Some(address) = self.web_state(cx).address {
            self.browsing.address = Some(address);
        }
    }

    fn on_signal(&mut self, signal: Signal, cx: &mut Context<Self>) {
        match signal {
            Signal::Loaded(address) => {
                if link_kind(&address) == LinkKind::Web {
                    self.browsing.address = Some(address);
                }
                if !self.page_ready {
                    self.page_ready = true;
                    self.state = IslandState::Ready;
                    // Nothing posted is ever delivered here.
                    self.queue.clear();
                    if self.config.reveal_on_ready {
                        self.revealed = true;
                    }
                    cx.emit(IslandEvent::Ready);
                }
                cx.emit(WebEvent::Changed);
                cx.notify();
            }
            Signal::Moved => {
                self.keep_address(cx);
                cx.emit(WebEvent::Changed);
                cx.notify();
            }
            Signal::Open(address) => {
                self.load(&address, cx);
            }
            Signal::HandOff(address) => cx.emit(WebEvent::HandOff(address)),
            Signal::Saved(path) => cx.emit(WebEvent::Saved(path)),
            Signal::NotSaved(path) => cx.emit(WebEvent::NotSaved(path)),
        }
    }
}

impl EventEmitter<WebEvent> for Island {}

/// Empty the website data store `store` of everything its pages kept
/// (cookies, local storage, caches), whether a page has it open or not,
/// then load each built page using it again, signed out. `done` hears
/// whether WebKit emptied it; it never does off macOS, where no store is kept.
pub fn clear_web_data(store: [u8; 16], cx: &mut App, done: impl FnOnce(bool, &mut App) + 'static) {
    let (sender, receiver) = futures::channel::oneshot::channel::<bool>();
    #[cfg(target_os = "macos")]
    macos::clear_store(store, sender);
    #[cfg(not(target_os = "macos"))]
    sender.send(false).ok();
    cx.spawn(async move |cx| {
        let cleared = receiver.await.unwrap_or(false);
        cx.update(|cx| {
            if cleared {
                for island in Registry::islands(cx) {
                    island.update(cx, |island, cx| {
                        let uses = island.browsing.page.and_then(|page| page.store);
                        if uses == Some(store) {
                            island.reload(cx);
                        }
                    });
                }
            } else {
                log::warn!("outside pages: the website data store was not emptied");
            }
            done(cleared, cx);
        });
    })
    .detach();
}

/// Delete the website data store `store` itself, which WebKit refuses while a
/// page uses it: for a scripted run, whose store is its own. `done` hears
/// whether it went.
#[cfg(target_os = "macos")]
pub fn remove_web_store(
    store: [u8; 16],
    cx: &mut App,
    done: impl FnOnce(bool, &mut App) + 'static,
) {
    use wry::WebViewExtDarwin as _;
    let (sender, receiver) = futures::channel::oneshot::channel::<bool>();
    wry::WebView::remove_data_store(&store, move |removed| {
        if let Err(error) = &removed {
            log::warn!("outside pages: the website data store was not removed: {error}");
        }
        sender.send(removed.is_ok()).ok();
    });
    cx.spawn(async move |cx| {
        let removed = receiver.await.unwrap_or(false);
        cx.update(|cx| done(removed, cx));
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Browser panel's rule (`gpui/docs/browser.md`, Outside pages): only
    /// `http` and `https` load, other apps' schemes go to the system, and
    /// files on this computer and Lattice's own pages are never reached.
    #[test]
    fn only_web_addresses_load_and_other_apps_schemes_go_to_the_system() {
        assert_eq!(link_kind("https://arxiv.org/abs/1706.03762"), LinkKind::Web);
        assert_eq!(link_kind("HTTP://example.org"), LinkKind::Web);
        assert_eq!(link_kind("about:blank"), LinkKind::Inline);
        assert_eq!(
            link_kind("blob:https://example.org/6f1c2a44-0d5e-4bb0-9c3e-7a1f0e8e9b10"),
            LinkKind::Inline
        );
        assert_eq!(link_kind("mailto:editor@example.org"), LinkKind::Elsewhere);
        assert_eq!(
            link_kind("zotero://select/items/ABCD1234"),
            LinkKind::Elsewhere
        );
        assert_eq!(link_kind("file:///etc/hosts"), LinkKind::Refused);
        assert_eq!(
            link_kind("lattice://localhost/bundle/agent/index.html"),
            LinkKind::Refused
        );
        assert_eq!(link_kind("javascript:alert(1)"), LinkKind::Refused);
        assert_eq!(link_kind("example.org/paper.pdf"), LinkKind::Refused);
        assert_eq!(link_kind("//example.org"), LinkKind::Refused);
    }
}
