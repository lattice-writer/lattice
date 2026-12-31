//! The question a project asks as it opens when its file says shell escape
//! is on and this computer has no answer (the Tauri app's
//! `shell-escape-question.ts`): a notice that leaves the editor free. Closing
//! it keeps shell escape off.

use std::path::{Path, PathBuf};

use gpui::{App, Context, WeakEntity, Window};
use lattice_core::project;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::Shell;
use crate::notices::{self, Notice, NoticeAction};

/// What every window's question about the project at `root` starts with.
pub(crate) fn question_prefix(root: &Path) -> String {
    format!("shell-escape:{}\u{0}", root.display())
}

fn answer(
    shell: &WeakEntity<Shell>,
    root: &Path,
    project_id: &str,
    allow: bool,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let shows_it = |shell: &Shell, cx: &App| shell.root(cx).as_deref() == Some(root);
    if !shell
        .upgrade()
        .is_some_and(|shell| shows_it(shell.read(cx), cx))
    {
        return;
    }
    if let Err(error) = project::answer_shell_escape(root, project_id, allow) {
        notices::error(t!("Could not save the setting"), error, cx);
        return;
    }
    let (Some(window), true) = (window, allow) else {
        return;
    };
    shell
        .update(cx, |shell, cx| {
            if let Some(project) = shell.project.clone() {
                project.update(cx, |project, cx| project.reload_manifest(cx));
                shell.build_forced(window, cx);
            }
        })
        .ok();
}

impl Shell {
    /// Retract this window's question, as it stops showing the project.
    pub(super) fn drop_shell_escape_question(&mut self, cx: &mut App) {
        if let Some(key) = self.shell_escape_question.take() {
            notices::dismiss(&key, cx);
        }
    }

    /// Retract every question about what the project may run.
    pub(super) fn drop_permission_questions(&mut self, cx: &mut App) {
        self.drop_shell_escape_question(cx);
        self.drop_latexmkrc_question(cx);
    }

    pub(super) fn ask_shell_escape(
        &mut self,
        root: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !project::shell_escape_question(&root) {
            return;
        }
        let Some(project_id) = self
            .project
            .as_ref()
            .map(|project| project.read(cx).manifest().project_id.clone())
        else {
            return;
        };
        let name = super::windows::project_display_name(&root);
        let shell = cx.entity().downgrade();
        let choice = |label: &'static str, allow: bool| {
            let (shell, root, project_id) = (shell.clone(), root.clone(), project_id.clone());
            NoticeAction::new(label, move |window, cx| {
                answer(&shell, &root, &project_id, allow, Some(window), cx)
            })
        };
        let allow = choice(super::build_permissions::allow_label(), true);
        let keep = choice(t!("Keep off"), false);
        let window = window.window_handle().window_id();
        let key = format!("{}{}", question_prefix(&root), window.as_u64());
        self.shell_escape_question = Some(key.clone());
        notices::show(
            Notice::new(ToastLevel::Warning, t!("{name} asks to allow shell escape", name = name))
                .source(t!("Builds"))
                .detail(t!(
                    "Its builds could then run any program on this computer. Allow it only if you trust where the project came from."
                ))
                .key(key)
                .only_in(window)
                .persistent()
                // The safe answer leads, in the notice's one filled button.
                .action(keep)
                .action(allow)
                .on_dismiss(move |cx| answer(&shell, &root, &project_id, false, None, cx)),
            cx,
        );
    }
}
