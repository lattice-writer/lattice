//! ⌘[ and ⌘] in a page that binds them.
//!
//! GPUI's view answers `performKeyEquivalent:` itself and never asks the views
//! inside it, so a chord the keymap binds anywhere above a page is gone before
//! the page has it: ⌘[ and ⌘] ran the app's Back and Forward, and the visual
//! Markdown editor's zoom never ran. With the keyboard in a page marked here,
//! GPUI's view declines those two, and AppKit, finding no menu item for them,
//! sends the press to the page as a key down. A press handed straight to
//! `-[NSWindow sendEvent:]` is never offered as an equivalent, so a scenario
//! sends these through the application.

use gpui_webview::WebView;

/// Give the page both chords ahead of GPUI's view, as the module says.
#[cfg(target_os = "macos")]
pub(crate) fn give_page_brackets(webview: &WebView) {
    use objc2::{
        class, ffi, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::NSString;
    use std::{ffi::c_void, sync::OnceLock};
    use wry::WebViewExtMacOS as _;

    /// The key a marked page's view holds a value under.
    static TAKES_BRACKETS: u8 = 0;
    fn mark() -> *const c_void {
        std::ptr::from_ref(&TAKES_BRACKETS).cast()
    }
    /// GPUI's own answer to `performKeyEquivalent:`.
    static GPUI_ANSWER: OnceLock<Imp> = OnceLock::new();
    /// `NSEventModifierFlagShift`, `…Control`, `…Option` and `…Command`.
    const SHIFT: usize = 1 << 17;
    const CONTROL: usize = 1 << 18;
    const OPTION: usize = 1 << 19;
    const COMMAND: usize = 1 << 20;

    extern "C-unwind" fn key_equivalent(this: &AnyObject, cmd: Sel, event: &AnyObject) -> Bool {
        // SAFETY: on the main thread; `event` is a key-down NSEvent, and every
        // object is checked before it is used.
        unsafe {
            let flags: usize = msg_send![event, modifierFlags];
            if flags & (SHIFT | CONTROL | OPTION | COMMAND) == COMMAND {
                let characters: Option<Retained<NSString>> =
                    msg_send![event, charactersIgnoringModifiers];
                if characters.is_some_and(|c| matches!(c.to_string().as_str(), "[" | "]")) {
                    let window: *mut AnyObject = msg_send![this, window];
                    let mut view: *mut AnyObject = if window.is_null() {
                        std::ptr::null_mut()
                    } else {
                        msg_send![window, firstResponder]
                    };
                    while !view.is_null() {
                        let is_view: Bool = msg_send![view, isKindOfClass: class!(NSView)];
                        if !is_view.as_bool() {
                            break;
                        }
                        if !ffi::objc_getAssociatedObject(view, mark()).is_null() {
                            return Bool::NO;
                        }
                        view = msg_send![view, superview];
                    }
                }
            }
            let Some(&answer) = GPUI_ANSWER.get() else {
                return Bool::NO;
            };
            let answer: extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> Bool =
                std::mem::transmute(answer);
            answer(this, cmd, event)
        }
    }

    let view = webview.raw().webview();
    let view = Retained::as_ptr(&view).cast::<AnyObject>().cast_mut();
    // SAFETY: on the main thread. The mark is the view itself, not retained,
    // and the replacement matches `- (BOOL)performKeyEquivalent:(NSEvent *)`.
    unsafe {
        ffi::objc_setAssociatedObject(view, mark(), view, ffi::OBJC_ASSOCIATION_ASSIGN);
        GPUI_ANSWER.get_or_init(|| {
            let method = AnyClass::get(c"GPUIView")
                .and_then(|class| class.instance_method(sel!(performKeyEquivalent:)))
                .expect("GPUI's view answers performKeyEquivalent:");
            let replacement: Imp = std::mem::transmute(
                key_equivalent as extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> Bool,
            );
            method.set_implementation(replacement)
        });
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn give_page_brackets(_: &WebView) {}
