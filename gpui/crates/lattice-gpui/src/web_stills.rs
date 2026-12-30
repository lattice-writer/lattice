//! Pictures of the figures a webpage's scripts draw, taken in a WKWebView no
//! window holds (lattice-core's `web_stills` says which, and keeps them).
//!
//! The page is a stranger's and its scripts run, so the view shares nothing
//! with the app: a data store of its own that is never written to disk, no
//! message handler, no URL scheme, no file access, and nothing it asks for on
//! this computer or the local network is sent. The app's own scripts run in a
//! separate world the page's cannot reach.

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use block2::RcBlock;
use futures::{FutureExt as _, channel::oneshot};
use gpui::AsyncApp;
use lattice_core::papers::FigureAt;
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::offscreen_web::{self, World};

/// The page's viewport. A figure taller than it is given a taller one.
const VIEWPORT: (f64, f64) = (1100., 900.);
/// A figure taller than this is not one picture.
const TALLEST: f64 = 4000.;
/// Pixels per CSS pixel of a picture.
const SCALE: f64 = 2.;

/// How long the page has, then each figure, then all of them together.
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
const FIGURE_TIMEOUT: Duration = Duration::from_secs(8);
const PAGE_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(250);
/// How long one question of the page may take: a script that never yields
/// answers none.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Addresses on this computer or the local network. WebKit's filters have no
/// alternation, so each is a rule of its own.
const LOCAL_ADDRESSES: [&str; 14] = [
    r"^[a-z]+://[^/]*@",
    r"^[a-z]+://localhost\.?[:/]",
    r"^[a-z]+://[^/:]*\.localhost\.?[:/]",
    r"^[a-z]+://[^/:]*\.local\.?[:/]",
    r"^[a-z]+://[^/.:\[]+\.?[:/]",
    r"^[a-z]+://\[",
    r"^[a-z]+://0\.[0-9.]+[:/]",
    r"^[a-z]+://10\.[0-9.]+[:/]",
    r"^[a-z]+://127\.[0-9.]+[:/]",
    r"^[a-z]+://169\.254\.[0-9.]+[:/]",
    r"^[a-z]+://192\.168\.[0-9.]+[:/]",
    r"^[a-z]+://172\.1[6-9]\.[0-9.]+[:/]",
    r"^[a-z]+://172\.2[0-9]\.[0-9.]+[:/]",
    r"^[a-z]+://172\.3[01]\.[0-9.]+[:/]",
];

/// Finds one figure, hides what floats over the page and measures the figure
/// at the top of the view. The floating bars of a site would otherwise sit
/// across the picture.
const MEASURE: &str = r#"
    const figures = document.querySelectorAll('figure');
    const element = id
        ? document.getElementById(decodeURIComponent(id))
        : figures.length === Number(total) ? figures[Number(index)] : null;
    if (!element) return null;
    for (const other of document.querySelectorAll('body *')) {
        const position = getComputedStyle(other).position;
        if ((position === 'fixed' || position === 'sticky')
            && !other.contains(element) && !element.contains(other)) {
            other.style.setProperty('visibility', 'hidden', 'important');
        }
    }
    element.scrollIntoView({ block: 'start', inline: 'nearest', behavior: 'instant' });
    const box = element.getBoundingClientRect();
    const drawn = element.querySelector('svg, canvas, img, table') !== null;
    return JSON.stringify([box.x, box.y, box.width, box.height, drawn]);
"#;

/// The page to open.
pub(crate) enum Page<'a> {
    Url(&'a str),
    /// Given as text, as if it came from `base`.
    /// Only the end-to-end scenario gives a page this way.
    Html {
        html: &'a str,
        base: &'a str,
    },
}

/// A PNG of each of `figures` that could be drawn in time, with the number it
/// was asked for by; an error when the page itself did not load.
pub(crate) async fn capture(
    page: Page<'_>,
    figures: &[(usize, FigureAt)],
    cx: &mut AsyncApp,
) -> Result<Vec<(usize, Vec<u8>)>> {
    let started = Instant::now();
    let webview = open(page, cx).await?;
    let mut pictures = Vec::new();
    for (number, at) in figures {
        let left = PAGE_TIMEOUT.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match picture(&webview, at, left.min(FIGURE_TIMEOUT), cx).await {
            Some(png) => pictures.push((*number, png)),
            None => log::info!("a webpage's figure {at:?} was not drawn in time"),
        }
    }
    log::info!(
        "{} of {} figures photographed in {:?}",
        pictures.len(),
        figures.len(),
        started.elapsed()
    );
    Ok(pictures)
}

