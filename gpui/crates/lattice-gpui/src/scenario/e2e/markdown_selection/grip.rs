//! Pressing a block's own grip (the real `.lx-md-block-control.is-grip`
//! button, hovered then clicked with native mouse events, as a person
//! would): it selects the whole block as one box outset 4px past its own
//! border box, with no text highlight inside it, for a paragraph, a whole
//! numbered list (hovered left of its items, where the list itself, not one
//! of them, takes the grip), a code block and a table (its header
//! included); the toolbar over it offers only what the whole block can
//! take. Also the table row and column handles' icon, centred in its
//! button on both axes, in both themes.

use std::time::Duration;

use anyhow::Result;
use gpui::{AsyncApp, Pixels, Point};
use lattice_ui::{Appearance, LatticeTheme};
use serde_json::{Value, json};

use super::super::Steps;
use super::num;
use crate::{native, scenario::Run};

/// The editor's own scroll container's `scrollTop` (`revealBelow` in
/// `block-controls.tsx` finds it the same way): read until two reads agree,
/// to settle `scrollIntoView` before trusting a rect measured against it. A
/// rect read in the same script as the `scrollIntoView` call that moved it
/// can predate the scroll actually landing, so a hover point computed from it
/// goes stale, and a later press lands on whatever block the page scrolled
/// under the frozen window coordinate by then.
const SCROLL_TOP: &str = "(() => { const scroller = document.querySelector('.markdown-preview-content, .editor-doc-scroll'); return scroller ? scroller.scrollTop : null; })()";

/// Scrolls the top-level block at `tag` holding text `needle` into view
/// (`block-controls.tsx`), without reading its rect: the caller settles
/// `SCROLL_TOP` before measuring where to hover.
fn scroll_block_into_view(tag: &str, needle: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); if (!surface) return false; \
         const found = [...surface.querySelectorAll({tag:?})].find((el) => el.textContent.includes({needle:?})); if (!found) return false; \
         const top = found.closest('.lx-md-surface > *'); if (!top) return false; \
         top.scrollIntoView({{ block: 'center' }}); return true; }})()"
    )
}

/// Where to hover to reveal a block's own grip (`block-controls.tsx`), once
/// its scroll has settled: a point inside the top-level block at `tag`
/// holding text `needle`, found by climbing from the matched element to the
/// surface's own child (a code block or table nests `tag` inside a wrapper,
/// the surface's real top-level child).
fn hover_block_point(tag: &str, needle: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); if (!surface) return null; \
         const found = [...surface.querySelectorAll({tag:?})].find((el) => el.textContent.includes({needle:?})); if (!found) return null; \
         const top = found.closest('.lx-md-surface > *'); if (!top) return null; \
         const r = top.getBoundingClientRect(); return JSON.stringify({{ hover: [r.left + 8, r.top + 8] }}); }})()"
    )
}

/// Scrolls the list item holding text `needle` into view, without reading
/// its rect: the caller settles `SCROLL_TOP` before measuring where to hover.
fn scroll_list_into_view(needle: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); if (!surface) return false; \
         const item = [...surface.querySelectorAll('li')].find((el) => el.textContent.includes({needle:?})); if (!item) return false; \
         item.scrollIntoView({{ block: 'center' }}); return true; }})()"
    )
}

/// Where to hover to reveal a whole list's own grip, not one of its items',
/// once its scroll has settled: left of the list item holding text `needle`,
/// past the gutter width that would otherwise target the item (`besideItem`
/// in `block-controls.tsx`).
fn hover_list_point(needle: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); if (!surface) return null; \
         const item = [...surface.querySelectorAll('li')].find((el) => el.textContent.includes({needle:?})); if (!item) return null; \
         const r = item.getBoundingClientRect(); return JSON.stringify({{ hover: [r.left - 20, r.top + r.height / 2] }}); }})()"
    )
}

/// The grip revealed by hovering, as a window point (`block-controls.tsx`'s
/// `.lx-md-block-control.is-grip`), or `None` while nothing is hovered yet.
const GRIP_POINT: &str = "(() => { const grip = document.querySelector('.lx-md-block-control.is-grip'); if (!grip) return null; \
    const r = grip.getBoundingClientRect(); return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2]); })()";

