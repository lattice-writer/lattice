//! A trace of what the input method says to a page's view, for chasing a
//! text doubling that only a real input method (Pinyin) shows. Off unless
//! the app turns it on ([`set_enabled`]; the unscripted Beta build does).
//!
//! The page's view (Wry's class, a `WKWebView`) is AppKit's text-input
//! client. The input method calls `setMarkedText:`, `insertText:` and
//! `unmarkText`, and asks where the marked text is through the
//! completion-handler variants `WKWebView` adopts from AppKit's private
//! `NSTextInputClient_Async` (`markedRangeWithCompletionHandler:` and its
//! siblings); WebKit's synchronous `markedRange` and the like are stubs that
//! answer "nothing" and are never what the input method reads, so they are
//! not wrapped. Each call, and each ask and answer of a query, goes to `logs/lattice.log` (a warning of this
//! crate) as the method, its ranges and a length. Never a character, and no
//! key code, which maps one to one to a letter.
//!
//! Only while a composition is open (from `setMarkedText:` to the commit,
//! `unmarkText` or an empty `setMarkedText:`) and for a few calls after it,
//! so a second insert of the same text is still seen. A query is logged when it is asked, with its range, and its answer only for a logged ask: WebKit answers from the web process, possibly after the composition moved on, so the order of asks, answers and the input method's own calls is what tells a stale answer from a fresh one. Queries use up none of the four calls; only the input method's own calls do. Outside that, typing
//! logs nothing: the log keeps 300 entries and cuts `lattice.log` past 1 MB.
//!
//! What the page's own editor did meanwhile (its composition events and each
//! change to its DOM) comes from the page and goes to the same log, on every
//! system, as `page` says.

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) mod page;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// How many calls are still logged after a composition ends.
const TAIL: u8 = 4;

/// Whether a composition is open, and how many calls after one ended are
/// still to be logged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tracker {
    composing: bool,
    tail: u8,
}

impl Tracker {
    /// Whether the next call is logged; a call after the composition uses up
    /// one of the tail.
    fn takes(&mut self) -> bool {
        if self.composing {
            return true;
        }
        if self.tail > 0 {
            self.tail -= 1;
            return true;
        }
        false
    }

    /// Whether a query asked now is traced: the same window as [`takes`],
    /// but asking uses up none of the tail, which counts the input method's
    /// own calls only.
    fn active(&self) -> bool {
        self.composing || self.tail > 0
    }

    /// `setMarkedText:` of `length` UTF-16 units: an empty one cancels.
    fn marked(&mut self, length: usize) {
        if length > 0 {
            *self = Tracker {
                composing: true,
                tail: 0,
            };
        } else {
            self.ended();
        }
    }

    fn ended(&mut self) {
        if self.composing {
            *self = Tracker {
                composing: false,
                tail: TAIL,
            };
        }
    }
}

thread_local! {
    static TRACKER: Cell<Tracker> = const { Cell::new(Tracker { composing: false, tail: 0 }) };
}

fn with_tracker<R>(f: impl FnOnce(&mut Tracker) -> R) -> R {
    TRACKER.with(|cell| {
        let mut tracker = cell.get();
        let result = f(&mut tracker);
        cell.set(tracker);
        result
    })
}

/// Turn the trace on or off for the process.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// A range as `location+length`, or `none` for AppKit's "no range"
/// (`NSNotFound`, `NSIntegerMax`).
pub fn describe_range(location: usize, length: usize) -> String {
    if location == isize::MAX as usize {
        "none".to_string()
    } else {
        format!("{location}+{length}")
    }
}

/// Log one call of the input method's own, if the trace is on and a
/// composition is, or just was, open.
fn trace(line: std::fmt::Arguments) {
    if enabled() && with_tracker(Tracker::takes) {
        emit(line);
    }
}

fn emit(line: std::fmt::Arguments) {
    log::warn!("ime trace: {line}");
}

/// Whether a range query asked now is traced. The ask decides, so its answer
/// (which WebKit may send after the composition moved on) is logged for a
/// logged ask only, and a stale answer can be told from a fresh one by where
/// its ask sits among `setMarkedText` and `insertText`.
fn trace_ask(line: std::fmt::Arguments) -> bool {
    if enabled() && with_tracker(|tracker| tracker.active()) {
        emit(line);
        true
    } else {
        false
    }
}

/// The commit, `insertText:replacementRange:`: it ends the composition.
pub(crate) fn inserted_text(length: usize, replacement: (usize, usize)) {
    if !enabled() {
        return;
    }
    trace(format_args!(
        "insertText length={length} replacement={}",
        describe_range(replacement.0, replacement.1)
    ));
    with_tracker(Tracker::ended);
}

