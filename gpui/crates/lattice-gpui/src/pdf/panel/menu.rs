//! The PDF's own items in its panel's ⋯ menu.

use gpui::{App, Entity, Window};
use lattice_i18n::t;
use lattice_ui::components::{Menu, MenuAction};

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
        match &panel.kind {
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
                ),
            PdfPanelKind::Root(document) => menu.item(MenuAction::new(
                t!("Build this document"),
                emit(
                    |document| PdfEvent::Build { document },
                    Some(document.clone()),
                ),
            )),
            PdfPanelKind::File(_) => menu,
        }
    }
}