/// A synthetic DOM `mousemove` at `(x, y)` (the page's own coordinates): a
/// native mouse-moved event sent to the window does not always reach the
/// page's view, because WebKit hears moves through its own tracking areas
/// (`markdown_table_widths.rs` works around the same gap for its resize
/// cursor), so this dispatches the move directly once the first native move
/// did not reveal the grip. It only dispatches the move: `block-controls.tsx`
/// reveals the grip through React state set from this listener, and React 19
/// renders that update at continuous priority in a later Scheduler task, not
/// before this script returns, so the caller must pause (as it does for the
/// native path) before reading `GRIP_POINT`.
fn dispatch_hover(x: f64, y: f64) -> String {
    format!(
        "(() => {{ const target = document.elementFromPoint({x}, {y}); \
         target?.dispatchEvent(new MouseEvent('mousemove', {{ bubbles: true, clientX: {x}, clientY: {y} }})); }})()"
    )
}

pub(super) fn to_window(bounds: gpui::Bounds<Pixels>, xy: &Value) -> Option<Point<Pixels>> {
    let x = xy.get(0)?.as_f64()?;
    let y = xy.get(1)?.as_f64()?;
    Some(bounds.origin + gpui::point(gpui::px(x as f32), gpui::px(y as f32)))
}

/// What the page shows once a block is NodeSelected: no text highlight drawn
/// inside it, the selection box (outset `NODE_OUTSET` past the block's own
/// border box), whether a table's box reaches its header, the toolbar's
/// button labels (R-CHR-2 extended to NodeSelection), and whether the
/// selected element matches `selector`. `.ProseMirror-selectednode` lands on
/// a node view's own DOM root, which for a custom node view is its wrapper
/// (`div.react-renderer` for the code block's `ReactNodeViewRenderer`,
/// `div.tableWrapper` for the table's `SizedTableView`), never the semantic
/// tag it renders (`pre`, `table`); a case names the selector that wrapper
/// or tag matches, not a bare tag that element would never have.
fn measure_node_script(selector: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); \
         const box = document.querySelector('.lx-md-selection-node'); \
         const rect = box && !box.hidden ? box.getBoundingClientRect() : null; \
         const selected = surface?.querySelector('.ProseMirror-selectednode'); \
         const block = selected ? selected.getBoundingClientRect() : null; \
         const toolbar = document.querySelector('[role=toolbar]'); \
         const labels = toolbar ? [...toolbar.querySelectorAll('button')].map((b) => b.getAttribute('aria-label')) : null; \
         const header = surface?.querySelector('th'); \
         return JSON.stringify({{ drawnNode: surface?.hasAttribute('data-drawn-node'), drawnSelection: surface?.hasAttribute('data-drawn-selection'), \
           box: rect ? {{ left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom }} : null, \
           block: block ? {{ left: block.left, right: block.right, top: block.top, bottom: block.bottom }} : null, \
           selectedTag: selected ? selected.tagName.toLowerCase() : null, \
           selectedMatches: selected ? selected.matches({selector:?}) : false, \
           headerTop: header ? header.getBoundingClientRect().top : null, toolbarLabels: labels }}); }})()"
    )
}

