//! Building an island's webview: its builder (the page, the asset protocol,
//! the bridge and the navigation rules) and what the island keeps of it.
//! On Windows the webview is built in a task, outside GPUI's updates
//! (`crate::detached`).

use anyhow::{Context as _, Result};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{AppContext as _, Context, Hsla, Rgba, Window};
use gpui_webview::WebView;

use super::{DRAWN_POLL, Island, IslandConfig, IslandState, update_in_home};
use crate::{
    bridge,
    native::{
        keep_drawing_when_occluded, lab_frame_probe, lab_ignore_occlusion, leave_typed_text_alone,
        refuse_keyboard_while_hidden, watch_keyboard,
    },
    navigation::{FrameOrigins, navigable_in, origin_of},
    page_brackets::give_page_brackets,
    protocol::{self, Served},
};

/// A webview's builder, before the webview is built, with what the island
/// keeps of it once it is.
pub(super) struct PendingWebView {
    pub(super) builder: wry::WebViewBuilder<'static>,
    pub(super) inbox: Inbox,
    pub(super) token: String,
}

/// A built webview, with what the island keeps of its builder.
pub(super) struct BuiltWebView {
    pub(super) webview: WebView,
    pub(super) inbox: Inbox,
    pub(super) token: String,
}

/// What the page's bridge sends: the sending frame's URL and the body.
type Inbox = mpsc::UnboundedReceiver<(String, String)>;

