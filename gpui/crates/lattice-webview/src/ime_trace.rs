//! A trace of what the input method says to a page's view, for chasing a
//! text doubling that only a real input method (Pinyin) shows. Off unless
//! the app turns it on ([`set_enabled`]; the Beta build does).
//!
//! The page's view (Wry's class, a `WKWebView`) is AppKit's text-input client:
//! the input method calls `setMarkedText:`, `insertText:`, `unmarkText` and
//! asks for `markedRange`, `selectedRange`, the text and rectangle of a
//! range. Each call goes to the app's log (a warning of this crate, which the
//! log keeps) as the method, its ranges and a length. Never a character: a
//! trace of someone's typing must be safe to send.
//!
//! Range queries are logged only while a composition is open (from
//! `setMarkedText:` to `insertText:` or `unmarkText`); AppKit asks for them
//! on every selection change, which would drown the trace.

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

static ENABLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static COMPOSING: Cell<bool> = const { Cell::new(false) };
}

/// Turn the trace on or off for the process.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// A range as `location+length`, or `none` for AppKit's "no range"
/// (`NSNotFound`, which a request for the whole selection uses).
pub fn describe_range(location: usize, length: usize) -> String {
    if location == isize::MAX as usize || location == usize::MAX {
        "none".to_string()
    } else {
        format!("{location}+{length}")
    }
}

pub(crate) fn trace(line: std::fmt::Arguments) {
    if enabled() {
        log::warn!("ime trace: {line}");
    }
}

#[cfg(target_os = "macos")]
pub(crate) use macos::install;

