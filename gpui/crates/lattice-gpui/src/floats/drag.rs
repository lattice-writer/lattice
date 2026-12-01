//! A float on its way out of the panel to an editor (`crate::editor_panel::floats`):
//! what it carries, and how it looks under the pointer.
//!
//! The drag carries the project it came from and the label, and under the
//! pointer is the row itself, translucent, as WebKit's drag image of the
//! dragged element is (the Papers list's `DraggedPaper`, the figure rows'
//! `DraggedEntry`).

use gpui::{
    App, Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use lattice_i18n::t;
use lattice_ui::{ActiveLattice as _, Icon, TextRole, TextRoleStyle as _};

use crate::floats::{Float, FloatKind};

/// WebKit draws an element's drag image at this opacity.
const DRAG_IMAGE_OPACITY: f32 = 0.75;

/// A float on its way to an editor.
#[derive(Clone, Debug)]
pub struct DraggedFloat {
    /// The project the float is in, as its panel read it.
    pub project_root: String,
    pub label: String,
    pub kind: FloatKind,
    /// The row as it was when the drag started, for its preview.
    caption: String,
    width: Pixels,
}

impl DraggedFloat {
    pub fn new(project_root: String, float: &Float) -> Self {
        Self {
            project_root,
            label: float.label.clone(),
            kind: float.kind,
            caption: float.caption.clone(),
            width: px(260.),
        }
    }

    /// Whether a float is on its way out of the panel right now: the editor
    /// paints its ring and drop caret for this as it does a paper's.
    pub fn dragging(cx: &App) -> bool {
        cx.has_active_drag_of::<Self>()
    }

    /// The label this drag writes in `root`, the project's folder as it is
    /// now: none for another project's float.
    pub fn resolve(&self, root: &std::path::Path) -> Option<&str> {
        (self.project_root == root.to_string_lossy()).then_some(self.label.as_str())
    }
}

/// What the dragged row looks like under the pointer.
pub(crate) struct FloatDragPreview(pub(crate) DraggedFloat);

impl Render for FloatDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let editor_font = cx.lattice().fonts.editor.clone();
        let dragged = &self.0;
        let kind = match dragged.kind {
            FloatKind::Figure => t!("Figure"),
            FloatKind::Table => t!("Table"),
        };
        let icon = match dragged.kind {
            FloatKind::Figure => Icon::IMAGE,
            FloatKind::Table => Icon::TABLE_2,
        };
        div()
            .w(dragged.width)
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .py(px(7.))
            .opacity(DRAG_IMAGE_OPACITY)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(icon.element(px(13.), palette.text_secondary))
                    .child(
                        div()
                            .flex_none()
                            .text_role(TextRole::Micro, cx)
                            .text_color(palette.text_secondary)
                            .child(kind),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(150.))
                            .truncate()
                            .font_family(editor_font)
                            .text_role(TextRole::Micro, cx)
                            .text_color(palette.accent)
                            .child(dragged.label.clone()),
                    ),
            )
            .when(!dragged.caption.is_empty(), |preview| {
                preview.child(
                    div()
                        .pl(px(19.))
                        .truncate()
                        .text_role(TextRole::Caption, cx)
                        .text_color(palette.text)
                        .child(dragged.caption.clone()),
                )
            })
    }
}