#[cfg(target_os = "macos")]
pub(crate) use macos::install;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use block2::{Block, RcBlock};
    use objc2::{
        ffi, msg_send,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSRange, NSRect};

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
                let length = length_of(text);
                with_tracker(|tracker| tracker.marked(length));
                trace(format_args!(
                    "setMarkedText length={length} selected={} replacement={}",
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
            if enabled() {
                trace(format_args!("unmarkText"));
                with_tracker(Tracker::ended);
            }
            if let Some(superclass) = superclass() {
                let _: () = msg_send![super(this, superclass), unmarkText];
            }
        }
    }

    /// A key the input method passed on instead of taking, such as
    /// `insertNewline:` for Return once the marked text is committed. The
    /// selector's name, never the key.
    extern "C-unwind" fn do_command(this: &AnyObject, _: Sel, selector: Sel) {
        // SAFETY: main thread.
        unsafe {
            trace(format_args!("doCommandBySelector {selector:?}"));
            if let Some(superclass) = superclass() {
                let _: () = msg_send![super(this, superclass), doCommandBySelector: selector];
            }
        }
    }

    extern "C-unwind" fn marked_range(
        this: &AnyObject,
        _: Sel,
        handler: *mut Block<dyn Fn(NSRange)>,
    ) {
        // SAFETY: main thread; `handler` is the block AppKit passes, copied
        // so the wrapper may outlive this call.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !trace_ask(format_args!("markedRange asked")) {
                let _: () =
                    msg_send![super(this, superclass), markedRangeWithCompletionHandler: handler];
                return;
            }
            let Some(original) = RcBlock::copy(handler) else {
                return;
            };
            let wrapper: RcBlock<dyn Fn(NSRange)> = RcBlock::new(move |range: NSRange| {
                emit(format_args!("markedRange answered {}", describe(range)));
                original.call((range,));
            });
            let _: () =
                msg_send![super(this, superclass), markedRangeWithCompletionHandler: &*wrapper];
        }
    }

    extern "C-unwind" fn selected_range(
        this: &AnyObject,
        _: Sel,
        handler: *mut Block<dyn Fn(NSRange)>,
    ) {
        // SAFETY: as `marked_range`.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !trace_ask(format_args!("selectedRange asked")) {
                let _: () =
                    msg_send![super(this, superclass), selectedRangeWithCompletionHandler: handler];
                return;
            }
            let Some(original) = RcBlock::copy(handler) else {
                return;
            };
            let wrapper: RcBlock<dyn Fn(NSRange)> = RcBlock::new(move |range: NSRange| {
                emit(format_args!("selectedRange answered {}", describe(range)));
                original.call((range,));
            });
            let _: () =
                msg_send![super(this, superclass), selectedRangeWithCompletionHandler: &*wrapper];
        }
    }

    extern "C-unwind" fn has_marked_text(
        this: &AnyObject,
        _: Sel,
        handler: *mut Block<dyn Fn(Bool)>,
    ) {
        // SAFETY: as `marked_range`.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !trace_ask(format_args!("hasMarkedText asked")) {
                let _: () =
                    msg_send![super(this, superclass), hasMarkedTextWithCompletionHandler: handler];
                return;
            }
            let Some(original) = RcBlock::copy(handler) else {
                return;
            };
            let wrapper: RcBlock<dyn Fn(Bool)> = RcBlock::new(move |has: Bool| {
                emit(format_args!("hasMarkedText answered {}", has.as_bool()));
                original.call((has,));
            });
            let _: () =
                msg_send![super(this, superclass), hasMarkedTextWithCompletionHandler: &*wrapper];
        }
    }

    extern "C-unwind" fn attributed_substring(
        this: &AnyObject,
        _: Sel,
        proposed: NSRange,
        handler: *mut Block<dyn Fn(*mut AnyObject, NSRange)>,
    ) {
        // SAFETY: as `marked_range`; the string is only measured.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !trace_ask(format_args!(
                "attributedSubstringForProposedRange asked proposed={}",
                describe(proposed)
            )) {
                let _: () = msg_send![super(this, superclass), attributedSubstringForProposedRange: proposed, completionHandler: handler];
                return;
            }
            let Some(original) = RcBlock::copy(handler) else {
                return;
            };
            let wrapper: RcBlock<dyn Fn(*mut AnyObject, NSRange)> =
                RcBlock::new(move |text: *mut AnyObject, actual: NSRange| {
                    emit(format_args!(
                        "attributedSubstringForProposedRange answered actual={} length={}",
                        describe(actual),
                        length_of(text)
                    ));
                    original.call((text, actual));
                });
            let _: () = msg_send![super(this, superclass), attributedSubstringForProposedRange: proposed, completionHandler: &*wrapper];
        }
    }

    extern "C-unwind" fn first_rect(
        this: &AnyObject,
        _: Sel,
        range: NSRange,
        handler: *mut Block<dyn Fn(NSRect, NSRange)>,
    ) {
        // SAFETY: as `marked_range`.
        unsafe {
            let Some(superclass) = superclass() else {
                return;
            };
            if !trace_ask(format_args!(
                "firstRectForCharacterRange asked range={}",
                describe(range)
            )) {
                let _: () = msg_send![super(this, superclass), firstRectForCharacterRange: range, completionHandler: handler];
                return;
            }
            let Some(original) = RcBlock::copy(handler) else {
                return;
            };
            let wrapper: RcBlock<dyn Fn(NSRect, NSRange)> = RcBlock::new(
                move |rect: NSRect, actual: NSRange| {
                    emit(format_args!(
                        "firstRectForCharacterRange answered actual={} origin=({:.0},{:.0}) size=({:.0},{:.0})",
                        describe(actual),
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height
                    ));
                    original.call((rect, actual));
                },
            );
            let _: () = msg_send![super(this, superclass), firstRectForCharacterRange: range, completionHandler: &*wrapper];
        }
    }

    /// Put the traced methods on Wry's page view class, which overrides none
    /// of them. Each passes to WKWebView's own after logging.
    ///
    /// SAFETY: on the main thread, once per process; each function matches
    /// its selector's signature.
    pub(crate) unsafe fn install(class: *mut AnyClass) {
        let range = <NSRange as objc2::Encode>::ENCODING.to_string();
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
                    sel!(doCommandBySelector:),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, Sel), Imp>(
                        do_command,
                    ),
                    "v@::\0".to_string(),
                ),
                (
                    sel!(markedRangeWithCompletionHandler:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, *mut Block<dyn Fn(NSRange)>),
                        Imp,
                    >(marked_range),
                    "v@:@?\0".to_string(),
                ),
                (
                    sel!(selectedRangeWithCompletionHandler:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, *mut Block<dyn Fn(NSRange)>),
                        Imp,
                    >(selected_range),
                    "v@:@?\0".to_string(),
                ),
                (
                    sel!(hasMarkedTextWithCompletionHandler:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(&AnyObject, Sel, *mut Block<dyn Fn(Bool)>),
                        Imp,
                    >(has_marked_text),
                    "v@:@?\0".to_string(),
                ),
                (
                    sel!(attributedSubstringForProposedRange:completionHandler:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(
                            &AnyObject,
                            Sel,
                            NSRange,
                            *mut Block<dyn Fn(*mut AnyObject, NSRange)>,
                        ),
                        Imp,
                    >(attributed_substring),
                    format!("v@:{range}@?\0"),
                ),
                (
                    sel!(firstRectForCharacterRange:completionHandler:),
                    std::mem::transmute::<
                        extern "C-unwind" fn(
                            &AnyObject,
                            Sel,
                            NSRange,
                            *mut Block<dyn Fn(NSRect, NSRange)>,
                        ),
                        Imp,
                    >(first_rect),
                    format!("v@:{range}@?\0"),
                ),
            ];
            for (selector, imp, types) in methods {
                if !ffi::class_addMethod(class, selector, imp, types.as_ptr().cast()).as_bool() {
                    log::warn!("WryWebView already answers {selector:?}; its input is not traced");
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
    }

    #[test]
    fn typing_outside_a_composition_logs_nothing() {
        let mut tracker = Tracker::default();
        assert!(!tracker.takes());
        assert!(!tracker.takes());
    }

    #[test]
    fn a_composition_logs_until_it_ends_and_then_four_more_calls() {
        let mut tracker = Tracker::default();
        tracker.marked(3);
        assert!(tracker.takes());
        assert!(tracker.takes());
        tracker.ended();
        let after: Vec<bool> = (0..6).map(|_| tracker.takes()).collect();
        assert_eq!(after, [true, true, true, true, false, false]);
    }

    #[test]
    fn asking_a_query_uses_up_none_of_the_tail() {
        let mut tracker = Tracker::default();
        tracker.marked(3);
        tracker.ended();
        for _ in 0..10 {
            assert!(tracker.active());
        }
        let own_calls: Vec<bool> = (0..5).map(|_| tracker.takes()).collect();
        assert_eq!(own_calls, [true, true, true, true, false]);
        assert!(!tracker.active());
    }

    #[test]
    fn an_empty_marked_text_cancels_the_composition() {
        let mut tracker = Tracker::default();
        tracker.marked(2);
        tracker.marked(0);
        assert!(!tracker.composing);
        assert_eq!(tracker.tail, TAIL);
    }

    #[test]
    fn ending_when_nothing_was_open_starts_no_tail() {
        let mut tracker = Tracker::default();
        tracker.ended();
        assert_eq!(tracker, Tracker::default());
    }
}