impl Island {
    pub(super) fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.building = false;
        if !self.active || self.webview.is_some() {
            return;
        }
        // A page built ahead of time in this window, already listening.
        if let Some(built) = self.take_spare(window, cx) {
            return self.finish_build(Ok(built), window, cx);
        }
        let pending = match self.webview_builder(window, cx) {
            Ok(pending) => pending,
            Err(error) => return self.finish_build(Err(error), window, cx),
        };
        #[cfg(not(target_os = "windows"))]
        {
            let PendingWebView {
                builder,
                inbox,
                token,
            } = pending;
            let built = WebView::build(builder, window, cx)
                .context("building the island's webview")
                .map(|webview| BuiltWebView {
                    webview,
                    inbox,
                    token,
                });
            self.finish_build(built, window, cx);
        }
        // WebView2 pumps the thread's messages while it builds, which must
        // not happen inside this update (`detached.rs`): the task builds it
        // in its own body, and the island stays `building` until then, so
        // no frame starts another build.
        #[cfg(target_os = "windows")]
        {
            let parent = match crate::detached::DetachedParent::of(window) {
                Ok(parent) => parent,
                Err(error) => return self.finish_build(Err(error), window, cx),
            };
            self.building = true;
            cx.spawn_in(window, async move |this, cx| {
                let PendingWebView {
                    builder,
                    inbox,
                    token,
                } = pending;
                // The island (and its window) may have gone since this was
                // queued; nothing is borrowed between these two updates.
                if this.update(cx, |_, _| ()).is_err() {
                    return;
                }
                let raw = parent.build(builder);
                this.update_in(cx, |this, window, cx| {
                    this.building = false;
                    let built =
                        raw.context("building the island's webview")
                            .map(|raw| BuiltWebView {
                                webview: WebView::new(raw, window, cx),
                                inbox,
                                token,
                            });
                    this.finish_build(built, window, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    /// The island's webview builder, with the bridge's channel and token.
    fn webview_builder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<PendingWebView> {
        let ground = self.ground(cx);
        let mut pending = match self.browsing.page {
            Some(page) => self.web_builder(page, ground, cx),
            None => builder_for(&self.config, ground, &self.served, &self.frame_origins)?,
        };
        pending.builder = self.take_file_drops(pending.builder, window, cx);
        pending.builder = self.report_saves(pending.builder, window, cx);
        Ok(pending)
    }

    /// Take the built webview (or the failure to build it) into the island.
    /// A webview built for an island hidden or already rebuilt meanwhile (a
    /// build on Windows finishes later) is dropped: the next frame the
    /// island is shown in builds it again.
    fn finish_build(
        &mut self,
        built: Result<BuiltWebView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match built {
            Ok(_) if !self.active || self.webview.is_some() => {}
            Ok(built) => {
                self.attach(built, window, cx);
                self.state = IslandState::Loading;
                self.stats.builds += 1;
                self.push_theme(cx);
                if self.config.prewarm && self.config.replenish {
                    super::spare::replenish(self.config.clone(), window, cx);
                }
            }
            Err(error) => {
                log::error!("{}: {error:#}", self.config.name);
                self.state = IslandState::Failed(format!("{error:#}"));
            }
        }
        cx.notify();
    }

    fn attach(&mut self, built: BuiltWebView, window: &mut Window, cx: &mut Context<Self>) {
        let BuiltWebView {
            webview,
            mut inbox,
            token,
        } = built;
        refuse_keyboard_while_hidden(&webview, window);
        if self.config.takes_brackets {
            give_page_brackets(&webview);
        }
        self._keyboard = watch_keyboard(&webview).map(|mut took| {
            cx.spawn(async move |this, cx| {
                while took.next().await.is_some() {
                    let alive = update_in_home(&this, cx, |this, window, cx| {
                        // Asked again: the message comes after the view took
                        // the keyboard, which it may have given up since.
                        if this.native_focus(cx) == Some(true) {
                            this.set_page_focused(true, window, cx);
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            })
        });
        if lab_ignore_occlusion() {
            keep_drawing_when_occluded(&webview);
        }
        self.take_prints(&webview, cx);
        self.handle = Some(webview.handle());
        self.token = token;
        if self.page_zoom != 1.
            && let Err(error) = webview.set_zoom(self.page_zoom)
        {
            log::warn!("{}: could not zoom the page: {error}", self.config.name);
        }
        let webview = cx.new(|_| webview);
        self.webview = Some(webview);
        self.listen_to_focus(window, cx);
        self.sync_native_visibility(cx);
        // Each update in the window the island is in by then, which moving
        // the page changes (`Island::move_to_window`).
        self._drawn_poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAWN_POLL).await;
                let alive = update_in_home(&this, cx, |this, window, cx| {
                    if this.active {
                        this.check_drawn(window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        self._inbox = Some(cx.spawn(async move |this, cx| {
            while let Some((sender, body)) = inbox.next().await {
                if update_in_home(&this, cx, |this, window, cx| {
                    this.receive(&sender, &body, window, cx)
                })
                .is_err()
                {
                    break;
                }
            }
        }));
    }
}

/// The webview builder for `config`'s page on `ground` (its ground in the
/// theme now), its protocol serving `served` and its frames allowed
/// `frame_origins`: what an island builds, and a page built ahead of time
/// for one (`spare.rs`), which has no owner to hand Finder drops to.
pub(super) fn builder_for(
    config: &IslandConfig,
    ground: Option<Hsla>,
    served: &Served,
    frame_origins: &FrameOrigins,
) -> Result<PendingWebView> {
    let (sender, inbox) = mpsc::unbounded::<(String, String)>();
    let served = served.clone();
    let frame_origins = frame_origins.clone();
    let token = bridge::new_token()?;
    leave_typed_text_alone();
    let own_origin = config.origin();
    let mut builder = wry::WebViewBuilder::new()
        .with_url(format!("{own_origin}/bundle/{}", config.entry))
        .with_custom_protocol(protocol::SCHEME.into(), move |_, request| {
            protocol::respond(&served, &request)
        })
        .with_initialization_script_for_main_only(bridge::script(&token), true)
        // The page's first catalog is the app's language, not English
        // with the right one read after `doc:open` (`shared/boot.tsx`).
        .with_initialization_script_for_main_only(
            format!(
                "window.__latticeLocale = {:?};",
                lattice_i18n::locale().tag()
            ),
            true,
        )
        .with_ipc_handler(move |request| {
            let sender_uri = request.uri().to_string();
            sender
                .unbounded_send((sender_uri, request.into_body()))
                .ok();
        })
        // The page never leaves the island; its links go through the
        // bridge to the system browser. No frame loads a project file as
        // a document either: one would have an island URL.
        .with_navigation_handler(move |url| {
            navigable_in(&own_origin, &url)
                || frame_origins
                    .lock()
                    .is_ok_and(|origins| origins.contains(&origin_of(&url)))
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_incognito(true)
        .with_accept_first_mouse(true)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_devtools(cfg!(debug_assertions));
    // A secure context, as `protocol::origin` says.
    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows as _;
        builder = builder.with_https_scheme(true);
    }
    if let Some(sandbox) = &config.sandbox {
        builder =
            builder.with_initialization_script_for_main_only(sandbox.script.to_string(), true);
    } else if crate::ime_trace::enabled() {
        // Lattice Beta's own pages trace their editors' compositions
        // (`shared/ime-trace.ts`) for `ime_trace::page` to log.
        builder = builder
            .with_initialization_script_for_main_only("window.__latticeImeTrace = true;", true);
    }
    builder = grounded(builder, ground);
    if let Some(script) = config.frame_script {
        builder = builder.with_initialization_script_for_main_only(script, false);
    }
    if lab_frame_probe() {
        builder = builder.with_initialization_script_for_main_only(super::FRAME_PROBE, false);
    }
    // A page built ahead of time (`spare.rs`) waits hidden, maybe for
    // minutes, and is still hidden while it draws the document it is given:
    // WebKit's default for an inactive view (`WKInactiveSchedulingPolicySuspend`)
    // would suspend its process meanwhile, or throttle it under `Throttle`,
    // and the page would answer late. An idle page costs no processor time
    // unthrottled, and the lab's runs then time what a writer gets.
    if lab_ignore_occlusion() || (cfg!(target_os = "macos") && config.prewarm) {
        builder = builder.with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled);
    }
    Ok(PendingWebView {
        builder,
        inbox,
        token,
    })
}

/// `builder` laying `ground` under its page, so a page that has not drawn
/// yet never shows white.
pub(super) fn grounded(
    builder: wry::WebViewBuilder<'static>,
    ground: Option<Hsla>,
) -> wry::WebViewBuilder<'static> {
    let Some(ground) = ground else {
        return builder;
    };
    let rgba = Rgba::from(ground);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    builder.with_background_color((
        channel(rgba.r),
        channel(rgba.g),
        channel(rgba.b),
        channel(rgba.a),
    ))
}
