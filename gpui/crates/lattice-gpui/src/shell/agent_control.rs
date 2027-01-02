//! What an outside agent's `app_change` does in a window: the same Build and
//! Stop the writer presses, and Settings opened at a row.

use futures::channel::oneshot;
use gpui::{App, Context, Window};
use lattice_settings::SettingsTab;

use super::{Build, Shell, StopBuild};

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

    /// Build, as the writer's own Build, and resolve once it is over.
    pub(super) fn start_agent_build(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<()> {
        self.build(&Build, window, cx);
        self.builds_settled(cx)
    }

    /// Stop what is compiling; false when nothing was.
    pub(super) fn stop_agent_build(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let running = self.build_task.is_some();
        self.stop_build(&StopBuild, window, cx);
        running
    }

    /// Settings, at the row that shows a setting.
    pub(super) fn show_setting(
        &mut self,
        tab: SettingsTab,
        row: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(Some(tab), window, cx);
        let entry = crate::settings::search::entries(true, None)
            .into_iter()
            .find(|entry| entry.id == Some(row));
        if let (Some(settings), Some(entry)) = (self.settings.clone(), entry) {
            settings.update(cx, |settings, cx| settings.open_entry(entry, cx));
        }
    }
}
