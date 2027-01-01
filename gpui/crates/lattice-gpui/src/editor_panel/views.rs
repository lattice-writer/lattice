//! An HTML, Markdown or `.bib` file's three views, as the Tauri app's file
//! panel has them (`src/app/document-view-modes.ts`,
//! `trellis-header-tools.tsx`): Edit (the source), Split (the source beside
//! its preview) and Preview (the preview alone). Each HTML file keeps the
//! view it was last shown in, Preview until one is chosen; Markdown files
//! share one, Split until one is chosen (`documentModeRef`); every `.bib`
//! file opens in the view a bibliography was last shown in, Edit at first
//! (`bib_view.rs`). The switch rides in the panel's strip, and its ⋯ menu
//! repeats it.
//!
//! An HTML file's preview is its page (`html_preview.rs`); a Markdown file's
//! is its visual editor (`markdown_view.rs`), as Markdown's Preview is in the
//! Tauri app. Each is a webview island, made the first time a view needs it
//! and shown only while its panel is the displayed tab and the view includes
//! it: an island's page does not hide by not being drawn. A bibliography's
//! is its reference list, which `bib_view.rs` owns.
//!
//! A switch between views fades the new one in from the panel's ground on
//! the moderate tier, never on the first show (`view-fade.ts`). How Split
//! lays its two panes out is `views/split.rs`.

mod split;

use std::{collections::HashMap, path::PathBuf};

pub(super) use split::SPLIT_CLEARANCE;
use split::{SplitLayout, layout_of};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use split::{set_split_ratio, split_ratio};

use gpui::{
    AnimationExt as _, AnyElement, App, AppContext as _, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div, px,
};
use lattice_ui::{ActiveLattice as _, Icon, components::Segmented};

use lattice_settings::Choice as _;

use super::EditorPanel;
use crate::{
    html_preview::{self, HtmlPreview, HtmlPreviewEvent},
    structured::StructuredDocument,
};

/// The views of a readable document (`DocumentViewMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentView {
    /// "Edit": the source.
    Source,
    Split,
    Preview,
}

impl DocumentView {
    pub const ALL: [DocumentView; 3] = [
        DocumentView::Source,
        DocumentView::Split,
        DocumentView::Preview,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DocumentView::Source => lattice_i18n::n!("Edit"),
            DocumentView::Split => lattice_i18n::n!("Split"),
            DocumentView::Preview => lattice_i18n::n!("Preview"),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            DocumentView::Source => Icon::PEN_LINE,
            DocumentView::Split => Icon::COLUMNS_2,
            DocumentView::Preview => Icon::EYE,
        }
    }

    fn previews(self) -> bool {
        self != DocumentView::Source
    }
}

/// Whether `path` is a document with views here: an HTML file
/// (`isHtmlFilePath`), a Markdown file (`panelViewMode`'s `.md`) or a
/// bibliography (`isBibFilePath`).
pub fn has_views(path: &std::path::Path) -> bool {
    is_html(path)
        || lattice_editor::markdown::is_markdown(path)
        || super::bib_view::is_bib_path(path)
}

pub(super) fn is_html(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
    })
}

/// The view each HTML file was last shown in, this session.
#[derive(Default)]
struct RememberedViews(HashMap<PathBuf, DocumentView>);

impl gpui::Global for RememberedViews {}

impl DocumentView {
    /// The view a settings choice names: Markdown's and `.bib`'s are stored
    /// as the same three tags.
    pub(super) fn from_tag(tag: &str) -> DocumentView {
        match tag {
            "source" => DocumentView::Source,
            "preview" => DocumentView::Preview,
            _ => DocumentView::Split,
        }
    }

    pub(super) fn tag(self) -> &'static str {
        match self {
            DocumentView::Source => "source",
            DocumentView::Split => "split",
            DocumentView::Preview => "preview",
        }
    }
}

/// The view Markdown files open in: one for all of them, Split until one is
/// chosen (`documentModeRef`), kept in settings so it outlasts the session.
pub(super) fn remembered_markdown_view(cx: &App) -> DocumentView {
    DocumentView::from_tag(crate::settings::get(cx).markdown_view.tag())
}

fn remembered(path: &std::path::Path, cx: &App) -> DocumentView {
    // A paper's text opens to be read, whatever view another Markdown file
    // was left in (`openPaper` sets the canvas to its preview each time).
    if super::paper_text::is_bundle_text(path) {
        return DocumentView::Preview;
    }
    if super::bib_view::is_bib_path(path) {
        return super::bib_view::remembered_bib_view(cx);
    }
    if !is_html(path) {
        return remembered_markdown_view(cx);
    }
    cx.try_global::<RememberedViews>()
        .and_then(|views| views.0.get(path).copied())
        .unwrap_or(DocumentView::Preview)
}

