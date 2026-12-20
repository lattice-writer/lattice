//! The page thumbnails: a column of small pages beside the PDF, for finding
//! a page at a glance in a long paper or a deck of slides. The layout of the
//! rail follows darkline's sidebar (`apps/desktop/src/rail.rs`, MIT OR
//! Apache-2.0; see THIRD_PARTY_NOTICES.md), drawn from this viewer's own
//! previews.
//!
//! A thumbnail is the page's preview (`pages.rs`, about 640 device px on its
//! long side) shrunk, so the rail renders nothing of its own: the rail asks
//! the page window for the previews of the rows on screen in it and nothing
//! else, and they count against the same byte limit as every other image.
//! The page in view is outlined and follows the pages' scroll; a click
//! jumps there as a link does, so Back and Forward return.
//!
//! Shown or hidden as the writer last chose, for every PDF and across runs;
//! with no choice yet it is open while the PDF area is 640px or wider. Its
//! width is dragged at its right edge (a double-click puts back the
//! default) and kept the same way.

use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    AnyElement, CursorStyle, Hsla, InteractiveElement as _, IntoElement as _, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _, canvas,
    div, img, prelude::FluentBuilder as _, rgb,
};
use lattice_ui::{
    ActiveLattice as _, TextRole, TextRoleStyle as _,
    scrollbar::{FluidScrollbar, ScrollbarFeel},
};

use super::*;
use crate::pdf::dark::DARK_PAGE;

const DEFAULT_WIDTH: f32 = 132.;
const MIN_WIDTH: f32 = 96.;
const MAX_WIDTH: f32 = 240.;
/// With no choice made, the rail is open from this width of the PDF area.
const OPEN_FROM: f32 = 640.;
/// What the pages keep, whatever the rail and the comment column take.
const PAGES_MIN: f32 = 240.;
/// Space around a row's page, and between rows.
const PAD: f32 = 10.;
const GAP: f32 = 8.;
/// The page's name under it.
const LABEL: f32 = 18.;
/// A tall page is shrunk to at most this many times the rail's inner width.
const MAX_ASPECT: f32 = 2.;
/// How far the resize grip reaches past the rail's right edge, and inside it.
const GRIP_OUTSET: f32 = 3.;

/// One page's row in the rail: where it starts, the page's drawn size, and
/// the row's height with its label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::pdf) struct Row {
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub height: f32,
}

