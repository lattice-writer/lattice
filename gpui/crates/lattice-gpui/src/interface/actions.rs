//! The ways back to the default interface, which no config can hide: the
//! menu bar's Reset Interface and Default Interface for This Session, and
//! the palette's rows for them (`shell/interface_flow.rs`).

use gpui::{App, actions};
use lattice_i18n::t;
use lattice_settings::interface::Actor;
use lattice_ui::components::ToastLevel;

use crate::notices::{self, Notice, NoticeAction};

actions!(
    lattice,
    [ResetInterface, UndoInterfaceChange, DefaultInterface]
);

pub(crate) fn default_interface_checked(cx: &App) -> bool {
    super::session_default(cx)
}

pub(super) fn register(cx: &mut App) {
    cx.on_action(|_: &ResetInterface, cx| reset(Actor::Menu, cx));
    cx.on_action(|_: &UndoInterfaceChange, cx| undo(cx));
    cx.on_action(|_: &DefaultInterface, cx| {
        let on = !super::session_default(cx);
        super::set_session_default(on, cx);
        let title = if on {
            t!("Showing the default interface until Lattice quits")
        } else {
            t!("Back to your interface")
        };
        notices::show(
            Notice::new(ToastLevel::Info, title).key("interface-session-default"),
            cx,
        );
    });
}

/// Put the places back as the app starts (two hidden by default) and take every color off, with an Undo.
pub(crate) fn reset(by: Actor, cx: &mut App) {
    let was_default = super::session_default(cx);
    // A session showing the default has nothing hidden to reset to: leave
    // it, which shows the writer's interface again.
    if was_default {
        super::set_session_default(false, cx);
    }
    match super::reset_all(by, cx) {
        Some(id) => notices::show(
            Notice::new(ToastLevel::Success, t!("Interface reset to the default"))
                .key("interface-reset")
                .action(NoticeAction::new(t!("Undo"), move |_, cx| {
                    super::revert(id, cx);
                })),
            cx,
        ),
        None => notices::show(
            Notice::new(ToastLevel::Info, t!("The interface is already the default"))
                .key("interface-reset"),
            cx,
        ),
    }
}

fn undo(cx: &mut App) {
    let title = match super::undo(cx) {
        Ok(Some((_, kept))) => {
            let done = t!("Interface change undone").to_string();
            match super::kept_sentence(&kept) {
                Some(kept) => format!("{done} · {kept}"),
                None => done,
            }
        }
        Ok(None) => t!("No interface change to undo").to_string(),
        Err(error) => return notices::error(t!("Couldn’t take the change back"), error, cx),
    };
    notices::show(
        Notice::new(ToastLevel::Info, title).key("interface-undo"),
        cx,
    );
}
