//! A structured document's island page: its config, and the visual
//! editors' pages each window builds ahead of time
//! (`lattice_webview::prewarm`).

use gpui::{App, Window};
use lattice_webview::{Bundle, FileScope, IslandConfig, IslandTheme};

use super::{StructuredKind, resources};

impl StructuredKind {
    /// Its island over `bundle`, the built island pages, reading the
    /// project files in `files`.
    pub(super) fn island_config(self, bundle: FileScope, files: Option<FileScope>) -> IslandConfig {
        IslandConfig {
            name: self.island().into(),
            entry: self.entry().into(),
            bundle: Bundle::Directory(bundle),
            files,
            // The editor's ground, as the canvas lays a structured editor on it.
            ground: Some(|palette| palette.editor),
            reveal_on_ready: false,
            theme: IslandTheme::DocumentEditor,
            hibernates: true,
            // A file's visual editor is what a writer opens most, one file
            // after another: the next one's page is built ahead.
            prewarm: self.is_visual_editor(),
            sandbox: None,
            frame_script: None,
            takes_brackets: self == StructuredKind::Markdown,
            replenish: self.is_visual_editor(),
        }
    }
}

/// Build `window`'s pages for the visual editors ahead of time
/// (`lattice_webview::prewarm`), each while the view chosen for its files
/// shows it: a Markdown file's while Markdown files open in Split or
/// Preview, and a `.tex` file's Visual while that is the view chosen for
/// `.tex` files. Opening one then takes a page already loaded.
pub fn prewarm_pages(window: &mut Window, cx: &mut App) {
    let Some(scope) = resources::islands_dir().and_then(|dir| FileScope::new(dir).ok()) else {
        return;
    };
    let settings = crate::settings::get(cx);
    let markdown = settings.markdown_view != lattice_settings::MarkdownView::Source;
    let visual = settings.latex_view == lattice_settings::LatexView::Visual;
    for (kind, shown) in [
        (StructuredKind::Markdown, markdown),
        (StructuredKind::LatexVisual, visual),
    ] {
        if shown {
            let config = kind.island_config(scope.clone(), None);
            lattice_webview::prewarm(config, window, cx);
        }
    }
}

/// Markdown files now open in their source alone: no window keeps their
/// visual editor's page built ahead.
pub fn drop_markdown_pages(cx: &mut App) {
    lattice_webview::drop_spares(StructuredKind::Markdown.entry(), cx);
}

/// The Visual view is no longer chosen for `.tex` files: no window keeps
/// its page built ahead.
pub fn drop_latex_pages(cx: &mut App) {
    lattice_webview::drop_spares(StructuredKind::LatexVisual.entry(), cx);
}
