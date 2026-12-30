//! Pictures of the figures a webpage's scripts draw, taken in a WKWebView in
//! a window nobody sees (lattice-core's `web_stills` says which, and keeps
//! them).
//!
//! The page is a stranger's and its scripts run, so the view shares nothing
//! with the app: a data store of its own that is never written to disk, no
//! message handler, no URL scheme, no file access, and no microphone, camera,
//! speech recognition or WebRTC. It goes nowhere but the web, so it cannot
//! open other apps, and requests whose address is on this computer or the
//! local network are blocked; a name that resolves to such an address is not
//! caught. The app's own scripts run in a separate world the page's cannot
//! reach.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use block2::{Block, RcBlock};
use futures::{FutureExt as _, channel::oneshot};
use gpui::AsyncApp;
use lattice_core::papers::{FigureAt, LOCAL_ADDRESS_FILTERS};
use objc2::{
    AllocAnyThread as _, DefinedClass as _, class, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, Bool, NSObject},
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::offscreen_web::{self, World};

/// The page's viewport. A figure that does not fit is given a larger one.
const VIEWPORT: (f64, f64) = (1100., 900.);
/// A figure taller or wider than this is not one picture.
const LARGEST_SIDE: f64 = 4000.;
/// Pixels per CSS pixel of a picture.
const SCALE: f64 = 2.;

/// How long the page has, then each figure, then all of them together. A
/// figure's time starts over while the page says it is loading, up to twice as
/// long in all: its own loading screen is not time it had to draw in.
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
const FIGURE_TIMEOUT: Duration = Duration::from_secs(8);
const PAGE_TIMEOUT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(250);
/// How long one question of the page may take: a script that never yields
/// answers none.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the page and its frames may go. Anything else (`mailto:`,
/// `shortcuts:`) is one WebKit would hand to another app, click or no click.
const WEB_SCHEMES: [&str; 4] = ["http", "https", "about", "blob"];

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "LatticeWebStillsNavigation"]
    #[ivars = RefCell<Vec<String>>]
    struct Navigation;

    impl Navigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _webview: &AnyObject, action: &AnyObject, handler: &Block<dyn Fn(isize)>) {
            // SAFETY: WebKit passes a live WKNavigationAction.
            let scheme: Option<Retained<NSString>> = unsafe {
                let request: Retained<AnyObject> = msg_send![action, request];
                let url: Option<Retained<AnyObject>> = msg_send![&*request, URL];
                url.and_then(|url| msg_send![&*url, scheme])
            };
            let scheme = scheme.map(|s| s.to_string().to_lowercase()).unwrap_or_default();
            let web = WEB_SCHEMES.contains(&scheme.as_str());
            if !web {
                self.ivars().borrow_mut().push(scheme);
            }
            // WKNavigationActionPolicyAllow and Cancel.
            handler.call((isize::from(web),));
        }
    }
);

impl Navigation {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(RefCell::default());
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}

/// Takes the microphone, camera, speech recognition and peer connections
/// from a page. A page on show may otherwise make macOS ask the writer for
/// the microphone, before any delegate of the app's is asked. An error, and so
/// no page, when WebKit no longer has a switch.
///
/// # Safety
/// On the main thread, with `preferences` a live WKPreferences.
unsafe fn take_devices(preferences: &AnyObject) -> Result<()> {
    macro_rules! off {
        ($switch:ident) => {
            let selector = objc2::sel!($switch:);
            // SAFETY: `preferences` is live (the caller's promise), and the
            // private switch is checked before it is sent.
            unsafe {
                let responds: Bool = msg_send![preferences, respondsToSelector: selector];
                if !responds.as_bool() {
                    bail!("WebKit has no {}", stringify!($switch));
                }
                let _: () = msg_send![preferences, $switch: Bool::NO];
            }
        };
    }
    off!(_setMediaDevicesEnabled);
    off!(_setSpeechRecognitionEnabled);
    off!(_setPeerConnectionEnabled);
    Ok(())
}

/// The web view in its window, both gone when this is dropped.
struct View {
    webview: Retained<AnyObject>,
    /// Never shown: it lies off every screen and is transparent. WebKit runs
    /// no animation frames in a page it believes is not on show.
    window: Retained<AnyObject>,
    /// The view holds its delegate weakly.
    navigation: Retained<Navigation>,
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: on the main thread, where the capture's future lives.
        unsafe {
            let _: () = msg_send![&*self.window, close];
        }
    }
}