/// A commit: `insertText:replacementRange:` ends the composition.
pub(crate) fn inserted_text(length: usize, replacement: (usize, usize)) {
    if enabled() {
        COMPOSING.with(|c| c.set(false));
        trace(format_args!(
            "insertText length={length} replacement={}",
            describe_range(replacement.0, replacement.1)
        ));
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use objc2::{
        ffi, msg_send,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSRange, NSRect};
    use std::sync::atomic::AtomicUsize;

    fn superclass() -> Option<&'static AnyClass> {
        AnyClass::get(c"WryWebView").and_then(AnyClass::superclass)
    }

    fn describe(range: NSRange) -> String {
        describe_range(range.location, range.length)
    }

    /// The length of an NSString or NSAttributedString, in UTF-16 units.
    ///
    /// SAFETY: `text` is nil or one of those two classes, on the main thread.
    unsafe fn length_of(text: *mut AnyObject) -> usize {
        if text.is_null() {
            return 0;
        }
        unsafe { msg_send![text, length] }
    }

    fn composing() -> bool {
        COMPOSING.with(Cell::get)
    }

    extern "C-unwind" fn set_marked_text(
        this: &AnyObject,
        _: Sel,
        text: *mut AnyObject,
        selected: NSRange,
        replacement: NSRange,
    ) {
        // SAFETY: main thread; `text` is what AppKit passes.
        unsafe {
            if enabled() {
                COMPOSING.with(|c| c.set(true));
                trace(format_args!(
                    "setMarkedText length={} selected={} replacement={}",
                    length_of(text),
                    describe(selected),
                    describe(replacement)
                ));
            }
            if let Some(superclass) = superclass() {
                let _: () = msg_send![super(this, superclass), setMarkedText: text, selectedRange: selected, replacementRange: replacement];
            }
        }
    }

    extern "C-unwind" fn unmark_text(this: &AnyObject, _: Sel) {
        // SAFETY: main thread.
        unsafe {
            trace(format_args!("unmarkText"));
            COMPOSING.with(|c| c.set(false));
            if let Some(superclass) = superclass() {
                let _: () = msg_send![super(this, superclass), unmarkText];
            }
        }
    }

    extern "C-unwind" fn has_marked_text(this: &AnyObject, _: Sel) -> Bool {
        // SAFETY: main thread.
        unsafe {
            let Some(superclass) = superclass() else {
                return Bool::NO;
            };
            let has: Bool = msg_send![super(this, superclass), hasMarkedText];
            if composing() {
                trace(format_args!("hasMarkedText -> {}", has.as_bool()));
            }
            has
        }
    }

    extern "C-unwind" fn marked_range(this: &AnyObject, _: Sel) -> NSRange {
        // SAFETY: main thread.
        unsafe {
            let Some(superclass) = superclass() else {
                return NSRange::new(isize::MAX as usize, 0);
            };
            let range: NSRange = msg_send![super(this, superclass), markedRange];
            if composing() {
                trace(format_args!("markedRange -> {}", describe(range)));
            }
            range
        }
    }

    extern "C-unwind" fn selected_range(this: &AnyObject, _: Sel) -> NSRange {
        // SAFETY: main thread.
        unsafe {
            let Some(superclass) = superclass() else {
                return NSRange::new(isize::MAX as usize, 0);
            };
            let range: NSRange = msg_send![super(this, superclass), selectedRange];
            if composing() {
                trace(format_args!("selectedRange -> {}", describe(range)));
            }
            range
        }
    }

    extern "C-unwind" fn attributed_substring(
        this: &AnyObject,
        _: Sel,
        proposed: NSRange,
        actual: *mut NSRange,
    ) -> *mut AnyObject {
        // SAFETY: main thread; `actual` is nil or AppKit's out-pointer.
        unsafe {
            let Some(superclass) = superclass() else {
                return std::ptr::null_mut();
            };
            let text: *mut AnyObject = msg_send![super(this, superclass), attributedSubstringForProposedRange: proposed, actualRange: actual];
            if composing() {
                let actual = if actual.is_null() {
                    "none".to_string()
                } else {
                    describe(*actual)
                };
                trace(format_args!(
                    "attributedSubstringForProposedRange proposed={} actual={} -> length={}",
                    describe(proposed),
                    actual,
                    length_of(text)
                ));
            }
            text
        }
    }

    extern "C-unwind" fn first_rect(
        this: &AnyObject,
        _: Sel,
        range: NSRange,
        actual: *mut NSRange,
    ) -> NSRect {
        // SAFETY: main thread; `actual` is nil or AppKit's out-pointer.
        unsafe {
            let Some(superclass) = superclass() else {
                return NSRect::default();
            };
            let rect: NSRect = msg_send![super(this, superclass), firstRectForCharacterRange: range, actualRange: actual];
            if composing() {
                let actual = if actual.is_null() {
                    "none".to_string()
                } else {
                    describe(*actual)
                };
                trace(format_args!(
                    "firstRectForCharacterRange range={} actual={} -> origin=({:.0},{:.0}) size=({:.0},{:.0})",
                    describe(range),
                    actual,
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height
                ));
            }
            rect
        }
    }

    extern "C-unwind" fn key_down(this: &AnyObject, _: Sel, event: *mut AnyObject) {
        // SAFETY: main thread; `event` is the NSEvent AppKit delivers.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !enabled() {
                let _: () = msg_send![super(this, superclass), keyDown: event];
                return;
            }
            let key_code: u16 = msg_send![event, keyCode];
            let modifiers: usize = msg_send![event, modifierFlags];
            let before: Bool = msg_send![this, hasMarkedText];
            let _: () = msg_send![super(this, superclass), keyDown: event];
            let after: Bool = msg_send![this, hasMarkedText];
            trace(format_args!(
                "keyDown keyCode={key_code} modifiers={:#x} marked {} -> {}",
                modifiers >> 16,
                before.as_bool(),
                after.as_bool()
            ));
        }
    }

    /// The `-[NSTextInputContext handleEvent:]` this process started with.
    static ORIGINAL_HANDLE_EVENT: AtomicUsize = AtomicUsize::new(0);

    extern "C-unwind" fn handle_event(this: &AnyObject, sel: Sel, event: *mut AnyObject) -> Bool {
        // SAFETY: main thread; the original is the method this replaced.
        unsafe {
            let original = ORIGINAL_HANDLE_EVENT.load(Ordering::Relaxed);
            if original == 0 {
                return Bool::NO;
            }
            let original: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool =
                std::mem::transmute(original);
            let handled = original(this, sel, event);
            if enabled() {
                let client: *mut AnyObject = msg_send![this, client];
                let page: Bool = match AnyClass::get(c"WryWebView") {
                    Some(wry) if !client.is_null() => msg_send![client, isKindOfClass: wry],
                    _ => Bool::NO,
                };
                if page.as_bool() {
                    let key_code: u16 = msg_send![event, keyCode];
                    trace(format_args!(
                        "handleEvent keyCode={key_code} -> {}",
                        handled.as_bool()
                    ));
                }
            }
            handled
        }
    }

    /// Put the traced methods on Wry's page view class, which overrides none
    /// of them, and wrap the input context's `handleEvent:` once. Each is a
    /// pass-through to WKWebView's own while the trace is off.
    ///
    /// SAFETY: on the main thread, once per process; each function matches
    /// its selector's signature.
    pub(crate) unsafe fn install(class: *mut AnyClass) {
        let range = <NSRange as objc2::Encode>::ENCODING.to_string();
        let rect = <NSRect as objc2::Encode>::ENCODING.to_string();
        unsafe {
            let methods: [(Sel, Imp, String); 8] = [
                (
                    sel!(setMarkedText:selectedRange:replacementRange:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject, NSRange, NSRange),
                        Imp,
                    >(set_marked_text),
                    format!("v@:@{range}{range}\0"),
                ),
                (
                    sel!(unmarkText),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel), Imp>(unmark_text),
                    "v@:\0".to_string(),
                ),
                (
                    sel!(hasMarkedText),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(
                        has_marked_text,
                    ),
                    "B@:\0".to_string(),
                ),
                (
                    sel!(markedRange),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSRange, Imp>(
                        marked_range,
                    ),
                    format!("{range}@:\0"),
                ),
                (
                    sel!(selectedRange),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSRange, Imp>(
                        selected_range,
                    ),
                    format!("{range}@:\0"),
                ),
                (
                    sel!(attributedSubstringForProposedRange:actualRange:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(
                            &AnyObject,
                            Sel,
                            NSRange,
                            *mut NSRange,
                        ) -> *mut AnyObject,
                        Imp,
                    >(attributed_substring),
                    format!("@@:{range}^{range}\0"),
                ),
                (
                    sel!(firstRectForCharacterRange:actualRange:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, NSRange, *mut NSRange) -> NSRect,
                        Imp,
                    >(first_rect),
                    format!("{rect}@:{range}^{range}\0"),
                ),
                (
                    sel!(keyDown:),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(
                        key_down,
                    ),
                    "v@:@\0".to_string(),
                ),
            ];
            for (selector, imp, types) in methods {
                if !ffi::class_addMethod(class, selector, imp, types.as_ptr().cast()).as_bool() {
                    log::warn!("WryWebView already answers {selector:?}; its input is not traced");
                }
            }
            let context = AnyClass::get(c"NSTextInputContext").map(|c| c as *const AnyClass);
            if let Some(context) = context {
                let selector = sel!(handleEvent:);
                let method = ffi::class_getInstanceMethod(context.cast_mut(), selector);
                if !method.is_null() {
                    let wrapper: Imp = std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool,
                        Imp,
                    >(handle_event);
                    let original = ffi::method_setImplementation(method, wrapper);
                    // `Imp` is an `Option` of a function pointer; a method that
                    // had no implementation stays 0 and is passed over.
                    ORIGINAL_HANDLE_EVENT.store(
                        original.map_or(0, |original| original as usize),
                        Ordering::Relaxed,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_reads_location_plus_length() {
        assert_eq!(describe_range(3, 2), "3+2");
        assert_eq!(describe_range(0, 0), "0+0");
    }

    #[test]
    fn no_range_reads_none() {
        assert_eq!(describe_range(isize::MAX as usize, 0), "none");
        assert_eq!(describe_range(usize::MAX, 0), "none");
    }
}
