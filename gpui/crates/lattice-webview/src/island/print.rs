//! Saving an island's page as a PDF ([`Island::print_pdf`]): WebKit lays the
//! page out for print, with its `@media print` rules, paginates it onto the
//! paper size the Mac prints on by default, and writes the pages to a file,
//! with no print panel. The page decides what prints; the Markdown editor
//! prints a reading copy of the whole document (`gpui/docs/markdown.md`).
//!
//! A frame of the page that calls `window.print()` is printed the same way
//! for an owner that takes it (`saves.rs`): WKWebView does nothing for that
//! call unless its UI delegate answers the private
//! `_webView:printFrame:pdfFirstPageSize:completionHandler:`, which Wry's
//! does not, so the method is added to it here.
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

#[cfg(target_os = "macos")]
pub(super) use macos::take_frame_prints;

const NOT_READY: &str = "The page is not open.";

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::RefCell,
        ffi::c_void,
        path::{Path, PathBuf},
        rc::Rc,
        sync::OnceLock,
    };

    use block2::{Block, RcBlock};
    use futures::channel::mpsc::UnboundedSender;
    use gpui_webview::WebView;
    use objc2::{
        class, msg_send,
        rc::{Retained, Weak},
        runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSRect, NSSize, NSString};
    use wry::WebViewExtMacOS as _;

    type Done = Box<dyn FnOnce(Result<(), String>)>;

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
        (pending.done)(result);
    }

    pub(super) fn print_pdf(
        webview: &WebView,
        path: &Path,
        done: futures::channel::oneshot::Sender<Result<(), String>>,
    ) {
        let view = webview.raw().webview();
        // SAFETY: on the main thread, on the WKWebView Wry built and AppKit's
        // printing classes.
        unsafe {
            let info = print_to(path);
            let _: () = msg_send![&*info, setTopMargin: MARGIN];
            let _: () = msg_send![&*info, setBottomMargin: MARGIN];
            let _: () = msg_send![&*info, setLeftMargin: MARGIN];
            let _: () = msg_send![&*info, setRightMargin: MARGIN];
            let operation: Retained<AnyObject> =
                msg_send![&*view, printOperationWithPrintInfo: &*info];
            run(
                &view,
                &operation,
                Box::new(move |result| {
                    done.send(result).ok();
                }),
            );
        }
    }

    /// A print that saves to the PDF file `path`: the page lays out at the
    /// paper's width, and its height runs on over as many pages as it takes.
    unsafe fn print_to(path: &Path) -> Retained<AnyObject> {
        // SAFETY: AppKit's printing classes, on the caller's main thread.
        unsafe {
            let shared: Retained<AnyObject> = msg_send![class!(NSPrintInfo), sharedPrintInfo];
            let info: Retained<AnyObject> = msg_send![&*shared, copy];
            let _: () = msg_send![&*info, setJobDisposition: NSPrintSaveJob];
            let file = NSString::from_str(&path.to_string_lossy());
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*file];
            let dictionary: Retained<AnyObject> = msg_send![&*info, dictionary];
            let _: () = msg_send![&*dictionary, setObject: &*url, forKey: NSPrintJobSavingURL];
            let _: () = msg_send![&*info, setHorizontalPagination: FIT];
            let _: () = msg_send![&*info, setVerticalPagination: PAGINATE];
            let _: () = msg_send![&*info, setVerticallyCentered: Bool::NO];
            info
        }
    }

    /// Run `operation`, one of `view`'s, with no panel, and tell `done` how
    /// it went.
    unsafe fn run(view: &AnyObject, operation: &AnyObject, done: Done) {
        let Some(class) = delegate_class() else {
            done(Err("The print delegate could not be made.".to_string()));
            return;
        };
        // SAFETY: on the main thread, with a live view and its operation;
        // every object that may be nil is checked.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![view, window];
            let Some(window) = window else {
                done(Err(super::NOT_READY.to_string()));
                return;
            };
            let _: () = msg_send![operation, setShowsPrintPanel: Bool::NO];
            let _: () = msg_send![operation, setShowsProgressPanel: Bool::NO];
            // WebKit's print view comes with an empty frame, and an empty
            // frame prints blank pages.
            let printed: Option<Retained<AnyObject>> = msg_send![operation, view];
            if let Some(printed) = printed {
                let bounds: NSRect = msg_send![view, bounds];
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
                operation,
                runOperationModalForWindow: &*window,
                delegate: &*delegate,
                didRunSelector: sel!(printOperationDidRun:success:contextInfo:),
                contextInfo: context.cast::<c_void>()
            ];
        }
    }

    /// Where one web view's frame prints go: onto paper of this size, in
    /// points, each as a PDF in the temporary folder that the receiver then
    /// owns.
    struct FramePrints {
        paper: (f64, f64),
        printed: UnboundedSender<Result<PathBuf, String>>,
    }

    thread_local! {
        /// The web views whose owners take their frames' prints. AppKit
        /// calls the delegate on the main thread alone.
        static FRAME_PRINTS: RefCell<Vec<(Weak<AnyObject>, Rc<FramePrints>)>> =
            const { RefCell::new(Vec::new()) };
    }

    /// Print what `webview`'s frames ask to print from now on.
    pub(crate) fn take_frame_prints(
        webview: &WebView,
        paper: (f64, f64),
        printed: UnboundedSender<Result<PathBuf, String>>,
    ) {
        let view = webview.raw().webview();
        // SAFETY: on the main thread, on the WKWebView Wry built and the UI
        // delegate it set, which the view holds weakly and Wry keeps alive.
        unsafe {
            let view: Retained<AnyObject> = msg_send![&*view, self];
            let delegate: Option<Retained<AnyObject>> = msg_send![&*view, UIDelegate];
            let Some(delegate) = delegate else {
                log::warn!("no UI delegate to take a frame's print");
                return;
            };
            add_print_method(delegate.class());
            // WebKit asks which methods a delegate has when it is set.
            let _: () = msg_send![&*view, setUIDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*view, setUIDelegate: &*delegate];
            FRAME_PRINTS.with_borrow_mut(|all| {
                all.retain(|(held, _)| held.load().is_some());
                all.push((
                    Weak::from_retained(&view),
                    Rc::new(FramePrints { paper, printed }),
                ));
            });
        }
    }

    /// Give `class` (Wry's UI delegate) the method, once.
    fn add_print_method(class: &AnyClass) {
        type Method =
            extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &AnyObject, NSSize, &Block<dyn Fn()>);
        static ADDED: OnceLock<()> = OnceLock::new();
        ADDED.get_or_init(|| {
            // SAFETY: the function matches the selector's arguments and the
            // type encoding written for them.
            unsafe {
                objc2::ffi::class_addMethod(
                    std::ptr::from_ref(class).cast_mut(),
                    sel!(_webView:printFrame:pdfFirstPageSize:completionHandler:),
                    std::mem::transmute::<Method, Imp>(print_frame),
                    c"v@:@@{CGSize=dd}@?".as_ptr(),
                );
            }
        });
    }

    /// `window.print()` in a frame of `view`. The page hears `afterprint`
    /// once a print operation has run, whether or not it wrote the file; a
    /// call answered with no operation leaves it waiting.
    extern "C-unwind" fn print_frame(
        _: &AnyObject,
        _: Sel,
        view: &AnyObject,
        frame: &AnyObject,
        _first_page: NSSize,
        completion: &Block<dyn Fn()>,
    ) {
        let target = FRAME_PRINTS.with_borrow(|all| {
            all.iter()
                .find(|(held, _)| held.load().is_some_and(|held| std::ptr::eq(&*held, view)))
                .map(|(_, prints)| prints.clone())
        });
        // Every other web view's print does nothing, as before.
        let Some(prints) = target else {
            completion.call(());
            return;
        };
        let name = match crate::bridge::new_token() {
            Ok(name) => name,
            Err(error) => {
                prints.printed.unbounded_send(Err(error.to_string())).ok();
                completion.call(());
                return;
            }
        };
        let path = std::env::temp_dir().join(format!("lattice-print-{name}.pdf"));
        let written = path.clone();
        let (width, height) = prints.paper;
        let completion: RcBlock<dyn Fn()> = completion.copy();
        let done: Done = Box::new(move |result| {
            completion.call(());
            prints.printed.unbounded_send(result.map(|()| written)).ok();
        });
        // SAFETY: on the main thread, with the view and frame WebKit handed
        // over; the private operation is asked for only where it exists.
        unsafe {
            let prints_frames: Bool = msg_send![
                view,
                respondsToSelector: sel!(_printOperationWithPrintInfo:forFrame:)
            ];
            if !prints_frames.as_bool() {
                done(Err(
                    "This version of macOS cannot print the page.".to_string()
                ));
                return;
            }
            let info = print_to(&path);
            let _: () = msg_send![&*info, setPaperSize: NSSize::new(width, height)];
            let _: () = msg_send![&*info, setTopMargin: 0f64];
            let _: () = msg_send![&*info, setBottomMargin: 0f64];
            let _: () = msg_send![&*info, setLeftMargin: 0f64];
            let _: () = msg_send![&*info, setRightMargin: 0f64];
            let _: () = msg_send![&*info, setHorizontallyCentered: Bool::NO];
            let operation: Retained<AnyObject> =
                msg_send![view, _printOperationWithPrintInfo: &*info, forFrame: frame];
            run(view, &operation, done);
        }
    }
}
