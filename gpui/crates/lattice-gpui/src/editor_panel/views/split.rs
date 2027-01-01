//! How Split lays a document's source and preview out (`views.rs`): the
//! divider takes the keyboard once focused, ← and → moving it 3%
//! (`nudgeSplit`), and the source's text wraps 16px short of it, where
//! alone it would run up to the rule.

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, DragMoveEvent, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};
use lattice_ui::ActiveLattice as _;

use super::{DocumentView, EditorPanel};

/// The split's share for the source, as the Tauri app keeps one for every
/// document (`loadSplitRatio`: 0.46 until moved, within 0.2 to 0.8).
#[derive(Clone, Copy)]
struct SplitRatio(f32);

impl Default for SplitRatio {
    fn default() -> Self {
        Self(0.46)
    }
}

impl gpui::Global for SplitRatio {}

/// The split's ratio, and setting it, for a scenario.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub fn split_ratio(cx: &App) -> f32 {
    cx.try_global::<SplitRatio>().copied().unwrap_or_default().0
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub fn set_split_ratio(ratio: f32, cx: &mut App) {
    cx.set_global(SplitRatio(ratio));
}

/// The room the source's text leaves the split's divider (`--space-8`):
/// without it a line wraps 2px short of the rule (CodeMirror's padding after
/// a line's text), and reads as touching it.
pub(in crate::editor_panel) const SPLIT_CLEARANCE: Pixels = px(16.);

/// The split's columns: the source never under 240px nor the preview under
/// 280px while both fit, shrunk in proportion when they do not
/// (`splitGridTemplate`, `fitSplitMinimums`).
pub fn split_widths(width: f32, ratio: f32) -> (f32, f32) {
    const SOURCE_MIN: f32 = 240.;
    const PREVIEW_MIN: f32 = 280.;
    let tracks = (width - 1.).max(0.);
    let (source_min, preview_min) = if tracks >= SOURCE_MIN + PREVIEW_MIN {
        (SOURCE_MIN, PREVIEW_MIN)
    } else {
        let share = tracks / (SOURCE_MIN + PREVIEW_MIN);
        (SOURCE_MIN * share, PREVIEW_MIN * share)
    };
    let source = (tracks * ratio).clamp(source_min, (tracks - preview_min).max(source_min));
    (source, tracks - source)
}

/// How Split stands the source and its preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitLayout {
    SideBySide,
    /// A half each, the source over the preview, with no divider to drag.
    Stacked,
    /// Too narrow for two columns and too short for two rows.
    SourceOnly,
}

/// The layout of a split of `width` by `height` (`splitArrangement`): side by
/// side from the width that fits both minimums and the divider. Unmeasured,
/// it is side by side.
pub fn split_layout(width: f32, height: f32) -> SplitLayout {
    if width <= 0. || width >= 521. {
        SplitLayout::SideBySide
    } else if height >= 280. {
        SplitLayout::Stacked
    } else {
        SplitLayout::SourceOnly
    }
}

pub(super) fn layout_of(bounds: gpui::Bounds<Pixels>) -> SplitLayout {
    split_layout(f32::from(bounds.size.width), f32::from(bounds.size.height))
}

/// What a drag of the split's divider carries.
#[derive(Clone)]
struct SplitDrag;

