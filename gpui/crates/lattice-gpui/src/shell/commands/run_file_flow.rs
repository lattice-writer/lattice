//! Run: the strip chip's, ⌘R's and the palette's way to run the file in
//! front. The edited files are saved, then the file's command is typed into
//! the login shell of a Terminal tab named for the file (`terminal/panel/
//! run.rs`); Stop interrupts it. The command is the writer's own for the
//! file (kept in Settings by project folder and path) or the default for its
//! kind; nothing in the project folder is ever read as a command.

use gpui::{AppContext as _, Context, Window};
use gpui_kit::component::input::{InputEvent, InputState};
use lattice_core::run_file::{LineError, typed_line};
use lattice_i18n::{t, tr};

use super::{EditRunCommand, RunCurrentFile, StopRun};
use crate::shell::{Build, Shell};
use crate::{notices, run_file, terminal::RunRefused};

impl Shell {
    /// The file in front, when it is one the chip runs: its project folder
    /// and its path in it.
    pub(crate) fn runnable_file(&self, cx: &gpui::App) -> Option<(std::path::PathBuf, String)> {
        let root = self.root(cx)?;
        let editor = self.active_editor()?;
        let relative = editor.read(cx).relative().to_string();
        run_file::is_runnable(&root, &relative, cx).then_some((root, relative))
    }

    /// The file in front when a run command can be kept for it: any file but
    /// a document, which builds.
    pub(crate) fn run_command_file(&self, cx: &gpui::App) -> Option<(std::path::PathBuf, String)> {
        let root = self.root(cx)?;
        let relative = self.active_editor()?.read(cx).relative().to_string();
        (!run_file::is_document(&relative)).then_some((root, relative))
    }

    /// ⌘R, the chip and the palette's Run current file. A file that is a
    /// document builds, as the chip says.
    pub(in crate::shell) fn run_current_file(
        &mut self,
        _: &RunCurrentFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((root, relative)) = self.runnable_file(cx) else {
            self.build(&Build, window, cx);
            return;
        };
        run_file::look_for_uv(cx);
        let saved = self.save_editors(cx);
        let stored = run_file::stored_command(&root, &relative, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !saved.await {
                return;
            }
            let (root_task, relative_task) = (root.clone(), relative.clone());
            let template = cx
                .background_spawn(async move {
                    run_file::resolve_blocking(&root_task, &relative_task, stored)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(template) = template else {
                    notices::error(t!("Run"), t!("This file has no command to run."), cx);
                    return;
                };
                this.type_run(root, relative, template, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn type_run(
        &mut self,
        root: std::path::PathBuf,
        relative: String,
        template: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let family = run_file::shell_family();
        let shown = lattice_core::terminal::shell_cwd(&root);
        // The line, refused here rather than half-typed: the shell's folder
        // only decides whether a `cd` comes first.
        if let Err(error) = typed_line(&template, &relative, family, &shown, None) {
            notices::error(t!("Run"), tr(refusal(&error)), cx);
            return;
        }
        let name = relative.clone();
        let line = move |folder: Option<&std::path::Path>| {
            typed_line(&template, &name, family, &shown, folder).unwrap_or_default()
        };
        let result = self.terminal.update(cx, |terminal, cx| {
            terminal.run_file(&relative, line, window, cx)
        });
        match result {
            Ok(()) => {
                if !self.view_on_screen("terminal", cx) {
                    self.show_view("terminal", true, window, cx);
                }
                self.focus_terminal(window, cx);
            }
            Err(RunRefused::Busy(name)) => notices::error(
                t!("Run"),
                t!(
                    "“{name}” is still running in its terminal. Stop it first.",
                    name = name
                ),
                cx,
            ),
            Err(RunRefused::NoProject) => {}
        }
    }

    /// Stop the run of the file in front: ⌃C to its foreground job.
    pub(in crate::shell) fn stop_run(
        &mut self,
        _: &StopRun,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let relative = editor.read(cx).relative().to_string();
        self.terminal
            .update(cx, |terminal, cx| terminal.stop_run(&relative, cx));
    }

    /// Edit the file's run command in a card: Save keeps it for this file in
    /// this project, Restore default forgets the choice.
    pub(in crate::shell) fn edit_run_command(
        &mut self,
        _: &EditRunCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((root, relative)) = self.run_command_file(cx) else {
            return;
        };
        let stored = run_file::stored_command(&root, &relative, cx);
        let default = run_file::default_command(&root, &relative);
        let shown = stored
            .clone()
            .or_else(|| default.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(t!("A command, with {file} for this file"), window, cx);
            state.set_value(shown.clone(), window, cx);
            state
        });
        cx.subscribe_in(&input, window, |_, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                crate::confirm::accept_open(window, cx);
            }
        })
        .detach();
        let (save_root, save_relative, field) = (
            root.to_string_lossy().into_owned(),
            relative.clone(),
            input.clone(),
        );
        let restore_root = save_root.clone();
        let restore_relative = relative.clone();
        crate::confirm::ask(
            crate::confirm::Confirm::new(t!(
                "Run command for {file}",
                file = relative.rsplit('/').next().unwrap_or(&relative)
            ))
            .body(t!(
                "Typed into your login shell. {file} stands for this file’s path; leave the rest as you would type it."
            ))
            .input(input)
            .confirm_label(t!("Save"))
            .alternative(t!("Restore default"), move |_, cx| {
                crate::settings::update(cx, |settings| {
                    settings.set_run_command(&restore_root, &restore_relative, None)
                });
            })
            .on_confirm(move |_, cx| {
                let text = field.read(cx).value().trim().to_string();
                if text.contains(['\n', '\r']) {
                    notices::error(t!("Run"), tr(refusal(&LineError::Newline)), cx);
                    return;
                }
                // An empty field, or the default as it stood, keeps no choice.
                let unchanged = text.is_empty()
                    || (stored.is_none() && Some(&text) == default.as_ref());
                let command = (!unchanged).then_some(text);
                crate::settings::update(cx, |settings| {
                    settings.set_run_command(&save_root, &save_relative, command)
                });
            }),
            cx,
        );
    }
}

fn refusal(error: &LineError) -> &'static str {
    match error {
        LineError::ControlCharacter => lattice_i18n::n!(
            "This file’s name holds a tab or a line break, which this shell cannot be given. Rename the file to run it."
        ),
        LineError::Newline => lattice_i18n::n!("A run command is one line."),
    }
}
