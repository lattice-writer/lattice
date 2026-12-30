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

/// The notice asking about the project at `root`.
pub(crate) fn question_key(root: &Path) -> String {
    format!("shell-escape:{}", root.display())
}

fn answer(
    shell: &WeakEntity<Shell>,
    root: &Path,
    allow: bool,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    if let Err(error) = project::answer_shell_escape(root, allow) {
        notices::error(t!("Could not save the setting"), error, cx);
        return;
    }
    let (Some(window), true) = (window, allow) else {
        return;
    };
    shell
        .update(cx, |shell, cx| {
            if shell.root(cx).as_deref() != Some(root) {
                return;
            }
            if let Some(project) = shell.project.clone() {
                project.update(cx, |project, cx| project.reload_manifest(cx));
                shell.build_forced(window, cx);
            }
        })
        .ok();
}

impl Shell {
    pub(super) fn ask_shell_escape(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if !project::shell_escape_question(&root) {
            return;
        }
        let name = super::windows::project_display_name(&root);
        let shell = cx.entity().downgrade();
        let allow = {
            let (shell, root) = (shell.clone(), root.clone());
            let label = if cfg!(target_os = "macos") {
                t!("Allow on this Mac")
            } else {
                t!("Allow on this computer")
            };
            NoticeAction::new(label, move |window, cx| {
                answer(&shell, &root, true, Some(window), cx)
            })
        };
        let keep = {
            let (shell, root) = (shell.clone(), root.clone());
            NoticeAction::new(t!("Keep off"), move |_, cx| {
                answer(&shell, &root, false, None, cx)
            })
        };
        let key = question_key(&root);
        notices::show(
            Notice::new(ToastLevel::Warning, t!("{name} asks to allow shell escape", name = name))
                .source(t!("Builds"))
                .detail(t!(
                    "Its builds could then run any program on this computer. Allow it only if you trust where the project came from."
                ))
                .key(key)
                .persistent()
                .action(allow)
                .action(keep)
                .on_dismiss(move |cx| answer(&shell, &root, false, None, cx)),
            cx,
        );
    }
}
