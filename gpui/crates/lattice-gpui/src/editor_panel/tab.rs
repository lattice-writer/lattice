//! The panel as a tab of the window's layout: what it does as its tab is
//! added, shown, hidden and closed.

use gpui::{Context, Window};
use gpui_kit::component::dock::BasePanel;

use super::EditorPanel;

impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        "EditorPanel"
    }

    fn on_added_to(
        &mut self,
        _: gpui::WeakEntity<gpui_kit::component::dock::TabGroup>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.offer_view_switch(cx);
    }

    fn on_removed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.views_shown(false, window, cx);
        self.latex_views_shown(false, window, cx);
        // A structured document's page hands over its edits first.
        if !self.close_structured(cx) {
            self.flush(cx);
        }
        let root = self.project_root(cx);
        crate::status_counters::set_buffer(root.clone(), self.relative.clone(), None, cx);
        crate::annotations::orphans::set_live(&root, &self.relative, None, cx);
        let panel = gpui_kit::component::dock::PanelId::from(cx.entity_id());
        lattice_ui::dock::set_spare_tools(panel, None, cx);
        lattice_ui::dock::set_icon_saving(panel, None, cx);
    }

    /// An HTML file's preview is shown only while its tab is the displayed one.
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.views_shown(active, window, cx);
        self.latex_views_shown(active, window, cx);
        self.structured_shown(active, cx);
    }
}
