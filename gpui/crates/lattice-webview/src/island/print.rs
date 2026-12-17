//! Saving an island's page as a PDF ([`Island::print_pdf`]): WebKit lays the
//! page out for print, with its `@media print` rules, paginates it onto the
//! paper size the Mac prints on by default, and writes the pages to a file,
//! with no print panel. The page decides what prints; the Markdown editor
//! prints a reading copy of the whole document (`gpui/docs/markdown.md`).
//!
//! macOS only: WebView2 and WebKitGTK print through APIs of their own, and
//! the native app is the Mac's.

use std::path::Path;

use futures::channel::oneshot;
use gpui::App;

use super::Island;

impl Island {
    /// Save the page, as it prints, to the PDF file `path`; the receiver hears
    /// once WebKit has written it, or why it could not.
    pub fn print_pdf(&self, path: &Path, cx: &App) -> oneshot::Receiver<Result<(), String>> {
        let (sender, receiver) = oneshot::channel();
        #[cfg(target_os = "macos")]
        match &self.webview {
            Some(webview) if self.page_ready => macos::print_pdf(webview.read(cx), path, sender),
            _ => {
                sender.send(Err(NOT_READY.to_string())).ok();
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, cx);
            sender.send(Err(NOT_READY.to_string())).ok();
        }
        receiver
    }
}

const NOT_READY: &str = "The page is not open.";

#[cfg(target_os = "macos")]
mod macos {
    use std::{ffi::c_void, path::Path, sync::OnceLock};

    use gpui_webview::WebView;
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
        sel,
    };
    use objc2_foundation::{NSRect, NSString};
    use wry::WebViewExtMacOS as _;

    type Done = futures::channel::oneshot::Sender<Result<(), String>>;

    /// The page's margin on every side, in points: 18 mm, about what a
    /// browser leaves.
    const MARGIN: f64 = 51.;
    /// `NSPrintingPaginationModeAutomatic` and `…Fit`, an `NSUInteger` enum
    /// (objc2 checks a message's argument types in debug builds).
    const PAGINATE: usize = 0;
    const FIT: usize = 1;

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSPrintSaveJob: &'static NSString;
        static NSPrintJobSavingURL: &'static NSString;
    }

    /// What one print holds until AppKit says it ran: the delegate AppKit
    /// does not retain, and the sender to answer on.
    struct Pending {
        done: Done,
        _delegate: Retained<AnyObject>,
    }

    /// The class whose instance hears that a print ran, registered once.
    fn delegate_class() -> Option<&'static AnyClass> {
        static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
        *CLASS.get_or_init(|| {
            let mut builder = ClassBuilder::new(c"LatticeIslandPrintDelegate", class!(NSObject))?;
            // SAFETY: the function matches `- (void)printOperationDidRun:
            // (NSPrintOperation *)operation success:(BOOL)success
            // contextInfo:(void *)contextInfo`.
            unsafe {
                builder.add_method(
                    sel!(printOperationDidRun:success:contextInfo:),
                    did_run as extern "C-unwind" fn(_, _, _, _, _),
                );
            }
            Some(builder.register())
        })
    }

    extern "C-unwind" fn did_run(
        _: &AnyObject,
        _: Sel,
        _: *mut AnyObject,
        success: Bool,
        context: *mut c_void,
    ) {
        if context.is_null() {
            return;
        }
        // SAFETY: `context` is the box `print_pdf` gave up for this print,
        // which AppKit hands back exactly once.
        let pending = unsafe { Box::from_raw(context.cast::<Pending>()) };
        let result = if success.as_bool() {
            Ok(())
        } else {
            Err("WebKit could not print the page.".to_string())
        };
        pending.done.send(result).ok();
    }

    pub(super) fn print_pdf(webview: &WebView, path: &Path, done: Done) {
        let Some(class) = delegate_class() else {
            done.send(Err("The print delegate could not be made.".to_string()))
                .ok();
            return;
        };
        let view = webview.raw().webview();
        // SAFETY: on the main thread, on the WKWebView Wry built and AppKit's
        // printing classes; every object that may be nil is checked.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![&*view, window];
            let Some(window) = window else {
                done.send(Err(super::NOT_READY.to_string())).ok();
                return;
            };
            let shared: Retained<AnyObject> = msg_send![class!(NSPrintInfo), sharedPrintInfo];
            let info: Retained<AnyObject> = msg_send![&*shared, copy];
            let _: () = msg_send![&*info, setJobDisposition: NSPrintSaveJob];
            let file = NSString::from_str(&path.to_string_lossy());
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*file];
            let dictionary: Retained<AnyObject> = msg_send![&*info, dictionary];
            let _: () = msg_send![&*dictionary, setObject: &*url, forKey: NSPrintJobSavingURL];
            let _: () = msg_send![&*info, setTopMargin: MARGIN];
            let _: () = msg_send![&*info, setBottomMargin: MARGIN];
            let _: () = msg_send![&*info, setLeftMargin: MARGIN];
            let _: () = msg_send![&*info, setRightMargin: MARGIN];
            // The page lays out at the paper's width; its height runs on
            // over as many pages as it takes.
            let _: () = msg_send![&*info, setHorizontalPagination: FIT];
            let _: () = msg_send![&*info, setVerticalPagination: PAGINATE];
            let _: () = msg_send![&*info, setVerticallyCentered: Bool::NO];
            let operation: Retained<AnyObject> =
                msg_send![&*view, printOperationWithPrintInfo: &*info];
            let _: () = msg_send![&*operation, setShowsPrintPanel: Bool::NO];
            let _: () = msg_send![&*operation, setShowsProgressPanel: Bool::NO];
            // WebKit's print view comes with an empty frame, and an empty
            // frame prints blank pages.
            let printed: Option<Retained<AnyObject>> = msg_send![&*operation, view];
            if let Some(printed) = printed {
                let bounds: NSRect = msg_send![&*view, bounds];
                let _: () = msg_send![&*printed, setFrame: bounds];
            }
            let delegate: Retained<AnyObject> = msg_send![class, new];
            let context = Box::into_raw(Box::new(Pending {
                done,
                _delegate: delegate.clone(),
            }));
            // WebKit prints off the main thread and draws nothing while
            // `runOperation` blocks it, so the print runs modal for the
            // window, answering the delegate when it is done.
            let _: () = msg_send![
                &*operation,
                runOperationModalForWindow: &*window,
                delegate: &*delegate,
                didRunSelector: sel!(printOperationDidRun:success:contextInfo:),
                contextInfo: context.cast::<c_void>()
            ];
        }
    }
}
