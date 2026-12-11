//! Building a page inside a window asks macOS for nothing. Wry asked to
//! activate the app as it built every page, so a page built while the app
//! was in the background (a spare built ahead of time, `island/spare.rs`)
//! could bring it in front of the app the person was using, and an e2e run's
//! app in front of another run's (`patches/lb-wry-child-keeps-front.diff`).
//!
//! No harness: AppKit makes windows, and WebKit its views, only on the main
//! thread, where this `main` runs.

#[cfg(target_os = "macos")]
fn main() {
    let asked = macos::activation_asks_while_building_a_page();
    if asked > 0 {
        eprintln!(
            "test building a page inside a window ... FAILED: it asked macOS to activate the app {asked} time(s)"
        );
        std::process::exit(1);
    }
    println!("test building a page inside a window asks macOS for nothing ... ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod macos {
    use std::{cell::Cell, ffi::c_void, ptr::NonNull};

    use objc2::{
        class, msg_send,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use wry::raw_window_handle::{
        AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
    };

    thread_local! {
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    // Counted and never passed on: a request that reached macOS could bring
    // this process in front of whatever the person running the tests uses.
    extern "C-unwind" fn activate(_: &AnyObject, _: Sel) {
        ASKED.set(ASKED.get() + 1);
    }

    extern "C-unwind" fn activate_ignoring_other_apps(_: &AnyObject, _: Sel, _: Bool) {
        ASKED.set(ASKED.get() + 1);
    }

    /// The window's content view, which Lattice's islands build their pages
    /// in as children (gpui-webview's `WebView::build`).
    struct ContentView(NonNull<c_void>);

    impl HasWindowHandle for ContentView {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(self.0));
            // SAFETY: the view belongs to a window that outlives the page.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    /// How many times building a hidden page, as a spare is built, in a
    /// window asked to activate the app (`activate` since macOS 14,
    /// `activateIgnoringOtherApps:` before it).
    pub fn activation_asks_while_building_a_page() -> usize {
        let application = AnyClass::get(c"NSApplication").expect("AppKit is loaded");
        // SAFETY: on the main thread, before anything else sends either
        // message; each function has its method's signature (`- (void)activate`,
        // `- (void)activateIgnoringOtherApps:(BOOL)flag`).
        unsafe {
            if let Some(method) = application.instance_method(sel!(activate)) {
                method.set_implementation(std::mem::transmute::<
                    extern "C-unwind" fn(&AnyObject, Sel),
                    Imp,
                >(activate));
            }
            let method = application
                .instance_method(sel!(activateIgnoringOtherApps:))
                .expect("NSApplication answers activateIgnoringOtherApps:");
            method.set_implementation(std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, Bool),
                Imp,
            >(activate_ignoring_other_apps));
        }

        // SAFETY: AppKit's own classes and selectors, on the main thread.
        let content = unsafe {
            let _: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, 480.0));
            let window: *mut AnyObject = msg_send![class!(NSWindow), alloc];
            // Titled (1), buffered (2); never ordered in, so nothing shows.
            let window: *mut AnyObject = msg_send![
                window,
                initWithContentRect: frame,
                styleMask: 1usize,
                backing: 2usize,
                defer: Bool::NO
            ];
            let content: *mut AnyObject = msg_send![window, contentView];
            ContentView(NonNull::new(content.cast()).expect("a window has a content view"))
        };

        let page = wry::WebViewBuilder::new()
            .with_html("<p>A page built ahead of time.</p>")
            .with_visible(false)
            .build_as_child(&content)
            .expect("building a page in the window");
        let asked = ASKED.get();
        drop(page);
        asked
    }
}