async fn pause(cx: &mut AsyncApp) {
    cx.background_executor().timer(POLL).await;
}

/// WebKit's answer, or nothing when it does not come.
async fn answered<T>(answer: impl Future<Output = Result<T>>, cx: &mut AsyncApp) -> Result<T> {
    let timer = cx.background_executor().timer(ANSWER_TIMEOUT).fuse();
    let answer = answer.fuse();
    futures::pin_mut!(answer, timer);
    futures::select_biased! {
        answer = answer => answer,
        _ = timer => Err(anyhow!("the page did not answer")),
    }
}

/// The view with the page in it, its own scripts run.
async fn open(page: Page<'_>, cx: &mut AsyncApp) -> Result<Retained<AnyObject>> {
    let rules = block_local_addresses()
        .await
        .context("the page was not opened without its rules")?;
    // SAFETY: on the main thread; every object is checked before use.
    let webview = unsafe {
        let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
        let store: Retained<AnyObject> =
            msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
        let _: () = msg_send![&*config, setWebsiteDataStore: &*store];
        // WKAudiovisualMediaTypeAll: nothing plays unasked.
        let _: () = msg_send![&*config, setMediaTypesRequiringUserActionForPlayback: usize::MAX];
        let content: Retained<AnyObject> = msg_send![&*config, userContentController];
        let _: () = msg_send![&*content, addContentRuleList: &*rules];
        let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(VIEWPORT.0, VIEWPORT.1));
        let allocated: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
        let webview: Option<Retained<AnyObject>> =
            msg_send![allocated, initWithFrame: frame, configuration: &*config];
        let webview = webview.context("WebKit made no webview")?;
        // The page as it reads on paper, whatever the app's theme.
        let name = NSString::from_str("NSAppearanceNameAqua");
        let light: Option<Retained<AnyObject>> =
            msg_send![class!(NSAppearance), appearanceNamed: &*name];
        if let Some(light) = light {
            let _: () = msg_send![&*webview, setAppearance: &*light];
        }
        let url = |address: &str| -> Result<Retained<AnyObject>> {
            let url: Option<Retained<AnyObject>> =
                msg_send![class!(NSURL), URLWithString: &*NSString::from_str(address)];
            url.with_context(|| format!("not an address: {address}"))
        };
        match page {
            Page::Url(address) => {
                let request: Retained<AnyObject> =
                    msg_send![class!(NSURLRequest), requestWithURL: &*url(address)?];
                let _: Option<Retained<AnyObject>> = msg_send![&*webview, loadRequest: &*request];
            }
            Page::Html { html, base } => {
                let _: Option<Retained<AnyObject>> = msg_send![
                    &*webview,
                    loadHTMLString: &*NSString::from_str(html),
                    baseURL: &*url(base)?
                ];
            }
        }
        webview
    };
    let started = Instant::now();
    loop {
        pause(cx).await;
        let asked = offscreen_web::call(
            &webview,
            World::Isolated,
            "return location.protocol.startsWith('http') ? document.readyState : ''",
            &[],
        );
        let state = answered(asked, cx).await.ok().flatten().unwrap_or_default();
        if state == "complete" {
            return Ok(webview);
        }
        // SAFETY: on the main thread, on the view made above.
        let loading: Bool = unsafe { msg_send![&*webview, isLoading] };
        let waited = started.elapsed();
        if state.is_empty() && !loading.as_bool() && waited > Duration::from_secs(2) {
            bail!("the page could not be reached");
        }
        if waited > LOAD_TIMEOUT {
            // A page still waiting on an advertisement has been read.
            if state == "interactive" {
                return Ok(webview);
            }
            bail!("the page did not load in {LOAD_TIMEOUT:?}");
        }
    }
}

