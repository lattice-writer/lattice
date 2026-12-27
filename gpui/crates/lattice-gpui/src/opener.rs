//! Handing a web address to the system, and hearing back whether it took
//! it: the Tauri app's opener plugin (`openUrl(...)` rejects when the
//! system could not open the link, and Papers says so with "Could not open
//! the article in your browser"). GPUI's `cx.open_url` reports nothing, so
//! the links whose failure the writer is told about open through here.
//!
//! Showing a file in the system's file manager goes through here too
//! ([`reveal`]), for the same reason a scripted run needs it: the path the
//! app asked to reveal can be kept and checked.
//!
//! On macOS that is `-[NSWorkspace openURL:]`, which answers whether a
//! handler took the address (no browser for the scheme, a malformed
//! address); elsewhere GPUI's opener, which cannot say.
//!
//! The scripted checks never reach a real browser: they put a stand-in in
//! the system's place ([`stand_in`]) that answers as they choose and keeps
//! the addresses it was handed.

use std::{path::Path, rc::Rc};

use gpui::{App, Global};

type Open = Rc<dyn Fn(&str) -> Result<(), String>>;

/// What opens addresses in the system's place, while one is installed.
struct StandIn(Open);

impl Global for StandIn {}

type Reveal = Rc<dyn Fn(&Path)>;

/// What shows a file in the system's file manager in its place, while one is
/// installed.
struct RevealStandIn(Reveal);

impl Global for RevealStandIn {}

/// Show `path` in the system's file manager with the item selected: Finder on
/// macOS (`-[NSWorkspace selectFile:inFileViewerRootedAtPath:]`, through
/// gpui's `reveal_path`), File Explorer elsewhere. A scripted run can put a
/// stand-in in its place ([`stand_in_reveal`]) and keep the path the app asked
/// for, which is how the e2e shows the tab menu reveals the built PDF itself.
pub fn reveal(path: &Path, cx: &mut App) {
    if let Some(stand_in) = cx.try_global::<RevealStandIn>() {
        (stand_in.0.clone())(path);
        return;
    }
    cx.reveal_path(path);
}

/// Put `reveal` in the file manager's place, until [`give_back_reveal`].
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn stand_in_reveal(reveal: impl Fn(&Path) + 'static, cx: &mut App) {
    cx.set_global(RevealStandIn(Rc::new(reveal)));
}

/// Give the system's file manager its place back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn give_back_reveal(cx: &mut App) {
    if cx.has_global::<RevealStandIn>() {
        cx.remove_global::<RevealStandIn>();
    }
}

/// Open `url` with the system's handler for it; `Err` with why when the
/// system did not take it.
pub fn open_url(url: &str, cx: &mut App) -> Result<(), String> {
    if let Some(stand_in) = cx.try_global::<StandIn>() {
        return (stand_in.0.clone())(url);
    }
    system_open(url, cx)
}

/// Open the file or package at `path` with its default app; `Err` with why
/// when the system did not take it. A scripted run's [`stand_in`] gets the
/// path instead.
pub fn open_file(path: &Path, cx: &mut App) -> Result<(), String> {
    if let Some(stand_in) = cx.try_global::<StandIn>() {
        return (stand_in.0.clone())(&path.to_string_lossy());
    }
    system_open_file(path, cx)
}

#[cfg(target_os = "macos")]
fn system_open_file(path: &Path, _: &mut App) -> Result<(), String> {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject, runtime::Bool};
    use objc2_foundation::NSString;

    let string = NSString::from_str(&path.to_string_lossy());
    // SAFETY: class messages on NSURL and NSWorkspace, on the main thread
    // GPUI runs on; `fileURLWithPath:` takes any string and answers a URL.
    let opened: Bool = unsafe {
        let address: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*string];
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![workspace, openURL: &*address]
    };
    if opened.as_bool() {
        Ok(())
    } else {
        Err(format!("The system could not open {}", path.display()))
    }
}

#[cfg(not(target_os = "macos"))]
fn system_open_file(path: &Path, cx: &mut App) -> Result<(), String> {
    cx.open_with_system(path);
    Ok(())
}

/// Put `open` in the system's place, until [`give_back`].
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn stand_in(open: impl Fn(&str) -> Result<(), String> + 'static, cx: &mut App) {
    cx.set_global(StandIn(Rc::new(open)));
}

/// Give the system its place back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn give_back(cx: &mut App) {
    if cx.has_global::<StandIn>() {
        cx.remove_global::<StandIn>();
    }
}

#[cfg(target_os = "macos")]
fn system_open(url: &str, _: &mut App) -> Result<(), String> {
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool},
    };
    use objc2_foundation::NSString;

    let failed = || format!("The system could not open {url}");
    let string = NSString::from_str(url);
    // SAFETY: class messages on AppKit's NSURL and NSWorkspace, on the main
    // thread GPUI runs on; `URLWithString:` answers nil for an address it
    // cannot parse, which is checked before it is used.
    unsafe {
        let address: Option<Retained<AnyObject>> =
            msg_send![class!(NSURL), URLWithString: &*string];
        let address = address.ok_or_else(failed)?;
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let opened: Bool = msg_send![workspace, openURL: &*address];
        if opened.as_bool() {
            Ok(())
        } else {
            Err(failed())
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn system_open(url: &str, cx: &mut App) -> Result<(), String> {
    cx.open_url(url);
    Ok(())
}
