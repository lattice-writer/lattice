//! A Markdown file's page on its way (`document-skeleton.tsx` with
//! `shape="page"`, `document-skeleton.css`'s `data-page="markdown"`):
//! "Preparing preview…" drawn where the visual editor's column will be,
//! a title and blocks of lines in the strong border's ink on the editor's
//! ground, at Settings > Appearance's prose size and line height, until the
//! page has drawn.
//! It is up from the pane's first frame, at full strength: a pane that
//! waits on a clock first is an empty one the moment a file opens.
//! A Visual `.tex` view shares it, without the lanes; sheets and decks have their own (`table`,
//! `slide`), drawn the same way.

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};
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
/// The reading measure.
const MEASURE: f32 = 760.;
/// The block controls' lanes either side of the text: two 20px lanes, a
/// hairline and two 6px gaps.
const GUTTER: f32 = 2. * 20. + 1. + 2. * 6.;
/// The heading rail's lane, which a Markdown page takes before the block
/// controls' lanes from 480 px wide (`document-skeleton.css`): 12px and two
/// 24px steps.
const RAIL: f32 = 12. + 2. * 24.;
/// A Visual page's gutter, which CodeMirror draws inside the measure before
/// the text (`latex-visual.css` pads the scroller, not the gutter): the line
/// numbers' column, at least four digits of the source face at the editor
/// size plus 10px and 2px of padding, and a 16px fold column
/// (`editor-workspace.css`, `.cm-lineNumbers` and `.cm-foldGutter`).
fn visual_gutter(window: &Window, cx: &App) -> f32 {
    let appearance = &crate::settings::get(cx).appearance;
    let family = if appearance.source_font.is_empty() {
        cx.lattice().fonts.editor.clone()
    } else {
        appearance.source_font.clone().into()
    };
    let text = window.text_system();
    let size = appearance.editor_font_size.max(1.);
    let digit = text
        .advance(text.resolve_font(&gpui::font(family)), px(size), '0')
        .map_or(size * 0.6, |zero| f32::from(zero.width));
    4. * digit + 10. + 2. + 16.
}

/// The prose face's size and one `ch` of it (the width of "0"), for a line
/// width set in characters: the page converts it the same way
/// (`editor-type.ts` `inProsePixels`). A named face is measured when the
/// text system has it; a generic one (`ui-serif`) or none is measured in the
/// interface face, which the page's `--reading-font` falls back to.
fn prose_type(window: &Window, cx: &App) -> (f32, f32) {
    let appearance = &crate::settings::get(cx).appearance;
    let size = appearance.prose_font_size.max(1.);
    let named = !matches!(
        appearance.prose_font.as_str(),
        "" | "ui-serif"
            | "ui-sans-serif"
            | "ui-monospace"
            | "ui-rounded"
            | "system-ui"
            | "serif"
            | "sans-serif"
            | "monospace"
    );
    let family = if named {
        appearance.prose_font.clone().into()
    } else {
        cx.lattice().fonts.ui.clone()
    };
    let text = window.text_system();
    let ch = text
        .advance(text.resolve_font(&gpui::font(family)), px(size), '0')
        .map_or(size * 0.55, |zero| f32::from(zero.width));
    (size, ch)
}

/// The text column's measure, from Settings > Appearance's line width: none
/// for the panel's whole width.
fn measure(ch: f32, cx: &App) -> Option<f32> {
    use lattice_settings::ProseLineWidth as W;
    match crate::settings::get(cx).appearance.prose_line_width {
        W::Default => Some(MEASURE),
        W::Ch60 => Some(60. * ch),
        W::Ch80 => Some(80. * ch),
        W::Ch100 => Some(100. * ch),
        W::Ch120 => Some(120. * ch),
        W::Ch140 => Some(140. * ch),
        W::Full => None,
    }
}

/// The skeleton of a page at its measure. Its first frame knows no width, so
/// its column sits between flexible spacers that hold at least the lanes
/// either side; once the pane's width is measured it takes the page's own
/// insets (`document-skeleton.css`, `latex-visual.css`): the text centred
/// when there is room, else the block lanes and, from 480 px, the heading
/// rail. A Visual page (`lanes` false) has none of those lanes.
pub(super) fn markdown_page(lanes: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let width = window.use_keyed_state("document-skeleton-width", cx, |_, _| 0f32);
    let pane = *width.read(cx);
    let (size, ch) = prose_type(window, cx);
    let measure = measure(ch, cx);
    let gutter = visual_gutter(window, cx);
    // Before the first measurement, keep the rail's lane: a pane that
    // narrow is the exception, and the skeleton must not jump when it is
    // measured.
    let measured = pane > 0.;
    let (before, after) = match (lanes, !measured || pane >= 480.) {
        (false, _) => (0., 0.),
        (true, true) => (RAIL + GUTTER, GUTTER),
        (true, false) => (GUTTER, GUTTER),
    };
    let inset = |min: f32| match measure {
        Some(measure) => min.max((pane - measure) / 2.),
        None => min,
    };
    let (start, end) = (inset(before), inset(after));
    let palette = cx.palette().clone();
    let ink = palette.line_strong;
    let pitch = size * crate::settings::get(cx).appearance.prose_line_height;
    let spacer = |min: f32| {
        if measured {
            div().flex_none().w(px(min))
        } else {
            div().flex_1().flex_basis(px(0.)).min_w(px(min))
        }
    };
    let column = div()
        .min_w(px(0.))
        .map(|column| {
            if measured {
                column.flex_none().w(px((pane - start - end).max(0.)))
            } else {
                column
                    .flex_basis(px(measure.unwrap_or(MEASURE)))
                    .flex_shrink(1.)
            }
        })
        .pt(px(if lanes { 64. } else { 24. }))
        .when(!lanes, |column| column.pl(px(gutter)))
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
                let height = size * em * line;
                div()
                    .mt(px(size * em * above))
                    .mb(px(size * em * 0.45))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(gpui::relative(block[0] / 100.))
                            .h(px(height - 2. * size * em * 0.3))
                            .rounded_full()
                            .bg(ink),
                    )
                    .into_any_element()
            } else {
                div()
                    .mb(px(size * 0.85))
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
        .flex()
        .child(
            gpui::canvas(
                move |bounds, _, cx| {
                    let wide = f32::from(bounds.size.width);
                    if *width.read(cx) != wide {
                        width.update(cx, |width, cx| {
                            *width = wide;
                            cx.notify();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(spacer(start))
        .child(column)
        .child(spacer(end))
        .into_any_element()
}

/// A new workbook's sizes (`spreadsheet-yjs.ts`): the default column width,
/// row height and row header width; the grid fills the pane, so more columns
/// are drawn than most panes show.
const COLUMN: f32 = 88.;
const ROW: f32 = 24.;
const ROW_HEADER: f32 = 46.;
const COLUMNS: usize = 24;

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
            .h(px(ROW))
            .flex_none()
            .flex()
            .border_b_1()
            .border_color(palette.line)
            .child(
                div()
                    .w(px(ROW_HEADER))
                    .flex_none()
                    .h_full()
                    .border_r_1()
                    .border_color(palette.line),
            )
            .children((0..COLUMNS).map(|_| {
                div()
                    .w(px(COLUMN))
                    .flex_none()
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
                .h(px(ROW))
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