/// What is wrong with a NodeSelection's drawing and toolbar: the box must be
/// shown, outset `NODE_OUTSET` (4px) past the selected block's own rect on
/// every side, no text highlight drawn, and, for a table, the box must reach
/// its header. A list's own box may reach further left, over its items'
/// bullets or numbers (`selectedBlockBox`), so only its left side accepts
/// more than 4px. The selected element must match `expected_selector`, so a
/// case meant for a whole list (or table, or code block) cannot pass on an
/// item (or a cell, or the bare `pre`) alone, whose own box can happen to
/// measure the same.
pub(super) fn node_faults(
    page: &Value,
    expects_header: bool,
    allow_wider_left: bool,
    expected_selector: &str,
) -> Vec<String> {
    let mut faults = Vec::new();
    if page["drawnNode"] != true {
        faults.push("no block selection drawn (data-drawn-node missing)".into());
    }
    if page["drawnSelection"] == true {
        faults.push("the text-selection layer is also drawn over a NodeSelection".into());
    }
    match (
        page["selectedMatches"].as_bool(),
        page["selectedTag"].as_str(),
    ) {
        (Some(true), _) => {}
        (_, Some(tag)) => faults.push(format!(
            "the selected element is a <{tag}>, not matching `{expected_selector}`"
        )),
        _ => faults.push("no selected element found".into()),
    }
    let (Some(box_), Some(block)) = (page["box"].as_object(), page["block"].as_object()) else {
        faults.push("no selection box or no selected block found".into());
        return faults;
    };
    let gap = |side: &str, box_v: f64, block_v: f64, grows: bool, allow_wider: bool| {
        let diff = if grows {
            box_v - block_v
        } else {
            block_v - box_v
        };
        if diff < 3.5 || (!allow_wider && diff > 4.5) {
            Some(format!(
                "{side} outset is {diff:.1}px, expected about 4px (box {box_v:.1}, block {block_v:.1})"
            ))
        } else {
            None
        }
    };
    for fault in [
        gap(
            "left",
            num(&json!(box_), "left"),
            num(&json!(block), "left"),
            false,
            allow_wider_left,
        ),
        gap(
            "top",
            num(&json!(box_), "top"),
            num(&json!(block), "top"),
            false,
            false,
        ),
        gap(
            "right",
            num(&json!(box_), "right"),
            num(&json!(block), "right"),
            true,
            false,
        ),
        gap(
            "bottom",
            num(&json!(box_), "bottom"),
            num(&json!(block), "bottom"),
            true,
            false,
        ),
    ]
    .into_iter()
    .flatten()
    {
        faults.push(fault);
    }
    if expects_header {
        match page["headerTop"].as_f64() {
            Some(header_top) if header_top + 0.5 >= num(&json!(box_), "top") => {}
            Some(header_top) => faults.push(format!(
                "the table's box does not reach its header (box top {:.1}, header top {header_top:.1})",
                num(&json!(box_), "top")
            )),
            None => faults.push("no table header found".into()),
        }
    }
    faults
}

/// The client point at the centre of the table cell holding `needle`, to
/// place a plain caret there (not the grip) so the table's row and column
/// handles show (`tableContext` needs a cell, which a whole-table
/// NodeSelection does not resolve to).
fn cell_point(needle: &str) -> String {
    format!(
        "(() => {{ const surface = document.querySelector('.lx-md-surface'); if (!surface) return null; \
         const cell = [...surface.querySelectorAll('td, th')].find((el) => el.textContent.includes({needle:?})); if (!cell) return null; \
         cell.scrollIntoView({{ block: 'center' }}); const r = cell.getBoundingClientRect(); \
         return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2]); }})()"
    )
}

/// Both table handles' icon measured against their own button
/// (`table-controls.tsx`'s `.lx-md-table-handle`), on both axes: the gap
/// from the icon to the button's near edge, against the gap to its far one.
const MEASURE_HANDLES: &str = "(() => { const axes = ['row', 'column']; const out = {}; \
    for (const axis of axes) { const button = document.querySelector(`.lx-md-table-handle[data-axis=\"${axis}\"]`); const svg = button?.querySelector('svg'); \
      if (!button || !svg) { out[axis] = null; continue; } \
      const b = button.getBoundingClientRect(); const i = svg.getBoundingClientRect(); \
      out[axis] = { left: i.left - b.left, right: b.right - i.right, top: i.top - b.top, bottom: b.bottom - i.bottom }; } \
    return JSON.stringify(out); })()";

/// What is wrong with the table handles' icon centring: either axis' icon
/// more than half a pixel off from the button's own centre, horizontally or
/// vertically.
fn handle_faults(page: &Value) -> Vec<String> {
    let mut faults = Vec::new();
    for axis in ["row", "column"] {
        let Some(gaps) = page[axis].as_object() else {
            faults.push(format!("no {axis} handle or its icon found"));
            continue;
        };
        let gaps = json!(gaps);
        let (left, right) = (num(&gaps, "left"), num(&gaps, "right"));
        let (top, bottom) = (num(&gaps, "top"), num(&gaps, "bottom"));
        if (left - right).abs() > 0.5 {
            faults.push(format!(
                "{axis} handle's icon is off-centre horizontally: left {left:.1}px, right {right:.1}px"
            ));
        }
        if (top - bottom).abs() > 0.5 {
            faults.push(format!(
                "{axis} handle's icon is off-centre vertically: top {top:.1}px, bottom {bottom:.1}px"
            ));
        }
    }
    faults
}