/// Puts `webview` in a window that is on no screen and tells it to draw as if
/// it were seen.
///
/// # Safety
/// On the main thread, with `webview` a live WKWebView.
unsafe fn unseen_window(webview: &AnyObject) -> Result<Retained<AnyObject>> {
    // SAFETY: each object is live, and the private switch is checked before it
    // is sent.
    unsafe {
        let frame = NSRect::new(
            NSPoint::new(-30000., -30000.),
            NSSize::new(VIEWPORT.0, VIEWPORT.1),
        );
        let allocated: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        // Borderless, so AppKit leaves it off screen; buffered.
        let window: Option<Retained<AnyObject>> = msg_send![
            allocated,
            initWithContentRect: frame,
            styleMask: 0usize,
            backing: 2usize,
            defer: Bool::NO
        ];
        let window = window.context("AppKit made no window")?;
        let _: () = msg_send![&*window, setReleasedWhenClosed: Bool::NO];
        let _: () = msg_send![&*window, setAlphaValue: 0f64];
        let _: () = msg_send![&*window, setIgnoresMouseEvents: Bool::YES];
        let _: () = msg_send![&*window, setExcludedFromWindowsMenu: Bool::YES];
        // Hiding the app would take the window, and the page's frames, with it.
        let _: () = msg_send![&*window, setCanHide: Bool::NO];
        // Stationary and ignored by window cycling.
        let _: () = msg_send![&*window, setCollectionBehavior: (1usize << 4) | (1usize << 6)];
        let selector = objc2::sel!(_setWindowOcclusionDetectionEnabled:);
        let responds: Bool = msg_send![webview, respondsToSelector: selector];
        if responds.as_bool() {
            let _: () = msg_send![webview, _setWindowOcclusionDetectionEnabled: Bool::NO];
        }
        let _: () = msg_send![&*window, setContentView: webview];
        let sender: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![&*window, orderBack: sender];
        Ok(window)
    }
}

