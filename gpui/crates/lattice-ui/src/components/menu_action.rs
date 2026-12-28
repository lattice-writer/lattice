//! One of a menu's items, as a builder: its label, what it runs, its keys,
//! its check, a secondary action at its end, and how it looks.

use std::rc::Rc;

use gpui::{Action, App, AsKeystroke as _, FocusHandle, KeyContext, SharedString, Window};

use super::menu_list::Action0;
use crate::Icon;

/// One of a menu's items: its label, what it runs, and how it looks.
pub struct MenuAction {
    pub(super) label: SharedString,
    pub(super) detail: Option<SharedString>,
    pub(super) icon: Option<Icon>,
    pub(super) shortcut: Option<SharedString>,
    pub(super) command: Option<Box<dyn Action>>,
    pub(super) command_focus: Option<FocusHandle>,
    pub(super) checked: Option<bool>,
    pub(super) secondary: Option<Secondary>,
    pub(super) removal: Option<Secondary>,
    pub(super) disabled: bool,
    pub(super) tooltip: Option<SharedString>,
    pub(super) destructive: bool,
    pub(super) run: Action0,
}

/// A row's secondary action: its glyph, the glyph's tooltip, and what it runs.
pub(super) struct Secondary {
    pub(super) icon: Icon,
    pub(super) label: SharedString,
    pub(super) run: Action0,
}

impl MenuAction {
    pub fn new(
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            detail: None,
            icon: None,
            shortcut: None,
            command: None,
            command_focus: None,
            checked: None,
            secondary: None,
            removal: None,
            disabled: false,
            tooltip: None,
            destructive: false,
            run: Rc::new(run),
        }
    }

    /// An item that runs `command` on the focus the menu interrupted (the
    /// menu closes first, giving it back), its keys shown at the end.
    pub fn dispatch(label: impl Into<SharedString>, command: Box<dyn Action>) -> Self {
        let run = command.boxed_clone();
        let mut this = Self::new(label, move |window, cx| {
            window.dispatch_action(run.boxed_clone(), cx)
        });
        this.command = Some(command);
        this
    }

    /// [`MenuAction::dispatch`] on `focus` rather than the focus the menu
    /// interrupted: a panel's ⋯ item runs on its panel, wherever focus was.
    pub fn dispatch_on(
        label: impl Into<SharedString>,
        command: Box<dyn Action>,
        focus: FocusHandle,
    ) -> Self {
        let run = command.boxed_clone();
        let target = focus.clone();
        let mut this = Self::new(label, move |window, cx| {
            target.focus(window, cx);
            window.dispatch_action(run.boxed_clone(), cx)
        });
        this.command = Some(command);
        this.command_focus = Some(focus);
        this
    }

    /// A second, quieter line under the label: what tells this row from one
    /// with the same label.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// A second action on the row, `icon` at its end with `label` as its
    /// tooltip. It runs as the row does: the menu closes first.
    pub fn secondary(
        mut self,
        icon: Icon,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.secondary = Some(Secondary {
            icon,
            label: label.into(),
            run: Rc::new(run),
        });
        self
    }

    /// A × at the row's end that appears while the row is lit (the pointer
    /// over it or the keys on it), with `label` as its tooltip; Delete or
    /// Backspace on the lit row runs it too. It removes what the row shows,
    /// so unlike the secondary action the menu stays open.
    pub fn removal(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.removal = Some(Secondary {
            icon: Icon::CLOSE,
            label: label.into(),
            run: Rc::new(run),
        });
        self
    }

    /// A checkable item, and whether it is checked now.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The row's tooltip: on a disabled item, why it is off.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

/// The keys bound to `command` where `context` is focused, else anywhere,
/// spelled as the menus spell them (`⌘B`, `Ctrl+B`).
pub(super) fn keys_for(
    command: &dyn Action,
    context: Option<&FocusHandle>,
    window: &Window,
) -> Option<String> {
    let binding = context
        .and_then(|focus| window.highest_precedence_binding_for_action_in(command, focus))
        .or_else(|| {
            window.highest_precedence_binding_for_action_in_context(command, KeyContext::default())
        })?;
    let key = binding.keystrokes().first()?;
    Some(gpui_kit::component::kbd::Kbd::format(key.as_keystroke()))
}