/// How a case's grip is revealed: hovering a block found by its DOM tag, or
/// hovering left of a list item to target its whole list instead of the
/// item (`hover_block_point`, `hover_list_point`).
pub(super) enum NodeTarget {
    Block(&'static str),
    List,
}

/// One case for pressing a whole block's own grip with native mouse events:
/// its step, shot name, how it is hovered, a needle to find it by, whether
/// its box must reach a table header, whether its box may be wider than 4px
/// past the block's own left edge (a list's, over its items' bullets or
/// numbers), the toolbar's expected button labels, and the CSS selector the
/// selected element must match (so a whole-list or whole-table case cannot
/// pass on one item or cell alone, and a code block or table's own node
/// view wrapper, not its semantic tag, is what `.ProseMirror-selectednode`
/// actually lands on).
pub(super) struct NodeCase {
    pub name: &'static str,
    pub shot: &'static str,
    pub target: NodeTarget,
    pub needle: &'static str,
    pub expects_header: bool,
    pub allow_wider_left: bool,
    pub toolbar_labels: &'static [&'static str],
    pub expected_selector: &'static str,
}

const TEXT_BLOCK_TOOLBAR: &[&str] = &[
    "Block type",
    "Bold",
    "Italic",
    "Underline",
    "Strikethrough",
    "Inline code",
    "Highlight",
    "View in source Markdown",
];

pub(super) const NODE_CASES: [NodeCase; 4] = [
    NodeCase {
        name: "pressing a paragraph's own grip draws one box around it, 4px past its own edges, with no text highlight, and the toolbar offers the block type and text styles but no link, footnote or math",
        shot: "node-paragraph",
        target: NodeTarget::Block("p"),
        needle: "sharpen",
        expects_header: false,
        allow_wider_left: false,
        toolbar_labels: TEXT_BLOCK_TOOLBAR,
        expected_selector: "p",
    },
    NodeCase {
        name: "pressing a whole numbered list's own grip (hovered left of an item, not the item itself) selects the list itself, as one box reaching left over the numbers, never narrower, with no text highlight",
        shot: "node-list",
        target: NodeTarget::List,
        needle: "second item",
        expects_header: false,
        allow_wider_left: true,
        toolbar_labels: TEXT_BLOCK_TOOLBAR,
        expected_selector: "ol",
    },
    NodeCase {
        name: "pressing a code block's own grip draws one box around it, 4px past its own edges, with no text highlight, and the toolbar offers only what code can take",
        shot: "node-code",
        target: NodeTarget::Block("pre"),
        needle: "perceive",
        expects_header: false,
        allow_wider_left: false,
        toolbar_labels: &["View in source Markdown"],
        expected_selector: ".react-renderer:has(pre)",
    },
    NodeCase {
        name: "pressing a table's own grip draws one box around the whole table, its header included, with no text highlight, and the toolbar offers only what a table can take",
        shot: "node-table",
        target: NodeTarget::Block("td, th"),
        needle: "Vector",
        expects_header: true,
        allow_wider_left: false,
        toolbar_labels: &["View in source Markdown"],
        expected_selector: ".tableWrapper",
    },
];