fn remember(path: &std::path::Path, view: DocumentView, cx: &mut App) {
    // A paper's view is its own: it leaves other Markdown files' alone.
    if super::paper_text::is_bundle_text(path) {
        return;
    }
    if super::bib_view::is_bib_path(path) {
        super::bib_view::remember_bib_view(view, cx);
    } else if is_html(path) {
        cx.default_global::<RememberedViews>()
            .0
            .insert(path.to_path_buf(), view);
    } else {
        let choice = lattice_settings::MarkdownView::from_tag(view.tag()).unwrap_or_default();
        if crate::settings::get(cx).markdown_view != choice {
            crate::settings::update(cx, |settings| settings.markdown_view = choice);
        }
        // A Markdown page built ahead would stand idle; choosing Split or
        // Preview again builds one after the next Markdown file opens in it
        // (`prewarm`).
        if choice == lattice_settings::MarkdownView::Source {
            crate::structured::drop_markdown_pages(cx);
        }
    }
}

/// What a document's Split and Preview show.
#[derive(Clone)]
pub enum Preview {
    /// An HTML file's page.
    Html(Entity<HtmlPreview>),
    /// A Markdown file's visual editor.
    Markdown(Entity<StructuredDocument>),
}

impl Preview {
    fn element(&self) -> AnyElement {
        match self {
            Preview::Html(preview) => preview.clone().into_any_element(),
            Preview::Markdown(document) => document.clone().into_any_element(),
        }
    }

    pub fn focus_handle(&self, cx: &App) -> Option<gpui::FocusHandle> {
        match self {
            Preview::Html(preview) => Some(preview.read(cx).island().focus_handle(cx)),
            Preview::Markdown(document) => document.read(cx).focus_handle(cx),
        }
    }
}

pub(super) struct DocumentViews {
    view: DocumentView,
    preview: Option<Preview>,
    /// The panel is its group's displayed tab.
    shown: bool,
    /// The split's bounds as last laid out, for a drag of its divider.
    bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
    divider_hovered: bool,
    dragging: bool,
    /// The divider, focusable so the arrow keys can move it.
    divider_focus: gpui::FocusHandle,
    /// How many times the view changed: each change fades the new one in.
    switches: u64,
}

impl DocumentViews {
    pub fn new(path: &std::path::Path, cx: &App) -> Self {
        Self {
            view: remembered(path, cx),
            preview: None,
            shown: false,
            bounds: Default::default(),
            divider_hovered: false,
            dragging: false,
            divider_focus: cx.focus_handle(),
            switches: 0,
        }
    }

    pub fn view(&self) -> DocumentView {
        self.view
    }

    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }
}