/// The figure once two pictures of it in a row are the same, or the last one
/// taken when the time is up and it is drawn but still moving.
async fn picture(
    webview: &Retained<AnyObject>,
    at: &FigureAt,
    limit: Duration,
    cx: &mut AsyncApp,
) -> Option<Vec<u8>> {
    let (id, index, total) = match at {
        FigureAt::Id(id) => (id.clone(), 0, 0),
        FigureAt::Nth { index, total } => (String::new(), *index, *total),
    };
    let arguments = [
        ("id", id),
        ("index", index.to_string()),
        ("total", total.to_string()),
    ];
    let started = Instant::now();
    let mut last: Option<Vec<u8>> = None;
    loop {
        pause(cx).await;
        let asked = offscreen_web::call(webview, World::Isolated, MEASURE, &arguments);
        let measured = answered(asked, cx)
            .await
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<(f64, f64, f64, f64, bool)>(&json).ok());
        if let Some((x, y, width, height, true)) = measured
            && width >= 40.
            && (40. ..=TALLEST).contains(&height)
        {
            if height > VIEWPORT.1 {
                resize(webview, height);
            }
            let rect = NSRect::new(
                NSPoint::new(x.max(0.), y.max(0.)),
                NSSize::new(width.ceil(), height.ceil()),
            );
            let points = width.ceil() * SCALE / screen_scale();
            match answered(offscreen_web::snapshot(webview, rect, points), cx).await {
                Ok(png) if last.as_ref() == Some(&png) => return Some(png),
                Ok(png) => {
                    let checked = cx
                        .background_executor()
                        .spawn(async move { (!is_blank(&png)).then_some(png) });
                    last = checked.await.or(last);
                }
                Err(error) => log::info!("a webpage's figure gave no picture: {error:#}"),
            }
        }
        if started.elapsed() > limit {
            return last;
        }
    }
}

fn resize(webview: &Retained<AnyObject>, height: f64) {
    let size = NSSize::new(VIEWPORT.0, height.ceil() + 40.);
    // SAFETY: on the main thread, on a live view.
    unsafe {
        let _: () = msg_send![&**webview, setFrameSize: size];
    }
}

fn screen_scale() -> f64 {
    // SAFETY: on the main thread; a nil screen is checked.
    unsafe {
        let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
        if screen.is_null() {
            1.
        } else {
            msg_send![screen, backingScaleFactor]
        }
    }
}

/// Whether the picture is one color throughout: a box not yet drawn in.
fn is_blank(png: &[u8]) -> bool {
    let Ok(image) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else {
        return true;
    };
    let image = image.into_rgba8();
    let mut pixels = image.pixels();
    let first = pixels.next();
    pixels.all(|pixel| Some(pixel) == first)
}

/// WebKit's compiled rule list that sends nothing to a local address.
async fn block_local_addresses() -> Result<Retained<AnyObject>> {
    let rules: Vec<serde_json::Value> = LOCAL_ADDRESSES
        .iter()
        .map(|filter| {
            serde_json::json!({
                "trigger": { "url-filter": filter },
                "action": { "type": "block" },
            })
        })
        .collect();
    let rules = serde_json::to_string(&rules)?;
    let (sender, receiver) = oneshot::channel::<Result<Retained<AnyObject>>>();
    let sender = std::cell::Cell::new(Some(sender));
    let done = RcBlock::new(move |list: *mut AnyObject, error: *mut AnyObject| {
        let Some(sender) = sender.take() else { return };
        // SAFETY: WebKit calls this once, on the main thread, with objects
        // that live for the call; the list is retained before it returns.
        let result = unsafe {
            match Retained::retain(list) {
                Some(list) => Ok(list),
                None if error.is_null() => Err(anyhow!("WebKit compiled no rules")),
                None => {
                    let description: Retained<NSString> = msg_send![error, localizedDescription];
                    Err(anyhow!("{description}"))
                }
            }
        };
        sender.send(result).ok();
    });
    // SAFETY: on the main thread; the block is retained by WebKit until it
    // has run.
    unsafe {
        let store: Option<Retained<AnyObject>> =
            msg_send![class!(WKContentRuleListStore), defaultStore];
        let store = store.context("WebKit has no rule store")?;
        let _: () = msg_send![
            &*store,
            compileContentRuleListForIdentifier: &*NSString::from_str("lattice-web-stills"),
            encodedContentRuleList: &*NSString::from_str(&rules),
            completionHandler: &*done
        ];
    }
    receiver.await.context("WebKit dropped the rules")?
}