/// What is wrong with the toolbar's shown buttons against `expected`, in order.
pub(super) fn toolbar_faults(page: &Value, expected: &[&str]) -> Vec<String> {
    let shown: Vec<String> = page["toolbarLabels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect();
    let expected: Vec<String> = expected.iter().map(|value| value.to_string()).collect();
    if shown == expected {
        Vec::new()
    } else {
        vec![format!("toolbar shows {shown:?}, expected {expected:?}")]
    }
}

impl Run {
    /// The node-selection measurement, read until two reads alike (no theme
    /// field to check, so the shown box's geometry is what settles it).
    async fn node_selection_settled(
        &self,
        cx: &mut AsyncApp,
        island: &gpui::Entity<lattice_webview::Island>,
        selector: &str,
    ) -> Value {
        self.measure_settled(cx, island, &measure_node_script(selector), None)
            .await
    }

    /// Pressing each `NODE_CASES` block's own grip, then the table row and
    /// column handles' icon centring, over `island` (already showing
    /// `super::FILE`).
    pub(super) async fn markdown_selection_grip(
        &self,
        cx: &mut AsyncApp,
        steps: &mut Steps,
        island: &gpui::Entity<lattice_webview::Island>,
    ) -> Result<()> {
        let native = self.native(cx)?;
        let bounds = cx.update(|cx| island.read(cx).bounds(cx));

        for case in &NODE_CASES {
            let mut detail = serde_json::Map::new();
            let mut passed = true;
            for (appearance, label) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
                self.pause(cx, Duration::from_millis(300)).await;
                // Scroll the block (or, for a whole list, one of its items)
                // into view, and settle the editor's own scroll position
                // before measuring where to hover: a rect read in the same
                // script as the scrollIntoView that moved it can predate the
                // scroll actually landing.
                let scroll_script = match case.target {
                    NodeTarget::Block(tag) => scroll_block_into_view(tag, case.needle),
                    NodeTarget::List => scroll_list_into_view(case.needle),
                };
                self.evaluate(cx, island, &scroll_script).await;
                let scroll_top = self.measure_settled(cx, island, SCROLL_TOP, None).await;
                // Hover the block (or, for a whole list, left of one of its
                // items) to reveal its own grip, exactly as a person would.
                let hover_script = match case.target {
                    NodeTarget::Block(tag) => hover_block_point(tag, case.needle),
                    NodeTarget::List => hover_list_point(case.needle),
                };
                let mut hovered = self.evaluate(cx, island, &hover_script).await;
                if let Some(map) = hovered.as_object_mut() {
                    map.insert("scrollTop".into(), scroll_top);
                }
                if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &hovered["hover"]))
                {
                    native::send_mouse(native, native::Mouse::Moved, point)?;
                }
                self.pause(cx, Duration::from_millis(200)).await;
                let mut grip = self.evaluate(cx, island, GRIP_POINT).await;
                if grip.is_null() {
                    if let (Some(x), Some(y)) =
                        (hovered["hover"][0].as_f64(), hovered["hover"][1].as_f64())
                    {
                        self.evaluate(cx, island, &dispatch_hover(x, y)).await;
                        self.pause(cx, Duration::from_millis(200)).await;
                        grip = self.evaluate(cx, island, GRIP_POINT).await;
                    }
                }
                let pressed =
                    if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &grip)) {
                        native::send_mouse(native, native::Mouse::Moved, point)?;
                        self.pause(cx, Duration::from_millis(80)).await;
                        native::send_mouse(native, native::Mouse::Down, point)?;
                        self.pause(cx, Duration::from_millis(50)).await;
                        native::send_mouse(native, native::Mouse::Up, point)?;
                        true
                    } else {
                        false
                    };
                let page = self
                    .node_selection_settled(cx, island, case.expected_selector)
                    .await;
                let mut found = node_faults(
                    &page,
                    case.expects_header,
                    case.allow_wider_left,
                    case.expected_selector,
                );
                if !pressed {
                    found.push("the block's own grip never appeared to press".into());
                }
                let toolbar_found = toolbar_faults(&page, case.toolbar_labels);
                passed &= found.is_empty() && toolbar_found.is_empty();
                detail.insert(
                    label.into(),
                    json!({ "hovered": hovered, "pressed": pressed, "faults": found, "toolbarFaults": toolbar_found, "page": page }),
                );
                self.composited_shot(cx, &format!("markdown-selection-{}-{label}", case.shot))
                    .await?;
            }
            steps.check(case.name, passed, Value::Object(detail));
        }

        // The table row and column handles' icon, centred in its button: a
        // caret placed in a cell (a plain click, not the grip) shows them.
        let mut handle_detail = serde_json::Map::new();
        let mut handle_passed = true;
        for (appearance, label) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            cx.update(|cx| LatticeTheme::set_appearance(appearance, cx));
            self.pause(cx, Duration::from_millis(300)).await;
            let caret = self.evaluate(cx, island, &cell_point("Vector")).await;
            if let Some(point) = bounds.and_then(|bounds| to_window(bounds, &caret)) {
                native::send_mouse(native, native::Mouse::Down, point)?;
                native::send_mouse(native, native::Mouse::Up, point)?;
            }
            let page = self
                .measure_settled(cx, island, MEASURE_HANDLES, None)
                .await;
            let found = handle_faults(&page);
            handle_passed &= found.is_empty();
            handle_detail.insert(label.into(), json!({ "faults": found, "page": page }));
            self.composited_shot(cx, &format!("markdown-selection-table-handles-{label}"))
                .await?;
        }
        steps.check(
            "the table's row and column handles centre their icon in their button, on both axes, in both themes",
            handle_passed,
            Value::Object(handle_detail),
        );

        cx.update(|cx| LatticeTheme::set_appearance(Appearance::Light, cx));
        Ok(())
    }
}