impl EditorPanel {
    /// The document's preview, made the first time a view shows it.
    pub(super) fn ensure_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(views) = &self.views else {
            return;
        };
        // A bibliography's preview is its own (`bib_for_view`).
        if self.is_bib() || views.preview.is_some() || !views.view.previews() {
            return;
        }
        let preview = if is_html(&self.path) {
            Preview::Html(self.new_html_preview(window, cx))
        } else {
            Preview::Markdown(self.new_markdown_document(window, cx))
        };
        if let Some(views) = &mut self.views {
            views.preview = Some(preview);
        }
    }

    fn new_html_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<HtmlPreview> {
        let root = self.project_root(cx);
        let relative = self.relative.clone();
        let source = self.buffer.read(cx).text();
        let state = html_preview::saved_view_state(&self.path, cx);
        let preview = cx.new(|cx| HtmlPreview::new(&root, relative, source, state, window, cx));
        let path = self.path.clone();
        self._subscriptions.push(cx.subscribe(
            &preview,
            move |_, _, event: &HtmlPreviewEvent, cx| match event {
                HtmlPreviewEvent::ViewState(state) => {
                    html_preview::save_view_state(&path, *state, cx)
                }
            },
        ));
        // The first text, at once: the page has nothing to wait for.
        preview.update(cx, |preview, cx| preview.publish_now(cx));
        preview
    }

    /// Show the island while the panel is shown and the view includes it.
    fn sync_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_preview(window, cx);
        let Some(views) = &self.views else {
            return;
        };
        let active = views.shown && views.view.previews();
        let split = views.view == DocumentView::Split;
        match views.preview.clone() {
            Some(Preview::Html(preview)) => {
                preview.update(cx, |preview, cx| preview.set_active(active, cx))
            }
            Some(Preview::Markdown(document)) => document.update(cx, |document, cx| {
                document.set_split(split, cx);
                document.set_shown(active, cx);
            }),
            None => {}
        }
    }

    /// The panel became, or stopped being, its group's displayed tab.
    pub(super) fn views_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(views) = &mut self.views {
            views.shown = shown;
            self.sync_preview(window, cx);
        }
    }

    /// The view the document is shown in, for the scripted checks and the menu.
    pub fn document_view(&self) -> Option<DocumentView> {
        self.views.as_ref().map(|views| views.view)
    }

    /// The source stands beside its preview, the divider at its right edge,
    /// as `render_view_body` lays them out: a bibliography's list is always
    /// there in Split (`bib_for_view`), another file's once made.
    pub(super) fn source_beside_preview(&self) -> bool {
        self.views.as_ref().is_some_and(|views| {
            views.view == DocumentView::Split
                && (self.is_bib() || views.preview.is_some())
                && layout_of(views.bounds.get()) == SplitLayout::SideBySide
        })
    }

    /// The split was laid out in another arrangement: a preview no longer
    /// drawn hides its page, and a divider no longer drawn gives the
    /// keyboard to the source.
    fn split_arranged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(views) = &mut self.views
            && layout_of(views.bounds.get()) != SplitLayout::SideBySide
        {
            views.dragging = false;
            views.divider_hovered = false;
            if views.divider_focus.is_focused(window) {
                window.focus(&self.editor.focus_handle(cx), cx);
            }
        }
        lattice_webview::check_drawn_after_frame(window, cx);
    }

    pub fn html_preview(&self) -> Option<&Entity<HtmlPreview>> {
        match self.views.as_ref()?.preview.as_ref()? {
            Preview::Html(preview) => Some(preview),
            Preview::Markdown(_) => None,
        }
    }

    /// The keyboard is in this document: its source, Vim's `:` line at the
    /// source's foot, or the page beside it. In Split the panel's own handle
    /// is the source's, and the page's and the `:` line's handles are no
    /// descendants of it, so a check on that handle alone misses them
    /// holding the keyboard (and a closed tab would leave the window focused
    /// on a handle no longer drawn, where no shortcut lands).
    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        let handles = [
            Some(self.editor.focus_handle(cx)),
            self.vim_ex
                .as_ref()
                .map(|(input, _)| input.read(cx).focus_handle(cx)),
            self.structured
                .as_ref()
                .and_then(|document| document.read(cx).focus_handle(cx)),
            self.views
                .as_ref()
                .and_then(|views| views.preview.as_ref())
                .and_then(|preview| preview.focus_handle(cx)),
            self.latex_visual_document()
                .and_then(|document| document.read(cx).focus_handle(cx)),
            // A bibliography's visual form is no `views.preview`.
            self.bib_form_focus(cx),
        ];
        handles
            .into_iter()
            .flatten()
            .any(|handle| handle.contains_focused(window, cx))
    }

    /// A Markdown file's visual editor, once a view has shown it.
    pub fn markdown_document(&self) -> Option<&Entity<StructuredDocument>> {
        match self.views.as_ref()?.preview.as_ref()? {
            Preview::Markdown(document) => Some(document),
            Preview::Html(_) => None,
        }
    }

    /// Show the file in `view`, and remember it for the file.
    pub fn set_document_view(
        &mut self,
        view: DocumentView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(views) = &mut self.views else {
            return;
        };
        // A preview shows text that cannot be written into.
        let previews = view == DocumentView::Preview && self.draft_session.shows_source_only();
        if views.view == view || previews {
            return;
        }
        views.view = view;
        views.switches += 1;
        remember(&self.path, view, cx);
        self.sync_preview(window, cx);
        // Writing goes on in the source when it comes back.
        if view != DocumentView::Preview {
            window.focus(&self.editor.focus_handle(cx), cx);
        } else if self.editor.focus_handle(cx).contains_focused(window, cx)
            && let Some(focus) = self
                .views
                .as_ref()
                .and_then(|views| views.preview.as_ref())
                .and_then(|preview| preview.focus_handle(cx))
        {
            // Preview draws no source, and a window left focused on a
            // handle it no longer draws dispatches every action from its
            // root, past the shell's own (the palette's Dark PDF pages
            // after Preview Markdown did nothing), so the page takes the
            // keyboard instead.
            window.focus(&focus, cx);
        }
        self.bib_view_chosen(view, window, cx);
        // A draft goes on in the page: the next key is its.
        if view == DocumentView::Preview && self.draft_running() {
            self.focus_writing(window, cx);
        }
        lattice_webview::check_drawn_after_frame(window, cx);
        cx.notify();
    }

    /// The editor's text changed: the preview follows once typing settles.
    pub(super) fn views_source_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.buffer.read(cx).text();
        match self.views.as_ref().and_then(|views| views.preview.clone()) {
            Some(Preview::Html(preview)) => {
                preview.update(cx, |preview, cx| preview.set_source(text, cx))
            }
            Some(Preview::Markdown(document)) => {
                let at = self.draft_at(cx);
                document.update(cx, |document, cx| {
                    document.draft_moved(at);
                    document.set_source(text, cx)
                })
            }
            None => {}
        }
    }

    /// Files changed in the project: the preview loads its images again.
    pub(super) fn views_assets_changed(&mut self, cx: &mut Context<Self>) {
        // A Markdown file's visual editor follows the project itself.
        if let Some(preview) = self.html_preview().cloned() {
            preview.update(cx, |preview, cx| preview.assets_changed(cx));
        }
    }

    /// The Edit / Split / Preview switch, in the panel's strip: icons, each
    /// named in its tooltip. The Tauri app also names them beside the icons
    /// in room to spare (the Trellis patch's named state); the Trellis skin
    /// does not report a strip's spare room yet, so they stay icons.
    pub(super) fn view_switch(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let current = self.views.as_ref()?.view;
        let mut switch = Segmented::new("document-view").parity(if is_html(&self.path) {
            "html/views"
        } else if self.is_bib() {
            "bib/views"
        } else {
            "markdown/views"
        });
        for view in DocumentView::ALL {
            let this = cx.entity().downgrade();
            switch = switch.icon_choice(
                view.icon(),
                lattice_i18n::tr(view.label()),
                view == current,
                move |_, window, cx| {
                    this.update(cx, |panel, cx| panel.set_document_view(view, window, cx))
                        .ok();
                },
            );
        }
        Some(switch.into_any_element())
    }

    /// The panel's body, faded in when the view just changed.
    pub(super) fn render_views(
        &mut self,
        editor: AnyElement,
        status: AnyElement,
        bib: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = self.render_view_body(editor, status, bib, cx);
        match self.views.as_ref().map(|views| views.switches) {
            Some(switches) if switches > 0 => div()
                .size_full()
                .child(body)
                .with_animation(
                    gpui::ElementId::NamedInteger("document-view-fade".into(), switches),
                    lattice_ui::motion::Motion::Moderate.animation(),
                    |this, t| this.opacity(t.clamp(0., 1.)),
                )
                .into_any_element(),
            _ => body,
        }
    }

    /// The editor over its status bar, and for a document with views, that
    /// beside or instead of its preview (`bib`, a bibliography's
    /// references, or else the HTML file's page).
    fn render_view_body(
        &mut self,
        editor: AnyElement,
        status: AnyElement,
        bib: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let column = |body: AnyElement, status: AnyElement| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .min_h_0()
                .h_full()
                .child(div().flex_1().min_h_0().child(body))
                .child(status)
        };
        let drafting = self.draft_running();
        let Some(views) = self.views.as_ref() else {
            return column(editor, status).size_full().into_any_element();
        };
        let preview = bib.or_else(|| views.preview.as_ref().map(Preview::element));
        match (views.view, preview) {
            (DocumentView::Source, _) | (_, None) => {
                column(editor, status).size_full().into_any_element()
            }
            // The draft's time, words and End are in the status bar.
            (DocumentView::Preview, Some(preview)) if drafting => {
                column(preview, status).size_full().into_any_element()
            }
            (DocumentView::Preview, Some(preview)) => {
                div().size_full().child(preview).into_any_element()
            }
            (DocumentView::Split, Some(preview)) => {
                self.render_split(column(editor, status), preview, cx)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_markdown_and_bib_files_have_views() {
        assert!(has_views(std::path::Path::new("a/b/page.HTML")));
        assert!(has_views(std::path::Path::new("notes/README.md")));
        assert!(has_views(std::path::Path::new("references.bib")));
        assert!(!has_views(std::path::Path::new("main.tex")));
    }
}
