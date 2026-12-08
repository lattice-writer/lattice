/**
 * A press on blank space beside the text, or on a link, starts no native
 * selection: the text layer stays click-through (so a blank click and a drag
 * straying off the glyphs cannot jump the range to the page start), and a link
 * takes the press. A drag that follows such a press therefore builds its own
 * range, from the glyph nearest the press to the glyph nearest the pointer. A
 * press that barely moves stays a click, which still opens a link.
 */

/* eslint-disable lingui/no-unlocalized-strings -- DOM selectors and event names only. */

import { GlyphCarets, type GlyphCaret } from "./pdf-glyph-caret";

/** A press must move this far before its drag begins. */
const DRAG_START_DISTANCE = 4;

/** The text layer a press at the point lands on, if the press is on its page and not on a control. */
function pressedLayer(layers: Iterable<HTMLElement>, target: EventTarget | null, x: number, y: number): HTMLElement | null {
  if (!(target instanceof Element) || target.closest("button, input, textarea, select, [contenteditable=true]")) return null;
  for (const textLayer of layers) {
    const box = textLayer.getBoundingClientRect();
    if (x < box.left || x > box.right || y < box.top || y > box.bottom) continue;
    if ((textLayer.closest(".page") ?? textLayer.parentElement)?.contains(target)) return textLayer;
  }
  return null;
}

/** The layer nearest the point, for a drag that has left every page's box. */
function nearestLayer(layers: Iterable<HTMLElement>, x: number, y: number, fallback: HTMLElement): HTMLElement {
  let best = fallback;
  let bestDistance = Infinity;
  for (const textLayer of layers) {
    const box = textLayer.getBoundingClientRect();
    const distance = Math.hypot(Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom));
    if (distance < bestDistance) {
      best = textLayer;
      bestDistance = distance;
    }
  }
  return best;
}

/**
 * Listens on `document` until `signal` aborts. `press` is called from the
 * capture-phase pointerdown for a press that is not on a glyph; `begin` runs
 * once when its drag starts, and `pageOf` finds a layer's page.
 */
export function watchBlankPressDrag(
  signal: AbortSignal,
  layers: () => Iterable<HTMLElement>,
  begin: () => void,
  pageOf: (textLayer: Element) => Element | null,
): { press(event: PointerEvent): void; cancel(): void } {
  let carets = new GlyphCarets();
  let pressed: { layer: HTMLElement; x: number; y: number; anchor: GlyphCaret } | null = null;
  let dragging = false;
  let suppressClick: ((event: Event) => void) | null = null;

  document.addEventListener("pointermove", (event) => {
    if (!pressed) return;
    if (!dragging && Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < DRAG_START_DISTANCE) return;
    const layer = nearestLayer(layers(), event.clientX, event.clientY, pressed.layer);
    const focus = carets.at(layer, event.clientX, event.clientY);
    if (!focus) return;
    if (!dragging) {
      dragging = true;
      begin();
      // The link under the press must not also open on release.
      suppressClick = (click) => {
        click.preventDefault();
        click.stopPropagation();
      };
      document.addEventListener("click", suppressClick, { capture: true, signal });
    }
    for (const touched of new Set([pressed.layer, layer])) {
      touched.classList.add("selecting");
      pageOf(touched)?.classList.add("is-selecting-text");
    }
    document.getSelection()?.setBaseAndExtent(pressed.anchor.node, pressed.anchor.offset, focus.node, focus.offset);
  }, { signal });
  // A link is draggable to WebKit; its own drag would replace ours.
  document.addEventListener("dragstart", (event) => {
    if (pressed) event.preventDefault();
  }, { capture: true, signal });
  document.addEventListener("pointerup", () => {
    pressed = null;
    dragging = false;
    const suppress = suppressClick;
    suppressClick = null;
    // The click the release fires comes before the next task.
    if (suppress) window.setTimeout(() => document.removeEventListener("click", suppress, { capture: true }), 0);
  }, { capture: true, signal });

  return {
    press(event) {
      pressed = null;
      dragging = false;
      const layer = event.pointerType === "mouse" && !(event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
        ? pressedLayer(layers(), event.target, event.clientX, event.clientY)
        : null;
      if (!layer) return;
      carets = new GlyphCarets();
      const anchor = carets.at(layer, event.clientX, event.clientY, true);
      if (anchor) pressed = { layer, x: event.clientX, y: event.clientY, anchor };
    },
    cancel() {
      pressed = null;
    },
  };
}
