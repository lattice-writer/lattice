//! Which app and window are in front: what a scenario's foreground sections
//! (`scenario/input_lock.rs`) and its screenshots arrange.

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::{
    class, msg_send,
    runtime::{AnyObject, Bool},
};
use objc2_foundation::NSString;

use super::{Native, key_window};

/// Whether `bring_to_front` leaves the app inactive (`refuse_activation`).
static ACTIVATION_REFUSED: AtomicBool = AtomicBool::new(false);

/// Put the window above every other window without activating the app, so
/// it draws while the keyboard stays where it is.
pub fn order_front(native: Native) {
    unsafe {
        let _: () = msg_send![native.window, orderFrontRegardless];
    }
}

/// Put the window in front of everything and make it key, so macOS neither
/// occludes it (which stops its display link) nor GPUI throttles it as an
/// inactive window while a scenario measures it. Lattice's lab does the same
/// for WebKit with `LATTICE_WK_NOOCC`. Where macOS will not make the app
/// active, the window stands in as AppKit's key and main window until the
/// app goes back to the background (`native/key_window.rs`).
pub fn bring_to_front(native: Native) {
    const FLOATING_WINDOW_LEVEL: isize = 3;
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !ACTIVATION_REFUSED.load(Ordering::Relaxed) {
            let _: () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
        }
        let _: () = msg_send![native.window, setLevel: FLOATING_WINDOW_LEVEL];
        let _: () = msg_send![native.window, orderFrontRegardless];
        let _: () = msg_send![native.window, makeKeyWindow];
        key_window::stand_in(Some(&*native.window));
    }
}

/// While the returned value lives, `bring_to_front` brings its window to the
/// front without activating the app, as macOS does while another app's
/// window holds the front, so a scripted check can exercise the stand-in on
/// any Mac.
pub fn refuse_activation() -> RefusedActivation {
    ACTIVATION_REFUSED.store(true, Ordering::Relaxed);
    RefusedActivation(())
}

#[must_use = "activation stays refused only while it lives"]
pub struct RefusedActivation(());

impl Drop for RefusedActivation {
    fn drop(&mut self) {
        ACTIVATION_REFUSED.store(false, Ordering::Relaxed);
    }
}

/// Whether this app is the active one, whose key window takes the keyboard.
pub fn app_is_active() -> bool {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let active: Bool = msg_send![app, isActive];
        active.as_bool()
    }
}

/// Put this app in the background, its windows no longer key
/// (`scenario/input_lock.rs`), by giving the front to Finder.
///
/// `-[NSApplication deactivate]` alone leaves the app active: on macOS 27,
/// after the scenario's first foreground section the app read as active for
/// every later step, while activating another app took the front from it at
/// once and kept it there. Finder, not the app in front before the section,
/// because that one can be another scenario run's app, which would then read
/// as active outside a section of its own; Finder always runs. Without it,
/// this falls back to `deactivate`.
pub fn deactivate_app() {
    key_window::stand_in(None);
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let active: Bool = msg_send![app, isActive];
        if !active.as_bool() {
            return;
        }
        let bundle = NSString::from_str("com.apple.finder");
        let running: *mut AnyObject = msg_send![
            class!(NSRunningApplication),
            runningApplicationsWithBundleIdentifier: &*bundle
        ];
        let finder: *mut AnyObject = if running.is_null() {
            std::ptr::null_mut()
        } else {
            msg_send![running, firstObject]
        };
        if !finder.is_null() {
            let handed: Bool = msg_send![finder, activateWithOptions: 0usize];
            if handed.as_bool() {
                return;
            }
        }
        let _: () = msg_send![app, deactivate];
    }
}
