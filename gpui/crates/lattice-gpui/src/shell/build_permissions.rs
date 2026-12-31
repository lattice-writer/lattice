//! What a build asks the writer's permission for (the Tauri app's
//! `use-build-permissions.ts`): the project's latexmkrc, which it did not
//! run, asked about as soon as a build says so, and shell escape, offered
//! beside the error that needs it.

use std::path::{Path, PathBuf};

use gpui::{App, Context, WeakEntity, Window};
use lattice_core::models::Diagnostic;
use lattice_core::project;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::Shell;
use super::build::BuildRequest;
use crate::notices::{self, Notice, NoticeAction};

const NOT_RUN: Option<&str> = Some("latexmkrc-not-run");

fn answer(
    shell: &WeakEntity<Shell>,
    root: &Path,
    project_id: &str,
    version: &str,
    document: &str,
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
    if let Err(error) = project::answer_latexmkrc(root, project_id, version, allow) {
        notices::error(t!("Could not save the setting"), error, cx);
        return;
    }
    let (Some(window), true) = (window, allow) else {
        return;
    };
    shell
        .update(cx, |shell, cx| shell.build_allowed(document, window, cx))
        .ok();
}

impl Shell {
    /// Retract this window's question, as it stops showing the project.
    pub(super) fn drop_latexmkrc_question(&mut self, cx: &mut App) {
        if let Some(key) = self.latexmkrc_question.take() {
            notices::dismiss(&key, cx);
        }
    }

    /// Ask about the rc file a build left out, unless it has been answered.
    pub(super) fn ask_latexmkrc(
        &mut self,
        diagnostics: &[Diagnostic],
        document: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let refused = diagnostics.iter().find(|diagnostic| {
            diagnostic.code == NOT_RUN
                && diagnostic
                    .params
                    .get("ask")
                    .is_some_and(|ask| ask == "true")
        });
        let (Some(refused), Some(project)) = (refused, self.project.as_ref()) else {
            self.drop_latexmkrc_question(cx);
            return;
        };
        let (root, project_id) = {
            let project = project.read(cx);
            (
                project.root().to_path_buf(),
                project.manifest().project_id.clone(),
            )
        };
        let param = |name| refused.params.get(name).cloned().unwrap_or_default();
        let (file, version) = (param("file"), param("version"));
        let name = super::windows::project_display_name(&root);
        let shell = cx.entity().downgrade();
        let document = document.to_string();
        let choice = |label: &'static str, allow: bool| {
            let (shell, root) = (shell.clone(), root.clone());
            let (project_id, version) = (project_id.clone(), version.clone());
            let document = document.clone();
            NoticeAction::new(label, move |window, cx| {
                answer(
                    &shell,
                    &root,
                    &project_id,
                    &version,
                    &document,
                    allow,
                    Some(window),
                    cx,
                )
            })
        };
        let allow = choice(allow_label(), true);
        let keep = choice(t!("Keep off"), false);
        let window = window.window_handle().window_id();
        let key = format!("latexmkrc:{}\u{0}{}", root.display(), window.as_u64());
        self.latexmkrc_question = Some(key.clone());
        notices::show(
            Notice::new(
                ToastLevel::Warning,
                t!("{name}’s {file} was not run", name = name, file = file),
            )
            .source(t!("Builds"))
            .detail(t!(
                "It can run any program on this computer. Allow it only if you trust where the project came from."
            ))
            .key(key)
            .only_in(window)
            .persistent()
            // The safe answer leads, in the notice's one filled button.
            .action(keep)
            .action(allow)
            .on_dismiss(move |cx| {
                answer(&shell, &root, &project_id, &version, "", false, None, cx)
            }),
            cx,
        );
    }

    /// Build the document whose build asked once more, as its own root: the
    /// file in front may have changed since, and would be built instead. The
    /// main document stays as it is, and a file since gone is refused.
    fn build_allowed(&mut self, document: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.build_once.ask(document, true);
        self.run_build(BuildRequest::once(), window, cx);
    }

    /// Allow what `permission` names, and build again.
    pub(super) fn allow_for_build(
        &mut self,
        permission: &Permission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let shown = project.read(cx);
        // A button drawn for a project the window has since left does nothing.
        if !permission.is_for(shown.root(), &shown.manifest().project_id) {
            return;
        }
        let (root, project_id) = &permission.project;
        let allowed = match &permission.version {
            Some(version) => {
                self.drop_latexmkrc_question(cx);
                project::answer_latexmkrc(root, project_id, version, true)
            }
            None => {
                self.drop_shell_escape_question(cx);
                project::answer_shell_escape(root, project_id, true).map(drop)
            }
        };
        match allowed {
            Ok(()) => {
                project.update(cx, |project, cx| project.reload_manifest(cx));
                self.build_allowed(&permission.document, window, cx);
            }
            Err(error) => notices::error(t!("Could not save the setting"), error, cx),
        }
    }
}

/// What one Allow button gives, fixed when it was drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Permission {
    /// The built project's folder and id.
    pub project: (PathBuf, String),
    /// The document whose build said so.
    pub document: String,
    /// The latexmkrc bytes to allow; `None` for shell escape.
    pub version: Option<String>,
}

impl Permission {
    /// `None` for a message that asks for no permission.
    pub(crate) fn asked_by(
        diagnostic: &Diagnostic,
        project: &(PathBuf, String),
        document: &str,
    ) -> Option<Self> {
        let version = if diagnostic.code == NOT_RUN {
            Some(diagnostic.params.get("version")?.clone())
        } else if diagnostic.params.contains_key("shellEscape") {
            None
        } else {
            return None;
        };
        Some(Self {
            project: project.clone(),
            document: document.get(..0).unwrap_or_default().to_string(),
            version,
        })
    }

    fn is_for(&self, root: &Path, project_id: &str) -> bool {
        self.project.0 == root && self.project.1 == project_id
    }
}

/// The words of the button that gives a project a permission here.
pub(crate) fn allow_label() -> &'static str {
    if cfg!(target_os = "macos") {
        t!("Allow on this Mac")
    } else {
        t!("Allow on this computer")
    }
}

/// The words of the button beside an error that needs shell escape.
pub(crate) fn shell_escape_label() -> &'static str {
    if cfg!(target_os = "macos") {
        t!("Allow shell escape on this Mac")
    } else {
        t!("Allow shell escape on this computer")
    }
}

#[cfg(test)]
mod tests;
