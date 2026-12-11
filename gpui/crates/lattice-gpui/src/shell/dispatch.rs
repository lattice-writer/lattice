//! Shell actions sent by controls a press does not focus.

use gpui::{Action, App, Focusable as _, Window};

/// Send `action` to the shell drawn in `window`, starting at the shell's own
/// node rather than at the window's focus.
///
/// For a control a press does not focus (the status bar's items, the build
/// chip, a notice's button): `Window::dispatch_action` starts from the focus
/// path of the last frame drawn and, once the focused element is no longer in
/// it (a reply field dropped as its reply was sent), from the window's root,
/// above the shell, where none of the shell's handlers are. The press then
/// did nothing until the writer clicked into the editor. The shell's node is
/// in every frame it draws. Send only actions the shell itself handles: a
/// handler on a view inside it is not on this path.
///
/// Deferred, as `Window::dispatch_action` is: dispatched inside a click, a
/// handled action would also stop the mouse event's propagation.
pub(crate) fn to_shell(action: Box<dyn Action>, window: &Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        match super::windows::shell_of(window.window_handle(), cx) {
            Some(shell) => {
                let focus = shell.read(cx).focus_handle(cx);
                focus.dispatch_action(action.as_ref(), window, cx);
            }
            // Not a workspace window: no shell to start at.
            None => window.dispatch_action(action, cx),
        }
    });
}
