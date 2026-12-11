//! Opening Settings over the window, or bringing it to a page, and what it
//! asks of the window (closing, cleaning the build files).

use gpui::{App, AppContext as _, Context, Window};

use super::Shell;

/// How long Settings must stay open before its AI page is built ahead and
/// the agent service started for it: a quick look at one page, or a click
/// straight to Providers (which builds the page itself), pays for neither.
const AI_PAGE_AHEAD_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

impl Shell {
    /// Open Settings (on `tab`, else where it was left), or bring it to
    /// that page if it is open.
    pub(crate) fn open_settings(
        &mut self,
        tab: Option<lattice_settings::SettingsTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = &self.settings {
            if let Some(tab) = tab {
                settings.update(cx, |settings, cx| settings.open_tab(tab, cx));
            }
            return;
        }
        // Not over a sheet still writing to the project: closing Settings
        // would give the keyboard to the editor while that sheet is up.
        if self.overlay_writing(cx) {
            return;
        }
        self.palette = None;
        self.shortcuts = None;
        let weak = cx.entity().downgrade();
        let providers = self.agent.settings.clone();
        let project = self.project.clone();
        let live = Some(self.live_preview.clone());
        let view = cx.new(|cx| {
            crate::settings::SettingsDialog::new(weak, providers, project, live, tab, window, cx)
        });
        view.update(cx, |dialog, cx| dialog.sync_providers(cx));
        cx.subscribe_in(
            &view,
            window,
            |this, _, event: &crate::settings::SettingsEvent, window, cx| match event {
                crate::settings::SettingsEvent::Close => {
                    this.close_settings(cx);
                    this.focus_front(window, cx);
                }
                crate::settings::SettingsEvent::CleanBuildFiles => {
                    window.dispatch_action(Box::new(super::CleanBuildFiles), cx)
                }
            },
        )
        .detach();
        let dialog = view.clone();
        window.on_next_frame(move |window, cx| {
            dialog.update(cx, |dialog, cx| dialog.focus_search(window, cx))
        });
        self.settings = Some(view);
        // Held composing before the dialog is first drawn: the first page
        // (Providers' own) would otherwise move the dialog to another
        // layer under the open dialog, which can flash the whole window.
        if let Some(stale) = self.settings_anchor.take() {
            stale.release(cx);
        }
        self.settings_anchor = lattice_webview::CompositionAnchor::hold(window);
        self.prepare_ai_pages(window, cx);
        cx.notify();
    }

    /// Settings › Agent › MCP, at its list of agents on this computer, each
    /// with a Connect: the title bar's plug menu and the palette bring the
    /// writer here to connect another agent.
    pub(crate) fn open_connect_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use lattice_settings::SettingsTab;
        self.open_settings(Some(SettingsTab::Mcp), window, cx);
        let entry = crate::settings::search::entries(false, None)
            .into_iter()
            .find(|entry| entry.id == Some("mcp-agents"));
        if let (Some(settings), Some(entry)) = (self.settings.clone(), entry) {
            settings.update(cx, |settings, cx| settings.open_entry(entry, cx));
        }
    }

    /// Settings' AI pages (Providers, MCP, Skills, Usage) are slow to first
    /// draw: Synara's page loads in a webview of its own and its service may
    /// not run yet. Once Settings has stayed open a moment, the page is built
    /// ahead, hidden, and the service is started, so the first click on one
    /// of them finds both ready.
    fn prepare_ai_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let surface = self.agent.settings.clone();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AI_PAGE_AHEAD_AFTER).await;
            if this
                .update(cx, |this, _| this.settings.is_none())
                .unwrap_or(true)
            {
                return;
            }
            handle
                .update(cx, |_, window, cx| {
                    if surface.read(cx).root().is_none() {
                        return;
                    }
                    surface.update(cx, |surface, cx| surface.build_ahead(window, cx));
                    crate::agent::runtime::AgentRuntime::get(cx)
                        .ensure_ready(cx)
                        .detach();
                })
                .ok();
        })
        .detach();
    }

    /// Close Settings, its Providers page off screen at once.
    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = None;
        if let Some(anchor) = self.settings_anchor.take() {
            anchor.release(cx);
        }
        // A page built ahead and never taken goes with the dialog.
        crate::agent::SynaraSurface::drop_ahead(cx);
        self.agent
            .settings
            .update(cx, |surface, cx| surface.set_shown(false, cx));
        cx.notify();
    }

    /// Whether Settings is open, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub(crate) fn settings_open(&self) -> bool {
        self.settings.is_some()
    }

    /// Whether this window is cleaning its build files, and building, for
    /// Settings' Clean button.
    pub(crate) fn settings_busy(&self, _: &App) -> (bool, bool) {
        (self.cleaning, self.build_task.is_some())
    }
}