impl gpui::Render for SplitDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl EditorPanel {
    /// The split's drag ended, wherever the button came up.
    fn end_split_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(views) = &mut self.views
            && views.dragging
        {
            views.dragging = false;
            cx.notify();
        }
    }

    /// Focus the split's divider, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn focus_split_divider(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(views) = &self.views {
            window.focus(&views.divider_focus, cx);
        }
    }

    /// The middle of the split's divider as last laid out, in window
    /// coordinates, for a scenario.
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    pub fn split_divider_center(&self, cx: &App) -> Option<gpui::Point<Pixels>> {
        let views = self
            .views
            .as_ref()
            .filter(|views| views.view == DocumentView::Split)?;
        let bounds = views.bounds.get();
        if bounds.size.width <= px(0.) || layout_of(bounds) != SplitLayout::SideBySide {
            return None;
        }
        let (source, _) = split_widths(f32::from(bounds.size.width), split_ratio(cx));
        Some(gpui::point(
            bounds.left() + px(source + 0.5),
            bounds.center().y,
        ))
    }

    /// Move the split's divider by `delta` of the width, within its range.
    fn nudge_split(&mut self, delta: f32, cx: &mut Context<Self>) {
        let ratio = cx.try_global::<SplitRatio>().copied().unwrap_or_default().0;
        cx.set_global(SplitRatio((ratio + delta).clamp(0.2, 0.8)));
        cx.notify();
    }

    /// The source beside its preview, across the divider.
    pub(super) fn render_split(
        &mut self,
        source: Div,
        preview: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette().clone();
        let ratio = cx.try_global::<SplitRatio>().copied().unwrap_or_default().0;
        let Some(views) = self.views.as_ref() else {
            return source.size_full().into_any_element();
        };
        let divider_focus = views.divider_focus.clone();
        let strong = views.divider_hovered || views.dragging;
        let measured = views.bounds.clone();
        let panel = cx.entity().downgrade();
        let on_key = cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
            let delta = match event.keystroke.key.as_str() {
                "left" => -0.03,
                "right" => 0.03,
                _ => return,
            };
            if event.keystroke.modifiers.modified() {
                return;
            }
            cx.stop_propagation();
            this.nudge_split(delta, cx);
        });
        let on_hover = cx.listener(|this, hovered: &bool, _, cx| {
            if let Some(views) = &mut this.views {
                views.divider_hovered = *hovered;
            }
            cx.notify();
        });
        // The divider: a 1px rule, a firmer one under the pointer or
        // while dragged, with 4px to grab on each side
        // (`.split-resizer`).
        let divider = move || {
            div()
                .id("document-split-divider")
                .flex_none()
                .relative()
                .w(px(1.))
                .h_full()
                .bg(if strong {
                    palette.line_strong
                } else {
                    palette.line
                })
                // Focused from the keyboard (or by a press on it),
                // ← and → move it.
                .track_focus(&divider_focus.clone().tab_stop(true))
                .focus_visible(|style| style.bg(palette.line_strong))
                .on_key_down(on_key)
                .child(
                    div()
                        .id("document-split-grip")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-4.))
                        .w(px(9.))
                        .cursor_col_resize()
                        .on_hover(on_hover)
                        .on_mouse_down(gpui::MouseButton::Left, {
                            let focus = divider_focus.clone();
                            move |_, window, cx| window.focus(&focus, cx)
                        })
                        .on_drag(SplitDrag, |drag, _, _, cx| cx.new(|_| drag.clone())),
                )
        };
        let line = cx.palette().line;
        // Laid out for the size it is given, so a narrow panel's
        // first frame already stands its panes where they stay.
        let panes = gpui::container_query(move |size, _, _| {
            let width = f32::from(size.width);
            match split_layout(width, f32::from(size.height)) {
                SplitLayout::SideBySide => {
                    let (source_width, preview_width) = split_widths(width, ratio);
                    div()
                        .size_full()
                        .flex()
                        .child(source.flex_none().w(px(source_width)))
                        .child(divider())
                        // The preview's own width, as the source has:
                        // a column only stretched to fill leaves
                        // wrapped text (a bibliography's) without a
                        // width to wrap at.
                        .child(
                            div()
                                .min_w_0()
                                .h_full()
                                .flex_none()
                                .w(px(preview_width))
                                .child(preview),
                        )
                }
                SplitLayout::Stacked => div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(source.flex_1().w_full())
                    .child(div().flex_none().w_full().h(px(1.)).bg(line))
                    .child(div().flex_1().min_h_0().w_full().child(preview)),
                SplitLayout::SourceOnly => div().size_full().child(source.w_full()),
            }
        });
        div()
            .id("document-split")
            .size_full()
            .relative()
            .child(
                // The bounds for a drag of the divider, and for what
                // the next frame draws by the arrangement.
                gpui::canvas(
                    move |bounds, window, cx| {
                        let last = measured.get();
                        measured.set(bounds);
                        let arranged = layout_of(last) != layout_of(bounds);
                        if arranged || last.size.width != bounds.size.width {
                            let panel = panel.clone();
                            window.defer(cx, move |window, cx| {
                                panel
                                    .update(cx, |panel, cx| {
                                        if arranged {
                                            panel.split_arranged(window, cx);
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<SplitDrag>, window, cx| {
                    let bounds = event.bounds;
                    let x = f32::from(event.event.position.x - bounds.left());
                    let tracks = (f32::from(bounds.size.width) - 1.).max(1.);
                    let ratio = (x / tracks).clamp(0.2, 0.8);
                    cx.set_global(SplitRatio(ratio));
                    if let Some(views) = &mut this.views {
                        views.dragging = true;
                    }
                    let _ = window;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_split_drag(cx)),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_split_drag(cx)),
            )
            .child(panes)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_split_keeps_both_minimums_while_they_fit() {
        let (source, preview) = split_widths(1001., 0.46);
        assert_eq!(source, 460.);
        assert_eq!(preview, 540.);
        // Dragged far left: the source keeps 240px.
        assert_eq!(split_widths(1001., 0.05).0, 240.);
        // Far right: the preview keeps 280px.
        assert_eq!(split_widths(1001., 0.95).1, 280.);
    }

    #[test]
    fn a_narrow_split_shrinks_both_minimums_in_proportion() {
        let (source, preview) = split_widths(261., 0.05);
        assert!((source - 120.).abs() < 0.01, "{source}");
        assert!((preview - 140.).abs() < 0.01, "{preview}");
    }

    #[test]
    fn a_split_too_narrow_for_both_columns_stacks_or_keeps_the_source() {
        assert_eq!(split_layout(521., 100.), SplitLayout::SideBySide);
        assert_eq!(split_layout(520., 280.), SplitLayout::Stacked);
        assert_eq!(split_layout(520., 279.), SplitLayout::SourceOnly);
    }
}
