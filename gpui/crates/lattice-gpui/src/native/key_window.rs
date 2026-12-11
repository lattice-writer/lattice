//! A stand-in for AppKit's key and main window in a scenario run, while a
//! foreground section has a window in front but macOS would not make the app
//! active.
//!
//! A foreground section activates the app and makes its window key
//! (`bring_to_front`). macOS refuses that while another app's window holds
//! the front for itself, such as a system password prompt left open, and an
//! inactive app has no key or main window: `-[NSApplication keyWindow]` and
//! `mainWindow` answer nil. Keys sent to the window itself still arrive, but
//! everything AppKit routes by those two answers is lost: a menu item's
//! action with no target (Edit › Paste's `paste:`, which is how WebKit takes
//! ⌘V) finds no first responder to send it to, and GPUI, which takes its
//! active window from `mainWindow`, has none to dispatch a menu's action to.
//! On a Mac left in that state every step that presses a menu's key
//! equivalent failed.
//!
//! So in a scenario run the two answers are the window the section brought
//! to the front whenever AppKit has none and the app is not active, which is
//! what they would be had macOS activated it. AppKit's own reads of its key
//! window inside `sendEvent:` do not go through the method and stay nil, so
//! a key equivalent still skips the window's views and goes to the main
//! menu; a webview takes ⌘V only as the menu's `paste:` anyway.

use std::{cell::RefCell, sync::OnceLock};

use objc2::{
    class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};

thread_local! {
    /// The window the current foreground section brought to the front. Weak,
    /// so a window the section closes is never handed out after it is gone.
    static STAND_IN: RefCell<Option<Weak<AnyObject>>> = const { RefCell::new(None) };
}
/// `-[NSApplication keyWindow]` as AppKit has it.
static KEY_WINDOW: OnceLock<Imp> = OnceLock::new();
/// `-[NSApplication mainWindow]` as AppKit has it.
static MAIN_WINDOW: OnceLock<Imp> = OnceLock::new();

/// Answer AppKit's key and main window with the stand-in when it has none.
/// Called before GPUI starts, in a scenario run only; until a foreground
/// section names a window (`stand_in`) both answer as AppKit does.
pub fn use_stand_in_key_window() {
    unsafe extern "C-unwind" fn key_window(app: &AnyObject, sel: Sel) -> *mut AnyObject {
        unsafe { answer(&KEY_WINDOW, app, sel) }
    }
    unsafe extern "C-unwind" fn main_window(app: &AnyObject, sel: Sel) -> *mut AnyObject {
        unsafe { answer(&MAIN_WINDOW, app, sel) }
    }
    let class: &AnyClass = class!(NSApplication);
    for (selector, original, replacement) in [
        (
            sel!(keyWindow),
            &KEY_WINDOW,
            key_window as unsafe extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject,
        ),
        (sel!(mainWindow), &MAIN_WINDOW, main_window),
    ] {
        let Some(method) = class.instance_method(selector) else {
            log::warn!("NSApplication has no {selector:?}; no window stands in for it");
            continue;
        };
        // The original goes in first: the replacement calls it from the
        // moment it is installed.
        let _ = original.set(method.implementation());
        unsafe {
            method.set_implementation(std::mem::transmute::<
                unsafe extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject,
                Imp,
            >(replacement));
        }
    }
}

/// The window a foreground section brought to the front, or none as the
/// section ends and the app goes back to the background.
pub(super) fn stand_in(window: Option<&AnyObject>) {
    let window = window.map(Weak::new);
    STAND_IN.with(|stand_in| *stand_in.borrow_mut() = window);
}

impl super::Native {
    /// Whether this is the window AppKit names its key window, the one a
    /// menu item's action with no target goes to (Edit › Paste's `paste:`);
    /// for the scripted checks. GPUI's `is_window_active` cannot tell, since
    /// the lab's assumed key window (`GPUI_LAB_ASSUME_KEY`) makes every
    /// window report itself active.
    pub fn is_key_window(self) -> bool {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let key: *mut AnyObject = msg_send![app, keyWindow];
            key == self.window
        }
    }
}

unsafe fn answer(original: &OnceLock<Imp>, app: &AnyObject, sel: Sel) -> *mut AnyObject {
    unsafe {
        let original: unsafe extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject =
            std::mem::transmute(*original.get().expect("set before the method was replaced"));
        let window = original(app, sel);
        if !window.is_null() {
            return window;
        }
        let active: Bool = msg_send![app, isActive];
        if active.as_bool() {
            return window;
        }
        let stand_in = STAND_IN
            .try_with(|stand_in| stand_in.borrow().as_ref().and_then(Weak::load))
            .ok()
            .flatten();
        let Some(stand_in) = stand_in else {
            return window;
        };
        let visible: bool = msg_send![&*stand_in, isVisible];
        if visible {
            Retained::autorelease_ptr(stand_in)
        } else {
            window
        }
    }
}
