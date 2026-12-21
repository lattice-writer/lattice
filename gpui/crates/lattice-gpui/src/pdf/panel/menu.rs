//! The PDF's own items in its panel's ⋯ menu.

use gpui::{App, Entity, Window};
use lattice_i18n::t;
use lattice_ui::{
    Icon,
    components::{Menu, MenuAction},
};

use super::{PdfEvent, PdfPanel, PdfPanelKind};

impl PdfPanel {
    /// The PDF's own items at the head of its ⋯ menu, as the Tauri app's
    /// PDF panel has them (`use-trellis-bridge.ts`): Build project (⌘S
    /// saves and then builds; it has no key of its own) and Reveal cursor
    /// in PDF; a root document's tab builds that document.
    pub(crate) fn panel_menu(this: &Entity<Self>, menu: Menu, cx: &App) -> Menu {
        let panel = this.read(cx);
        let emit = |event: fn(Option<String>) -> PdfEvent, document: Option<String>| {
            let panel = this.downgrade();
            move |_: &mut Window, cx: &mut App| {
                panel
                    .update(cx, |_, cx| cx.emit(event(document.clone())))
                    .ok();
            }
        };
        let (save, reveal) = if cfg!(target_os = "macos") {
            ("⌘S", "⇧⌘J")
        } else {
            ("Ctrl+S", "Ctrl+Shift+J")
        };
        // The column has no control of its own, and the toolbar's ⋯ folds
        // away in a narrow panel, so this menu is where it can always be
        // closed and brought back.
        let viewer = match &panel.kind {
            PdfPanelKind::Live => panel.live_view().clone(),
            PdfPanelKind::Root(_) | PdfPanelKind::File(_) => panel.view.clone(),
        };
        let shown = viewer.read(cx).thumbnails_shown();
        let thumbnails = MenuAction::new(
            if shown {
                t!("Hide PDF page thumbnails")
            } else {
                t!("Show PDF page thumbnails")
            },
            move |_: &mut Window, cx: &mut App| {
                viewer.update(cx, |view, cx| view.toggle_thumbnails(cx));
            },
        )
        .icon(Icon::LAYOUT_PANEL_LEFT);
        let menu = match &panel.kind {
            PdfPanelKind::Live => menu
                .item(
                    MenuAction::new(
                        t!("Build project"),
                        emit(|document| PdfEvent::Build { document }, None),
                    )
                    .shortcut(save),
                )
                .item(
                    MenuAction::new(
                        t!("Reveal cursor in PDF"),
                        emit(|document| PdfEvent::RevealCursor { document }, None),
                    )
                    .shortcut(reveal),
                )
                .item(thumbnails),
            PdfPanelKind::Root(document) => menu
                .item(MenuAction::new(
                    t!("Build this document"),
                    emit(
                        |document| PdfEvent::Build { document },
                        Some(document.clone()),
                    ),
                ))
                .item(thumbnails),
            PdfPanelKind::File(_) => menu.item(thumbnails),
        };
        menu
    }
}
