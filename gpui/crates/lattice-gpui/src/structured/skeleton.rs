//! A Markdown file's page on its way (`document-skeleton.tsx` with
//! `shape="page"`, `document-skeleton.css`'s `data-page="markdown"`):
//! "Preparing preview…" drawn where the visual editor's column will be,
//! a title and blocks of lines in the strong border's ink on the editor's
//! ground, at the typeset size and its 1.7 line, until the page has drawn.
//! It is up from the pane's first frame, at full strength: a pane that
//! waits on a clock first is an empty one the moment a file opens.
//! A Visual `.tex` view shares it; sheets and decks have their own (`table`,
//! `slide`), drawn the same way.

use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, div, px};
use lattice_ui::ActiveLattice as _;

/// A heading's width, or a paragraph's line widths (%), as `PAGE_BLOCKS`.
const BLOCKS: &[&[f32]] = &[
    &[58.],
    &[100., 97., 46.],
    &[40.],
    &[99., 100., 95., 100., 62.],
    &[98., 100., 84.],
    &[34.],
    &[100., 96., 100., 93., 100., 38.],
    &[97., 100., 71.],
];
/// `--type-typeset-size`.
const SIZE: f32 = 14.;
/// The reading measure.
const MEASURE: f32 = 760.;
/// The block controls' lanes either side of the text: two 20px lanes, a
/// hairline and two 6px gaps.
const GUTTER: f32 = 2. * 20. + 1. + 2. * 6.;
/// The skeleton of a page: a centred column at the measure. It needs no
/// measure of its own pane, so its first frame is the one it keeps; the
/// heading rail's lane (narrow panes) is not drawn.
pub(super) fn markdown_page(cx: &mut App) -> AnyElement {
    let palette = cx.palette().clone();
    let ink = palette.line_strong;
    let pitch = SIZE * 1.7;
    let column = div()
        .w_full()
        .max_w(px(MEASURE + 2. * GUTTER))
        .mx_auto()
        .pt(px(64.))
        .px(px(GUTTER))
        // `.document-skeleton-column.loading-sheen`, on the editor's ground.
        .relative()
        .children(BLOCKS.iter().enumerate().map(|(ix, block)| {
            if block.len() == 1 {
                // The first is the title: 1.8em at a 1.2 line; the others
                // 1.4em at a 1.3 line, 1.6em above, 0.45em below.
                let (em, line, above) = if ix == 0 {
                    (1.8, 1.2, 0.)
                } else {
                    (1.4, 1.3, 1.6)
                };
                let height = SIZE * em * line;
                div()
                    .mt(px(SIZE * em * above))
                    .mb(px(SIZE * em * 0.45))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(gpui::relative(block[0] / 100.))
                            .h(px(height - 2. * SIZE * em * 0.3))
                            .rounded_full()
                            .bg(ink),
                    )
                    .into_any_element()
            } else {
                div()
                    .mb(px(SIZE * 0.85))
                    .children(block.iter().map(|width| {
                        div().h(px(pitch)).flex().items_center().child(
                            div()
                                .w(gpui::relative(width / 100.))
                                .h(px(8.))
                                .rounded_full()
                                .bg(ink),
                        )
                    }))
                    .into_any_element()
            }
        }))
        .children(lattice_ui::loading::sheen(
            "markdown-preview-sheen",
            palette.editor,
            cx,
        ));
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(palette.editor)
        .child(column)
        .into_any_element()
}

/// A sheet on its way, shaped like the loaded page (Univer's simple ribbon,
/// formula bar, column and row headers, footer) in the strong border's ink.
pub(super) fn table(cx: &mut App) -> AnyElement {
    let palette = cx.palette().clone();
    let ink = palette.line_strong.opacity(0.5);
    let bar = |height: f32, children: Vec<f32>| {
        div()
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .border_b_1()
            .border_color(palette.line)
            .children(
                children
                    .into_iter()
                    .map(|width| div().w(px(width)).h(px(10.)).rounded_full().bg(ink)),
            )
    };
    let row = || {
        div()
            .h(px(24.))
            .flex()
            .border_b_1()
            .border_color(palette.line)
            .child(
                div()
                    .w(px(40.))
                    .h_full()
                    .border_r_1()
                    .border_color(palette.line),
            )
            .children((0..8).map(|_| {
                div()
                    .w(px(96.))
                    .h_full()
                    .border_r_1()
                    .border_color(palette.line)
            }))
    };
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(palette.editor)
        .flex()
        .flex_col()
        .child(bar(40., vec![24., 24., 24., 40., 24., 24., 40., 24., 24.]))
        .child(bar(28., vec![56., 260.]))
        .child(
            div()
                .h(px(22.))
                .border_b_1()
                .border_color(palette.line)
                .bg(ink.opacity(0.4)),
        )
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .children((0..40).map(|_| row())),
        )
        .child(bar(28., vec![72., 56.]))
        .children(lattice_ui::loading::sheen(
            "sheet-skeleton-sheen",
            palette.editor,
            cx,
        ))
        .into_any_element()
}

/// A deck on its way: the slide list's thumbnails down the left and a slide
/// at 16:9 centred beside it, on the editor's ground.
pub(super) fn slide(cx: &mut App) -> AnyElement {
    let palette = cx.palette().clone();
    let ink = palette.line_strong.opacity(0.35);
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(palette.editor)
        .flex()
        .child(
            div()
                .w(px(160.))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(16.))
                .border_r_1()
                .border_color(palette.line)
                .children((0..5).map(|_| {
                    div()
                        .w_full()
                        .aspect_ratio(16. / 9.)
                        .rounded(px(4.))
                        .bg(ink)
                })),
        )
        .child(
            div().flex_1().flex().items_center().justify_center().child(
                div()
                    .w(gpui::relative(0.7))
                    .aspect_ratio(16. / 9.)
                    .rounded(px(6.))
                    .bg(ink),
            ),
        )
        .children(lattice_ui::loading::sheen(
            "slides-skeleton-sheen",
            palette.editor,
            cx,
        ))
        .into_any_element()
}
