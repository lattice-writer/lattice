//! What a build asks the writer's permission for (the Tauri app's
//! `use-build-permissions.ts`): the project's latexmkrc, which it did not
//! run, asked about as soon as a build says so, and shell escape, offered
//! beside the error that needs it.

use std::path::Path;

use gpui::{App, Context, WeakEntity, Window};
use lattice_core::models::Diagnostic;
use lattice_core::project::{self, ManifestSettings};
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::Shell;
use crate::notices::{self, Notice, NoticeAction};

const NOT_RUN: Option<&str> = Some("latexmkrc-not-run");

fn answer(
    shell: &WeakEntity<Shell>,
    root: &Path,
    project_id: &str,
    version: &str,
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
        .update(cx, |shell, cx| shell.build_forced(window, cx))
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
        let choice = |label: &'static str, allow: bool| {
            let (shell, root) = (shell.clone(), root.clone());
            let (project_id, version) = (project_id.clone(), version.clone());
            NoticeAction::new(label, move |window, cx| {
                answer(
                    &shell,
                    &root,
                    &project_id,
                    &version,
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
                answer(&shell, &root, &project_id, &version, false, None, cx)
            }),
            cx,
        );
    }

    /// Allow what the build's message at `ix` needs, and build again.
    pub(super) fn allow_for_build(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let diagnostic = self
            .build_panel
            .read(cx)
            .last()
            .and_then(|last| last.diagnostics.get(ix).cloned());
        let (Some(diagnostic), Some(project)) = (diagnostic, self.project.clone()) else {
            return;
        };
        let root = project.read(cx).root().to_path_buf();
        let project_id = project.read(cx).manifest().project_id.clone();
        let allowed = if diagnostic.code == NOT_RUN {
            self.drop_latexmkrc_question(cx);
            let version = diagnostic.params.get("version").map_or("", String::as_str);
            project::answer_latexmkrc(&root, &project_id, version, true)
        } else {
            self.drop_shell_escape_question(cx);
            let settings = ManifestSettings {
                trusted: Some(true),
                shown_project: Some(project_id),
                ..ManifestSettings::default()
            };
            project::update_manifest_settings(&root, settings).map(drop)
        };
        match allowed {
            Ok(()) => {
                project.update(cx, |project, cx| project.reload_manifest(cx));
                self.build_forced(window, cx);
            }
            Err(error) => notices::error(t!("Could not save the setting"), error, cx),
        }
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