impl Row {
    fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

/// The rows of pages of `sizes` (PDF points) in a rail whose pages are
/// `inner` wide, and the height of them all.
pub(in crate::pdf) fn lay_out(sizes: &[(f32, f32)], inner: f32) -> (Vec<Row>, f32) {
    let mut y = PAD;
    let rows = sizes
        .iter()
        .map(|&(width, height)| {
            let (width, height) = (width.max(1.), height.max(1.));
            let scale = (inner / width).min(inner * MAX_ASPECT / height);
            let (w, h) = ((width * scale).max(1.), (height * scale).max(1.));
            let row = Row {
                y,
                w,
                h,
                height: h + LABEL,
            };
            y += row.height + GAP;
            row
        })
        .collect();
    (rows, y - GAP + PAD)
}

/// The rows a view `height` tall shows at scroll offset `top`.
pub(in crate::pdf) fn visible_rows(rows: &[Row], top: f32, height: f32) -> Range<usize> {
    let bottom = top + height;
    let start = rows.partition_point(|row| row.bottom() <= top);
    let end = rows.partition_point(|row| row.y < bottom);
    start..end.max(start)
}

/// Where to scroll so `row` shows: not at all when it already does, else
/// with it in the middle.
pub(in crate::pdf) fn offset_to_reveal(row: &Row, top: f32, height: f32, total: f32) -> f32 {
    if row.y - GAP >= top && row.bottom() + GAP <= top + height {
        return top;
    }
    (row.y + row.height / 2. - height / 2.).clamp(0., (total - height).max(0.))
}

/// The rail's width in a PDF area `area` wide whose comment column takes
/// `inset`, as the writer `chosen` it and dragged it to `dragged`; `None`
/// while it is closed, or when no width leaves the pages their room.
pub(in crate::pdf) fn rail_width(
    area: f32,
    inset: f32,
    chosen: Option<bool>,
    dragged: f32,
) -> Option<f32> {
    if !chosen.unwrap_or(area >= OPEN_FROM) {
        return None;
    }
    let room = area - inset - PAGES_MIN;
    (room >= MIN_WIDTH).then(|| dragged.clamp(MIN_WIDTH, MAX_WIDTH).min(room))
}

pub(in crate::pdf) struct ThumbRail {
    /// Open or closed as the writer chose; `None` follows the area's width.
    chosen: Option<bool>,
    width: f32,
    /// The right edge's drag: where it started and the width then.
    drag: Option<(Pixels, f32)>,
    /// The PDF area's width as of the last frame.
    area: Rc<Cell<f32>>,
    scroll: ScrollHandle,
    rows: Vec<Row>,
    total: f32,
    /// What the rows were laid out for: the copy of the document and the
    /// width of their pages.
    laid_for: Option<(u64, u32)>,
    /// The page the rail was last scrolled to show.
    followed: Option<usize>,
    /// The rows on screen, whose previews the page window asks for.
    shown: Range<usize>,
}

impl Default for ThumbRail {
    fn default() -> Self {
        let preferences = crate::pdf::preferences::get();
        Self {
            chosen: preferences.thumbnails_open,
            width: preferences
                .thumbnails_width
                .unwrap_or(DEFAULT_WIDTH)
                .clamp(MIN_WIDTH, MAX_WIDTH),
            drag: None,
            area: Rc::default(),
            scroll: ScrollHandle::new(),
            rows: Vec::new(),
            total: 0.,
            laid_for: None,
            followed: None,
            shown: 0..0,
        }
    }
}

impl PdfView {
    /// The rail's width, `None` while it is closed or there is no PDF.
    fn rail_layout(&self) -> Option<f32> {
        if self.document.is_none() || self.pages.is_empty() {
            return None;
        }
        let area = self.rail.area.get();
        if area <= 0. {
            return None;
        }
        // A closed rail needs no look at the comment column.
        if !self.rail.chosen.unwrap_or(area >= OPEN_FROM) {
            return None;
        }
        rail_width(area, self.column_inset(), self.rail.chosen, self.rail.width)
    }

    /// The room the rail takes from the pages.
    pub(in crate::pdf) fn rail_inset(&self) -> f32 {
        self.rail_layout().unwrap_or(0.)
    }

    /// Whether the thumbnails show now.
    pub fn thumbnails_shown(&self) -> bool {
        self.rail_layout().is_some()
    }

    /// Show or hide the thumbnails, and keep the choice for every PDF.
    pub fn toggle_thumbnails(&mut self, cx: &mut Context<Self>) {
        let open = !self.thumbnails_shown();
        self.rail.chosen = Some(open);
        crate::pdf::preferences::update(|preferences| preferences.thumbnails_open = Some(open));
        cx.notify();
    }

    /// The pages whose previews the rail shows now.
    pub(in crate::pdf) fn rail_wanted(&self) -> Range<usize> {
        self.rail.shown.clone()
    }

    /// Lay the rows out, scroll the rail to the page in view when that page
    /// changed, and find the rows on screen. True when those moved.
    pub(in crate::pdf) fn rail_sync(&mut self) -> bool {
        let before = self.rail.shown.clone();
        let (Some(width), Some(document)) = (self.rail_layout(), &self.document) else {
            self.rail.followed = None;
            self.rail.shown = 0..0;
            return before != self.rail.shown;
        };
        let inner = width - 2. * PAD;
        let laid_for = (document.info.generation, inner.to_bits());
        if self.rail.laid_for != Some(laid_for) {
            let (rows, total) = lay_out(&document.info.page_sizes, inner);
            self.rail.rows = rows;
            self.rail.total = total;
            self.rail.laid_for = Some(laid_for);
            self.rail.followed = None;
        }
        let height = f32::from(self.rail.scroll.bounds().size.height);
        let mut top = -f32::from(self.rail.scroll.offset().y);
        if height > 0. && self.rail.followed != Some(self.current_page) {
            if let Some(row) = self.rail.rows.get(self.current_page) {
                let to = offset_to_reveal(row, top, height, self.rail.total);
                if (to - top).abs() > 0.5 {
                    self.rail.scroll.set_offset(point(px(0.), px(-to)));
                    top = to;
                }
            }
            self.rail.followed = Some(self.current_page);
        }
        // Before the first layout the rail's height is not known: a
        // screenful is a fair guess for what the first frame draws.
        let view = if height > 0. { height } else { 640. };
        self.rail.shown = visible_rows(&self.rail.rows, top, view);
        before != self.rail.shown
    }

