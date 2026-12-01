//! Trellis's own interface strings (a panel's menu, the drag hints, the
//! screen-reader notes) said in the interface's language, as the Tauri app's
//! `src/trellis/trellis-labels.ts` does.
//!
//! Trellis asks the table for each string as it draws it, so installing it
//! once reaches every menu and hint drawn after a language switch. The
//! messages are the Tauri app's, in the same catalog, so the two apps say a
//! panel's menu in the same words; where Trellis's own English names
//! something differently ("Dock beside stage" for the documents area, "the
//! stage"), the Tauri app's name for it is used, which is what the writer has
//! seen there.

use lattice_i18n::{space_mixed_script, t};
use trellis::runtime::labels::{Label, set_labels};

/// Install the app's words for Trellis's strings.
pub fn install() {
    set_labels(|label| {
        Some(match label {
            Label::AddAsTab => t!("Add as tab").to_string(),
            Label::Moved => t!("Moved").to_string(),
            Label::ReleaseToFocus => t!("Release to focus").to_string(),
            Label::ReleaseToFocusTarget(title) => {
                space_mixed_script(&t!("Release to focus {title}", title = title))
            }
            Label::Unavailable => t!("Unavailable").to_string(),
            Label::Workspace => t!("Workspace").to_string(),
            Label::PanelMenu => t!("Panel menu").to_string(),
            Label::ResizePanels => t!("Resize panels").to_string(),
            Label::CloseTab(title) => space_mixed_script(&t!("Close {title}", title = title)),
            Label::GroupPanels(count) => {
                t!("{count} panels. Double-click to zoom in.", count = count)
            }
            // The overview's group outline carries no hint tooltip, as the
            // Tauri app's label sets it empty for the same reason: `title=""`
            // shows none.
            Label::DoubleClickToZoomIn => String::new(),
            Label::RestoreSize => t!("Restore size").to_string(),
            Label::Maximize => t!("Maximize").to_string(),
            Label::DockBesideStage => t!("Dock beside documents").to_string(),
            Label::Dock => t!("Dock").to_string(),
            Label::Float => t!("Float").to_string(),
            Label::NewSplitRight => t!("New split right").to_string(),
            Label::NewSplitBelow => t!("New split below").to_string(),
            Label::MoveTo(title) => space_mixed_script(&t!("Move {title} to", title = title)),
            Label::Hide => t!("Hide").to_string(),
            Label::CloseView(title) => space_mixed_script(&t!("Close {title}", title = title)),
            Label::CloseOtherTabs => t!("Close other tabs").to_string(),
            Label::TheStage => t!("the documents area").to_string(),
            Label::ThisGroup => t!("this group").to_string(),
        })
    });
}
