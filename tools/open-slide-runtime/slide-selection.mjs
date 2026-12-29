// Runs in the slide editor's page: while a slide's text is being edited, its
// selection is painted as the PDF reader paints its own, one rounded block with
// room around the text that stops where each line's text does, in place of the
// webview's square highlight (editor-styles.mjs makes that one clear).

import { neighbourBox, textLineBoxes } from "virtual:lattice-selection-shape/measure";
import { selectionPath } from "virtual:lattice-selection-shape/shape";

/** The outline of `range` inside `anchor`, in `layer`'s pixels, or "" for none. */
function outline(range, anchor, layer) {
  // The canvas is scaled to the window: type sizes are in slide pixels.
  const scale = anchor.offsetWidth ? anchor.getBoundingClientRect().width / anchor.offsetWidth : 1;
  const origin = layer.getBoundingClientRect();
  const half = (value) => Math.round(value * 2) / 2;
  const place = (rect) => ({
    ...rect,
    left: half(rect.left - origin.left),
    right: half(rect.right - origin.left),
    top: half(rect.top - origin.top),
    bottom: half(rect.bottom - origin.top),
  });
  const boxes = [];
  const walker = document.createTreeWalker(anchor, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!range.intersectsNode(node)) continue;
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : node.length;
    if (from >= to) continue;
    const style = getComputedStyle(node.parentElement);
    const em = (parseFloat(style.fontSize) || 16) * scale;
    const pitch = parseFloat(style.lineHeight) * scale || em * 1.2;
    for (const rect of textLineBoxes(node, from, to, em, false)) {
      boxes.push({ ...place(rect), block: anchor, em, pitch });
    }
  }
  if (!boxes.length) return "";
  const unselected = [-1, 1]
    .map((step) => neighbourBox(anchor, range, step))
    .filter(Boolean)
    .map(place);
  return selectionPath(boxes, unselected, { em: boxes[0].em });
}

/** Draws `anchor`'s selection into `layer` until the returned function is called. */
export function drawSlideSelection(anchor, layer) {
  if (!layer) return () => {};
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("data-lattice-selection", "");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("fill-rule", "evenodd");
  svg.append(path);
  // Under the text toolbar, which follows it in the layer.
  layer.prepend(svg);
  let frame = 0;
  const refresh = () => {
    frame = 0;
    const selection = document.getSelection();
    const range = selection?.rangeCount && !selection.isCollapsed ? selection.getRangeAt(0) : null;
    const inside = range && anchor.contains(range.startContainer) && anchor.contains(range.endContainer);
    path.setAttribute("d", inside ? outline(range, anchor, layer) : "");
  };
  const schedule = () => {
    frame ||= requestAnimationFrame(refresh);
  };
  document.addEventListener("selectionchange", schedule);
  window.addEventListener("scroll", schedule, true);
  window.addEventListener("resize", schedule);
  const resized = new ResizeObserver(schedule);
  resized.observe(anchor);
  resized.observe(layer);
  // A style change from the toolbar or the panel moves the text.
  const changed = new MutationObserver(schedule);
  changed.observe(anchor, { subtree: true, childList: true, characterData: true, attributes: true });
  schedule();
  return () => {
    cancelAnimationFrame(frame);
    document.removeEventListener("selectionchange", schedule);
    window.removeEventListener("scroll", schedule, true);
    window.removeEventListener("resize", schedule);
    resized.disconnect();
    changed.disconnect();
    svg.remove();
  };
}