/// Finds one figure, hides what floats over the page and measures the figure
/// at the top of the view. Asked to `reveal`, it first brings each part of a
/// tall figure past the middle of the view: a chart may draw itself only once it
/// has been well inside, which a part low in such a figure never is from the
/// top. A shorter one is left to be seen once, since scrolling it through can set
/// it playing, and then it is never still for its picture.
/// What a frame of the page's own origin shows counts as part of the figure.
/// The floating bars of a site would otherwise sit across the picture; one
/// hidden for an earlier figure comes back when it holds or is part of this one.
/// An id that two separate elements carry names neither: the browser would give
/// the first, which may not be the figure the link stands for.
/// A figure that scrolls sideways is opened out, since the picture would end at its edge, and one still loading
/// is not yet drawn, whether the browser knows it or the page only says so in
/// its own words: a loading screen that stands still looks finished. An
/// animation is told apart from loading: it holds the next picture back without
/// undoing the last, since one that repeats may be running whenever time is up.
const MEASURE: &str = r#"
    const figures = document.querySelectorAll('figure');
    const named = id
        ? [...document.querySelectorAll('[id="' + CSS.escape(decodeURIComponent(id)) + '"]')]
        : [];
    const element = id
        ? named.every(other => named[0].contains(other)) ? named[0] : null
        : figures.length === Number(total) ? figures[Number(index)] : null;
    if (!element) return null;
    if (reveal && element.getBoundingClientRect().height > innerHeight * 0.7) {
        const top = element.getBoundingClientRect().top + window.scrollY;
        const end = top + element.getBoundingClientRect().height - innerHeight * 0.2;
        let y = top - innerHeight * 0.5;
        do {
            window.scrollTo({ top: Math.max(0, y), behavior: 'instant' });
            await new Promise(next => requestAnimationFrame(() => setTimeout(next, 50)));
            y += innerHeight * 0.25;
        } while (y < end);
    }
    // The figure and the bodies of its frames. A frame from another origin
    // gives no document.
    const roots = [element];
    const frames = [];
    for (let i = 0; i < roots.length; i++) {
        for (const frame of roots[i].querySelectorAll('iframe')) {
            const inner = frame.contentDocument;
            if (inner?.body) {
                frames.push([frame, inner]);
                roots.push(inner.body);
            }
        }
    }
    const within = selector => roots.flatMap(root => [...root.querySelectorAll(selector)]);
    const ours = node => node.contains(element) || element.contains(node);
    window.latticeHidden = (window.latticeHidden ?? []).filter(([node, value, priority]) => {
        if (!ours(node)) return true;
        node.style.setProperty('visibility', value, priority);
        return false;
    });
    for (const other of document.querySelectorAll('body *')) {
        const position = getComputedStyle(other).position;
        if ((position === 'fixed' || position === 'sticky') && !ours(other)
            && other.style.visibility !== 'hidden') {
            window.latticeHidden.push([other, other.style.getPropertyValue('visibility'),
                other.style.getPropertyPriority('visibility')]);
            other.style.setProperty('visibility', 'hidden', 'important');
        }
    }
    const excess = node => {
        const flow = getComputedStyle(node).overflowX;
        return (flow === 'auto' || flow === 'scroll') && node.clientWidth > 0
            ? node.scrollWidth - node.clientWidth : 0;
    };
    let cut = 0;
    for (let node = element.parentElement; node && node !== document.body
        && node !== document.documentElement; node = node.parentElement) {
        if (excess(node) > 1) {
            cut = Math.max(cut, excess(node));
            node.style.setProperty('overflow', 'visible', 'important');
        }
    }
    // A frame shorter or narrower than what it holds is opened out too.
    let inside = Math.max(...[element, ...within('*')].map(excess));
    for (const [frame, inner] of frames) {
        const held = inner.documentElement;
        inside = Math.max(inside, held.scrollWidth - held.clientWidth);
        const short = held.scrollHeight - held.clientHeight;
        if (short > 1 && held.clientHeight > 0) {
            cut = Math.max(cut, short);
            frame.style.setProperty(
                'height', frame.getBoundingClientRect().height + short + 'px', 'important');
        }
    }
    if (inside > 1) {
        cut = Math.max(cut, inside);
        const wide = element.getBoundingClientRect().width + inside + 'px';
        element.style.setProperty('box-sizing', 'border-box', 'important');
        element.style.setProperty('width', wide, 'important');
        element.style.setProperty('min-width', wide, 'important');
        element.style.setProperty('max-width', 'none', 'important');
    }
    element.scrollIntoView({ block: 'start', inline: 'nearest', behavior: 'instant' });
    const box = element.getBoundingClientRect();
    // A frame's own drawing may be nothing but boxes and labels, and one still
    // on its way in is an empty document.
    // A chart may also be laid out in nothing but filled boxes.
    const painted = node => {
        const { width, height } = node.getBoundingClientRect();
        return node.childElementCount === 0 && width >= 4 && height >= 4
            && !node.closest('button, label, select')
            && !['rgba(0, 0, 0, 0)', 'transparent'].includes(getComputedStyle(node).backgroundColor);
    };
    const drawn = within('svg, canvas, img, table').length > 0
        || within('*').filter(painted).length >= 3
        || frames.some(([, inner]) =>
            inner.readyState === 'complete' && inner.body.innerText.trim() !== '');
    const shown = text => {
        const range = text.ownerDocument.createRange();
        range.selectNodeContents(text);
        const parent = text.parentElement;
        if ([range, parent].some(of => of.getBoundingClientRect().width <= 1)
            || getComputedStyle(parent).visibility !== 'visible') return false;
        // A finished loader is often only faded out.
        for (let node = parent; node; node = node.parentElement) {
            if (getComputedStyle(node).opacity === '0') return false;
        }
        return true;
    };
    let says = false;
    for (const root of roots) {
        const texts = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        for (let text = texts.nextNode(); text && !says; text = texts.nextNode()) {
            const words = text.textContent.trim();
            says = words.length <= 40 && /^(loading\b|正在加载|加载中)/i.test(words) && shown(text);
        }
    }
    const moving = roots.flatMap(root => root.getAnimations({ subtree: true })).some(animation =>
        animation.playState === 'running'
        && Number.isFinite(animation.effect?.getComputedTiming().endTime));
    const loading = says || element.matches('[aria-busy="true"]')
        || within('[aria-busy="true"]').length > 0
        || within('img').some(
            image => !image.complete && image.getClientRects().length > 0);
    // What the figure shows may stick out of its box, as an axis label or a
    // row of tabs set wider than the text column does.
    let [left, right] = [box.left, box.right];
    for (const node of element.querySelectorAll('*')) {
        if (node.childElementCount > 0 || !node.textContent.trim()
            && !node.matches('img, svg, canvas, video')) continue;
        const style = getComputedStyle(node);
        const of = node.getBoundingClientRect();
        if (style.visibility !== 'visible' || style.opacity === '0'
            || of.width <= 1 || of.height <= 1 || of.right <= 0 || of.left >= innerWidth) continue;
        let [from, to] = [Math.max(0, of.left), Math.min(innerWidth, of.right)];
        for (let up = node.parentElement; up && up !== element; up = up.parentElement) {
            if (getComputedStyle(up).overflowX === 'visible') continue;
            const clip = up.getBoundingClientRect();
            [from, to] = [Math.max(from, clip.left), Math.min(to, clip.right)];
        }
        if (to > from) [left, right] = [Math.min(left, from), Math.max(right, to)];
    }
    return JSON.stringify([left, box.y, right - left, box.height,
        drawn && !loading && cut <= 1, says, moving]);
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

