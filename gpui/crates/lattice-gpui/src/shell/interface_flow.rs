//! The interface config's palette rows and the window actions behind the
//! title bar buttons it can hide: a hidden button's command stays here, so
//! hiding the Git, Track changes or Project history button never removes
//! the thing it did. Reset interface and Undo last interface change are
//! global actions (`crate::interface`); the rows are here so the palette,
//! a way back that is never hidden, reaches them.

use gpui::{Context, InteractiveElement as _, Window, actions};
use lattice_i18n::t;
use lattice_settings::SettingsTab;

use super::{
    Shell,
    commands::{Command, CommandContext, Section},
    parts::Part,
};
use crate::interface::{DefaultInterface, ResetInterface, UndoInterfaceChange};

actions!(
    lattice,
    [CustomizeInterface, OpenGitPanel, ToggleTrackChanges]
);

/// This part keeps no window state.
struct InterfaceFlow;

impl Shell {
    fn customize_interface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(Some(SettingsTab::Appearance), window, cx);
    }
}

fn commands(context: &CommandContext, out: &mut Vec<Command>) {
    out.push(
        Command::new(
            "customize-interface",
            t!("Customize the interface…"),
            Section::Appearance,
            CustomizeInterface,
        )
        .keywords("hide show button recolor title bar status bar region"),
    );
    out.push(
        Command::new(
            "reset-interface",
            t!("Reset interface"),
            Section::Appearance,
            ResetInterface,
        )
        .keywords("show everything default colors"),
    );
    out.push(Command::new(
        "undo-interface-change",
        t!("Undo last interface change"),
        Section::Appearance,
        UndoInterfaceChange,
    ));
    out.push(Command::new(
        "default-interface-session",
        t!("Default interface for this session"),
        Section::Appearance,
        DefaultInterface,
    ));
    if context.in_project {
        out.push(Command::new(
            "open-git",
            t!("Git status and commit"),
            Section::Project,
            OpenGitPanel,
        ));
        out.push(Command::new(
            "toggle-track-changes",
            t!("Track changes"),
            Section::Edit,
            ToggleTrackChanges,
        ));
    }
}

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(InterfaceFlow),
    views: &[],
    actions: |element, cx| {
        element
            .on_action(cx.listener(|this, _: &CustomizeInterface, window, cx| {
                this.customize_interface(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &OpenGitPanel, window, cx| this.open_git(None, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleTrackChanges, _, cx| this.toggle_review_mode(cx)),
            )
    },
    commands,
};
