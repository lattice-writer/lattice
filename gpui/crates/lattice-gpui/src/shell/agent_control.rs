//! What an outside agent's `app_change` does in a window: the same Build and
//! Stop the writer presses, and Settings opened at a row.

use std::path::Path;

use futures::channel::oneshot;
use gpui::{App, Context, Window};
use lattice_settings::SettingsTab;

use super::{Shell, StopBuild, build::BuildRequest};

/// Every window showing the project at `root` reads its manifest again.
pub(crate) fn reload_manifests(root: &Path, cx: &mut App) {
    for handle in cx.windows() {
        let Some(project) =
            super::windows::shell_of(handle, cx).and_then(|shell| shell.read(cx).project.clone())
        else {
            continue;
        };
        if project.read(cx).root() == root {
            project.update(cx, |project, cx| project.reload_manifest(cx));
        }
    }
}

impl Shell {
    /// Whether Build has a document to compile.
    pub(super) fn can_build(&self, cx: &App) -> bool {
        self.project.as_ref().is_some_and(|project| {
            project.read(cx).main_document().is_some()
                || self
                    .open_document(cx)
                    .is_some_and(|(_, compilable)| compilable)
        })
    }

    /// Build, as Build does but leaving the writer's view and keyboard where
    /// they are, and resolve once it is over.
    pub(super) fn start_agent_build(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<()> {
        self.run_build(BuildRequest::agent(), window, cx);
        self.builds_settled(cx)
    }

    /// Stop what is compiling; false when nothing was.
    pub(super) fn stop_agent_build(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let running = self.build_task.is_some();
        self.stop_build(&StopBuild, window, cx);
        running
    }

    /// Settings, at the row that shows a setting; false when it did not
    /// open there.
    pub(super) fn show_setting(
        &mut self,
        tab: SettingsTab,
        row: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_settings(Some(tab), window, cx);
        let entry = crate::settings::search::entries(self.project.is_some(), None)
            .into_iter()
            .find(|entry| entry.id == Some(row));
        let (Some(settings), Some(entry)) = (self.settings.clone(), entry) else {
            return false;
        };
        settings.update(cx, |settings, cx| settings.open_entry(entry, cx));
        true
    }
}