/// What a page gave.
pub(crate) struct Captured {
    /// A PNG of each figure drawn in time, with the number it was asked for by.
    pub pictures: Vec<(usize, Vec<u8>)>,
    /// The schemes the page tried to leave the web by.
    pub refused: Vec<String>,
}

/// Each of `figures` that could be drawn in time; an error when the page
/// itself did not load.
pub(crate) async fn capture(
    page: Page<'_>,
    figures: &[(usize, FigureAt)],
    cx: &mut AsyncApp,
) -> Result<Captured> {
    let started = Instant::now();
    let view = open(page, cx).await?;
    let mut pictures = Vec::new();
    for (number, at) in figures {
        let left = PAGE_TIMEOUT.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        match picture(&view, at, left, cx).await {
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
    let refused = view.navigation.ivars().borrow().clone();
    if !refused.is_empty() {
        log::info!("a webpage was kept from opening {refused:?} addresses");
    }
    Ok(Captured { pictures, refused })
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
async fn open(page: Page<'_>, cx: &mut AsyncApp) -> Result<View> {
    let rules = block_local_addresses()
        .await
        .context("the page was not opened without its rules")?;
    // SAFETY: on the main thread; every object is checked before use.
    let view = unsafe {
        let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
        let store: Retained<AnyObject> =
            msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
        let _: () = msg_send![&*config, setWebsiteDataStore: &*store];
        // WKAudiovisualMediaTypeAll: nothing plays unasked.
        let _: () = msg_send![&*config, setMediaTypesRequiringUserActionForPlayback: usize::MAX];
        let preferences: Retained<AnyObject> = msg_send![&*config, preferences];
        take_devices(&preferences)?;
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
        let navigation = Navigation::new();
        let _: () = msg_send![&*webview, setNavigationDelegate: &*navigation];
        let window = unseen_window(&webview)?;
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
        View {
            webview,
            window,
            navigation,
        }
    };
    let started = Instant::now();
    loop {
        pause(cx).await;
        let asked = offscreen_web::call(
            &view.webview,
            World::Isolated,
            "return location.protocol.startsWith('http') ? document.readyState : ''",
            &[],
        );
        let state = answered(asked, cx).await.ok().flatten().unwrap_or_default();
        if state == "complete" {
            return Ok(view);
        }
        // SAFETY: on the main thread, on the view made above.
        let loading: Bool = unsafe { msg_send![&*view.webview, isLoading] };
        let waited = started.elapsed();
        if state.is_empty() && !loading.as_bool() && waited > Duration::from_secs(2) {
            bail!("the page could not be reached");
        }
        if waited > LOAD_TIMEOUT {
            // A page still waiting on an advertisement has been read.
            if state == "interactive" {
                return Ok(view);
            }
            bail!("the page did not load in {LOAD_TIMEOUT:?}");
        }
    }
}

/// The figure once two pictures of it in a row are the same, or the last one
/// taken when the time is up and it is drawn but still moving. One taken before
/// the figure turned out to be still loading is dropped.
async fn picture(view: &View, at: &FigureAt, left: Duration, cx: &mut AsyncApp) -> Option<Vec<u8>> {
    let (id, index, total) = match at {
        FigureAt::Id(id) => (id.clone(), 0, 0),
        FigureAt::Nth { index, total } => (String::new(), *index, *total),
    };
    let mut arguments = [
        ("id", id),
        ("index", index.to_string()),
        ("total", total.to_string()),
        ("reveal", "yes".to_string()),
    ];
    let began = Instant::now();
    let limit = left.min(FIGURE_TIMEOUT * 2);
    let mut drawing_since = began;
    let mut last: Option<Vec<u8>> = None;
    let out_of_time = |since: Instant| since.elapsed() > FIGURE_TIMEOUT || began.elapsed() > limit;
    loop {
        pause(cx).await;
        let asked = offscreen_web::call(&view.webview, World::Isolated, MEASURE, &arguments);
        let measured = answered(asked, cx).await.ok().flatten().and_then(|json| {
            serde_json::from_str::<(f64, f64, f64, f64, bool, bool, bool)>(&json).ok()
        });
        if let Some((.., drawn, says, _)) = measured {
            // Once is enough; an argument is a string, and only "" is false.
            arguments[3].1.clear();
            if says {
                drawing_since = Instant::now();
            }
            if !drawn {
                last = None;
            }
        }
        if let Some((x, y, width, height, true, _, false)) = measured
            && (40. ..=LARGEST_SIDE).contains(&width)
            && (40. ..=LARGEST_SIDE).contains(&height)
        {
            // A page's scroll padding can hold the figure below the top, and
            // what lies under the view's edge is not drawn: make room, and
            // photograph it once it has been laid out again.
            let needed = NSSize::new(x.max(0.) + width, y.max(0.) + height);
            let size = view_size(view);
            if needed.width > size.width || needed.height > size.height {
                resize(view, needed);
                if out_of_time(drawing_since) {
                    return last;
                }
                continue;
            }
            let rect = NSRect::new(
                NSPoint::new(x.max(0.), y.max(0.)),
                NSSize::new(width.ceil(), height.ceil()),
            );
            let points = width.ceil() * SCALE / backing_scale(view);
            match answered(offscreen_web::snapshot(&view.webview, rect, points), cx).await {
                Ok(tiff) => {
                    let encoded = cx
                        .background_executor()
                        .spawn(async move {
                            let png = offscreen_web::png(&tiff)?;
                            anyhow::Ok((!is_blank(&png)).then_some(png))
                        })
                        .await;
                    match encoded {
                        Ok(Some(png)) if last.as_ref() == Some(&png) => return Some(png),
                        Ok(png) => last = png.or(last),
                        Err(error) => log::info!("a webpage's figure gave no picture: {error:#}"),
                    }
                }
                Err(error) => log::info!("a webpage's figure gave no picture: {error:#}"),
            }
        }
        if out_of_time(drawing_since) {
            return last;
        }
    }
}

fn view_size(view: &View) -> NSSize {
    // SAFETY: on the main thread, on a live view.
    let frame: NSRect = unsafe { msg_send![&*view.webview, frame] };
    frame.size
}

/// Grows the view to hold `needed`; it never shrinks, so one figure's room
/// does not relay the page out under the next.
fn resize(view: &View, needed: NSSize) {
    let held = view_size(view);
    let size = NSSize::new(
        needed.width.ceil().max(held.width),
        (needed.height.ceil() + 40.).max(held.height),
    );
    // SAFETY: on the main thread, on a live view and its window.
    unsafe {
        let _: () = msg_send![&*view.window, setContentSize: size];
    }
}

/// Pixels per point of the view's window.
fn backing_scale(view: &View) -> f64 {
    // SAFETY: on the main thread, on a live window.
    unsafe { msg_send![&*view.window, backingScaleFactor] }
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
    let rules: Vec<serde_json::Value> = LOCAL_ADDRESS_FILTERS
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
