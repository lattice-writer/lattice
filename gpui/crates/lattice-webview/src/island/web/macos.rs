//! What an outside page asks of WebKit directly: its history, and emptying
//! its website data store. Wry's own `WebView::url` panics on a page with no
//! address, and Wry has no history or data removal of its own.

use std::cell::RefCell;

use block2::RcBlock;
use futures::channel::oneshot;
use gpui_webview::WebView;
use objc2::{
    class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSString, NSUUID};
use wry::WebViewExtMacOS as _;

use super::History;

pub(super) fn history(webview: &WebView) -> History {
    let view = webview.raw().webview();
    // SAFETY: on the main thread, on the WKWebView Wry built; `URL` and its
    // `absoluteString` may be nil, and are checked.
    unsafe {
        let back: Bool = msg_send![&*view, canGoBack];
        let forward: Bool = msg_send![&*view, canGoForward];
        let url: Option<Retained<AnyObject>> = msg_send![&*view, URL];
        let address = match url {
            Some(url) => {
                let string: Option<Retained<NSString>> = msg_send![&*url, absoluteString];
                string.map(|string| string.to_string())
            }
            None => None,
        };
        History {
            address,
            back: back.as_bool(),
            forward: forward.as_bool(),
        }
    }
}

/// WebKit's own `goBack` and `goForward`, which the page's script cannot
/// replace, as it can `history.back`.
pub(super) fn step(webview: &WebView, forward: bool) {
    let view = webview.raw().webview();
    // SAFETY: on the main thread, on the WKWebView Wry built; the navigation
    // either answers is nil when there is nowhere to go.
    unsafe {
        let _: Option<Retained<AnyObject>> = if forward {
            msg_send![&*view, goForward]
        } else {
            msg_send![&*view, goBack]
        };
    }
}

/// Remove every kind of website data from the store `identifier` names,
/// whether a page has it open or not, and send `true` once WebKit has.
pub(super) fn clear_store(identifier: [u8; 16], done: oneshot::Sender<bool>) {
    let identifier = NSUUID::from_bytes(identifier);
    // WebKit calls the completion once; the block is `Fn`, so the sender
    // is taken out on that call.
    let done = RefCell::new(Some(done));
    // SAFETY: class messages on WebKit's WKWebsiteDataStore
    // (`dataStoreForIdentifier:` is macOS 14, the app's minimum) and
    // Foundation's NSDate, on the main thread GPUI runs on; WebKit calls the
    // completion on the main thread.
    unsafe {
        let store: Option<Retained<AnyObject>> =
            msg_send![class!(WKWebsiteDataStore), dataStoreForIdentifier: &*identifier];
        let Some(store) = store else {
            if let Some(done) = done.borrow_mut().take() {
                done.send(false).ok();
            }
            return;
        };
        let types: Retained<AnyObject> = msg_send![class!(WKWebsiteDataStore), allWebsiteDataTypes];
        let since: Retained<AnyObject> = msg_send![class!(NSDate), distantPast];
        // The store is held until WebKit answers, so nothing it is doing
        // goes with the last reference to it.
        let kept = store.clone();
        let completion = RcBlock::new(move || {
            let _ = &kept;
            if let Some(done) = done.borrow_mut().take() {
                done.send(true).ok();
            }
        });
        let _: () = msg_send![
            &*store,
            removeDataOfTypes: &*types,
            modifiedSince: &*since,
            completionHandler: &*completion
        ];
    }
}