    /// A click on a thumbnail: a jump Back and Forward undo.
    fn jump_to_thumbnail(&mut self, page: usize, cx: &mut Context<Self>) {
        self.follow(
            &LinkTarget::Page {
                page,
                x: None,
                y: None,
            },
            cx,
        );
    }

    /// The right edge's drag, as the pointer moves.
    pub(in crate::pdf) fn drag_rail(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some((start, from)) = self.rail.drag else {
            return;
        };
        let area = self.rail.area.get();
        let wanted = from + f32::from(x - start);
        if let Some(width) = rail_width(area, self.column_inset(), Some(true), wanted) {
            self.rail.width = width;
            cx.notify();
        }
    }

    /// Letting go of the right edge keeps the width for every PDF.
    pub(in crate::pdf) fn end_rail_drag(&mut self) -> bool {
        if self.rail.drag.take().is_none() {
            return false;
        }
        let width = self.rail.width;
        crate::pdf::preferences::update(|preferences| {
            preferences.thumbnails_width = Some(width.round())
        });
        true
    }

    pub(in crate::pdf) fn rail_dragging(&self) -> bool {
        self.rail.drag.is_some()
    }

    /// The rail, and the measure of the PDF area that decides whether it
    /// opens.
    pub(in crate::pdf) fn thumbnail_rail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let area = self.rail.area.clone();
        let view = cx.entity().downgrade();
        let mut out = vec![
            canvas(
                move |bounds, _, cx| {
                    let width = f32::from(bounds.size.width);
                    if (area.get() - width).abs() > 0.5 {
                        area.set(width);
                        let view = view.clone();
                        cx.defer(move |cx| {
                            view.update(cx, |_, cx| cx.notify()).ok();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        ];
        let Some(width) = self.rail_layout() else {
            return out;
        };
        if self.rail_sync() {
            // The previews of rows the sync just brought into view are asked
            // for by the next frame's page window.
            let view = cx.entity();
            window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
        }
        let palette = cx.palette().clone();
        let current = self.current_page;
        let spread = self.page_mode.spreads().then(|| layout::spread_of(current));
        let hover = palette.hover;
        let rows: Vec<AnyElement> = self
            .rail
            .shown
            .clone()
            .filter_map(|ix| {
                let row = *self.rail.rows.get(ix)?;
                let on = ix == current || spread == Some(layout::spread_of(ix));
                let image = self.pages[ix]
                    .preview
                    .as_ref()
                    .map(|preview| preview.image.clone());
                let paper: Hsla = if self.dark {
                    rgb(DARK_PAGE).into()
                } else {
                    palette.pdf_page
                };
                let page = div()
                    .relative()
                    .flex_none()
                    .w(px(row.w))
                    .h(px(row.h))
                    .rounded(px(2.))
                    .overflow_hidden()
                    .bg(paper)
                    .when_some(image, |page, image| {
                        page.child(
                            img(image)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(2.))
                            .border_1()
                            .border_color(if on { palette.accent } else { palette.line })
                            .when(on, |ring| ring.border_2()),
                    );
                Some(
                    div()
                        .id(SharedString::from(format!("pdf-thumbnail-{ix}")))
                        .absolute()
                        .top(px(row.y))
                        .left_0()
                        .w_full()
                        .h(px(row.height))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.))
                        .cursor_pointer()
                        .rounded(px(4.))
                        .hover(move |style| style.bg(hover))
                        .child(page)
                        .child(
                            div()
                                .h(px(LABEL - 2.))
                                .whitespace_nowrap()
                                .text_role(TextRole::Micro, cx)
                                .font_features(lattice_ui::typography::tabular_nums())
                                .text_color(if on {
                                    palette.accent
                                } else {
                                    palette.text_secondary
                                })
                                .child(SharedString::from(self.page_name(ix))),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to_thumbnail(ix, cx)))
                        .into_any_element(),
                )
            })
            .collect();
        let grip = div()
            .id("pdf-thumbnails-resizer")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-GRIP_OUTSET))
            .w(px(2. * GRIP_OUTSET))
            .cursor(CursorStyle::ResizeLeftRight)
            .when(self.rail.drag.is_some(), |grip| grip.bg(palette.line))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.rail.drag = Some((event.position.x, DEFAULT_WIDTH));
                        this.drag_rail(event.position.x, cx);
                        this.end_rail_drag();
                        return;
                    }
                    this.rail.drag = Some((event.position.x, this.rail.width));
                    cx.notify();
                }),
            );
        out.push(
            div()
                .id("pdf-thumbnails")
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .w(px(width))
                .bg(palette.panel)
                .border_r_1()
                .border_color(palette.line)
                .child(
                    div()
                        .id("pdf-thumbnail-list")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.rail.scroll)
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .h(px(self.rail.total))
                                .children(rows),
                        ),
                )
                .child(
                    FluidScrollbar::vertical("pdf-thumbnails-scrollbar", &self.rail.scroll)
                        .feel(ScrollbarFeel::DOCUMENT),
                )
                .child(grip)
                .into_any_element(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTER: (f32, f32) = (612., 792.);
    const SLIDE: (f32, f32) = (960., 540.);

    #[test]
    fn rows_stack_pages_at_the_rails_width_with_a_label_under_each() {
        let (rows, total) = lay_out(&[LETTER, SLIDE, LETTER], 100.);
        assert_eq!(rows.len(), 3);
        // A letter page 100 wide is 129.4 high; a slide 56.25.
        assert!((rows[0].h - 129.41).abs() < 0.01 && rows[0].w == 100.);
        assert!((rows[1].h - 56.25).abs() < 0.01);
        assert_eq!(rows[0].y, PAD);
        assert!((rows[1].y - (PAD + rows[0].height + GAP)).abs() < 0.001);
        assert!((total - (rows[2].bottom() + PAD)).abs() < 0.001);
    }

    #[test]
    fn a_very_tall_page_shrinks_to_fit_instead_of_filling_the_rail() {
        let (rows, _) = lay_out(&[(100., 1000.)], 100.);
        assert_eq!(rows[0].h, 200.);
        assert_eq!(rows[0].w, 20.);
    }

    #[test]
    fn only_the_rows_on_screen_are_visible() {
        let (rows, total) = lay_out(&vec![LETTER; 50], 100.);
        let first = visible_rows(&rows, 0., 300.);
        assert_eq!(first.start, 0);
        assert!(first.end >= 2 && first.end <= 3, "{first:?}");
        let later = visible_rows(&rows, rows[20].y, 300.);
        assert_eq!(later.start, 20);
        assert!(visible_rows(&rows, total, 300.).is_empty());
    }

    #[test]
    fn a_row_in_view_stays_put_and_one_out_of_view_is_centred() {
        let (rows, total) = lay_out(&vec![LETTER; 50], 100.);
        assert_eq!(offset_to_reveal(&rows[1], 0., 600., total), 0.);
        let to = offset_to_reveal(&rows[30], 0., 600., total);
        let middle = rows[30].y + rows[30].height / 2.;
        assert!((to + 300. - middle).abs() < 0.001);
        // Near the end the rail stops where its content does.
        assert_eq!(offset_to_reveal(&rows[49], 0., 600., total), total - 600.);
    }

    #[test]
    fn the_rail_is_open_from_640_until_the_writer_chooses() {
        assert_eq!(rail_width(639., 0., None, 132.), None);
        assert_eq!(rail_width(640., 0., None, 132.), Some(132.));
        assert_eq!(rail_width(500., 0., Some(true), 132.), Some(132.));
        assert_eq!(rail_width(1200., 0., Some(false), 132.), None);
    }

    #[test]
    fn the_rail_leaves_the_pages_their_room_beside_the_comment_column() {
        // 640 wide with a 280 column leaves 360, and the rail may take 120.
        assert_eq!(rail_width(640., 280., Some(true), 200.), Some(120.));
        // Too little room for even the narrowest rail.
        assert_eq!(rail_width(640., 320., Some(true), 200.), None);
        assert_eq!(rail_width(1200., 0., Some(true), 500.), Some(MAX_WIDTH));
        assert_eq!(rail_width(1200., 0., Some(true), 10.), Some(MIN_WIDTH));
    }
}
