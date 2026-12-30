//! What is asked of a WKWebView nobody sees: a script's answer and a
//! picture of part of its page. Every call is on the main thread, where WebKit
//! wants them.

use std::cell::Cell;

use anyhow::{Context as _, Result, anyhow, bail};
use block2::RcBlock;
use futures::channel::oneshot;
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSRect, NSString};

/// Which scripts a call sees: the page's own, or none of them, only the
/// document they share.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum World {
    Page,
    Isolated,
}

/// Run `body` as an async function of `arguments` (each a string) in
/// `webview`; its result, when it is a string or a number.
pub(crate) async fn call(
    webview: &Retained<AnyObject>,
    world: World,
    body: &str,
    arguments: &[(&str, String)],
) -> Result<Option<String>> {
    let (sender, receiver) = oneshot::channel::<Result<Option<String>>>();
    let sender = Cell::new(Some(sender));
    let done = RcBlock::new(move |value: *mut AnyObject, error: *mut AnyObject| {
        let Some(sender) = sender.take() else { return };
        // SAFETY: WebKit calls this once, on the main thread, with
        // objects that live for the call.
        let result = unsafe {
            if !error.is_null() {
                let description: Retained<NSString> = msg_send![error, localizedDescription];
                Err(anyhow!("{description}"))
            } else {
                Ok(describe(value))
            }
        };
        sender.send(result).ok();
    });
    // SAFETY: on the main thread; the block is retained by WebKit until
    // it has run.
    unsafe {
        let keys: Vec<Retained<NSString>> = arguments
            .iter()
            .map(|(key, _)| NSString::from_str(key))
            .collect();
        let values: Vec<Retained<NSString>> = arguments
            .iter()
            .map(|(_, value)| NSString::from_str(value))
            .collect();
        let object = |string: &Retained<NSString>| Retained::as_ptr(string) as *mut AnyObject;
        let key_pointers: Vec<*mut AnyObject> = keys.iter().map(object).collect();
        let value_pointers: Vec<*mut AnyObject> = values.iter().map(object).collect();
        let dictionary: Retained<AnyObject> = msg_send![
            class!(NSDictionary),
            dictionaryWithObjects: value_pointers.as_ptr(),
            forKeys: key_pointers.as_ptr(),
            count: arguments.len()
        ];
        let world: Retained<AnyObject> = match world {
            World::Page => msg_send![class!(WKContentWorld), pageWorld],
            World::Isolated => msg_send![class!(WKContentWorld), defaultClientWorld],
        };
        let frame: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![
            &**webview,
            callAsyncJavaScript: &*NSString::from_str(body),
            arguments: &*dictionary,
            inFrame: frame,
            inContentWorld: &*world,
            completionHandler: &*done
        ];
    }
    receiver.await.context("WebKit dropped the call")?
}

/// WebKit's picture of the page's `rect` in CSS pixels, as TIFF bytes,
/// `points` wide on screen (so as many pixels again as the screen's scale).
/// Uncompressed, so taking it costs the main thread little; [`png`] does the
/// rest on any thread.
pub(crate) async fn snapshot(
    webview: &Retained<AnyObject>,
    rect: NSRect,
    points: f64,
) -> Result<Vec<u8>> {
    let (sender, receiver) = oneshot::channel::<Result<Vec<u8>>>();
    let sender = Cell::new(Some(sender));
    let done = RcBlock::new(move |image: *mut AnyObject, error: *mut AnyObject| {
        let Some(sender) = sender.take() else { return };
        // SAFETY: as in `call`.
        let result = unsafe { tiff_of(image, error) };
        sender.send(result).ok();
    });
    // SAFETY: on the main thread; the block is retained by WebKit until
    // it has run.
    unsafe {
        let configuration: Retained<AnyObject> = msg_send![class!(WKSnapshotConfiguration), new];
        let _: () = msg_send![&*configuration, setRect: rect];
        let pixels: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: points];
        let _: () = msg_send![&*configuration, setSnapshotWidth: &*pixels];
        let _: () = msg_send![
            &**webview,
            takeSnapshotWithConfiguration: &*configuration,
            completionHandler: &*done
        ];
    }
    receiver.await.context("WebKit dropped the snapshot")?
}

/// A script's result as text: a string as it is, a number or boolean as
/// its description; `None` for anything else.
///
/// # Safety
/// On the main thread, with `value` null or a live object.
unsafe fn describe(value: *mut AnyObject) -> Option<String> {
    if value.is_null() {
        return None;
    }
    // SAFETY: `value` is a live object (the caller's promise).
    unsafe {
        let is_string: Bool = msg_send![value, isKindOfClass: class!(NSString)];
        let is_number: Bool = msg_send![value, isKindOfClass: class!(NSNumber)];
        if !is_string.as_bool() && !is_number.as_bool() {
            return None;
        }
        let text: Retained<NSString> = msg_send![value, description];
        Some(text.to_string())
    }
}

/// The snapshot `image` (an `NSImage`) as TIFF bytes.
///
/// # Safety
/// On the main thread, with each argument null or a live object.
unsafe fn tiff_of(image: *mut AnyObject, error: *mut AnyObject) -> Result<Vec<u8>> {
    // SAFETY: each object is live (the caller's promise) and checked.
    unsafe {
        if !error.is_null() {
            let description: Retained<NSString> = msg_send![error, localizedDescription];
            bail!("{description}");
        }
        if image.is_null() {
            bail!("WebKit took no snapshot");
        }
        let tiff: *mut AnyObject = msg_send![image, TIFFRepresentation];
        bytes_of(tiff).context("the snapshot has no bitmap")
    }
}

/// A snapshot's TIFF written as PNG.
pub(crate) fn png(tiff: &[u8]) -> Result<Vec<u8>> {
    autoreleasepool(|_| {
        // SAFETY: the data is copied from a live slice, every object is
        // checked, and NSBitmapImageRep may be used off the main thread.
        unsafe {
            let data: Retained<AnyObject> = msg_send![
                class!(NSData),
                dataWithBytes: tiff.as_ptr().cast::<std::ffi::c_void>(),
                length: tiff.len()
            ];
            let bitmap: *mut AnyObject =
                msg_send![class!(NSBitmapImageRep), imageRepWithData: &*data];
            if bitmap.is_null() {
                bail!("the snapshot's bitmap could not be read");
            }
            let properties: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
            // NSBitmapImageFileTypePNG.
            let png: *mut AnyObject =
                msg_send![bitmap, representationUsingType: 4usize, properties: &*properties];
            bytes_of(png).context("the snapshot could not be written as PNG")
        }
    })
}

/// The bytes of an `NSData`; `None` when there are none.
///
/// # Safety
/// `data` is null or a live `NSData`.
unsafe fn bytes_of(data: *mut AnyObject) -> Option<Vec<u8>> {
    if data.is_null() {
        return None;
    }
    // SAFETY: `data` is a live NSData (the caller's promise), and its bytes
    // are copied before it can go.
    unsafe {
        let length: usize = msg_send![data, length];
        let bytes: *const std::ffi::c_void = msg_send![data, bytes];
        (!bytes.is_null() && length > 0)
            .then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), length).to_vec())
    }
}
