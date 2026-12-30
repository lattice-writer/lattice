/**
 * What the review popovers share: where one is placed against its mark, the
 * mark under an event, and closing one the pointer opened once it is off.
 */
import { useEffect, useEffectEvent } from "react";
import { computePosition, flip, offset, shift } from "@floating-ui/dom";
import { drawnBox } from "../block-notes";

export function place(element: HTMLElement, anchor: { getBoundingClientRect: () => DOMRect }, placement: "top" | "bottom" | "bottom-start" = "top") {
  void computePosition(anchor, element, {
    placement,
    strategy: "fixed",
    middleware: [offset(6), flip({ padding: 8 }), shift({ padding: 8 })],
  }).then(({ x, y, placement: side }) => {
    element.style.left = `${x}px`;
    element.style.top = `${y}px`;
    // The side it landed on, after any flip: the entrance travels from it.
    element.dataset.side = side.split("-")[0];
  });
}

export const markOf = (target: EventTarget | null, attribute: string) =>
  (target instanceof Element ? target.closest<HTMLElement>(`[${attribute}]`) : null);

/** The smallest box holding every rect, `margin` wider on each side. */
export function around(rects: DOMRect[], margin = 0): DOMRect {
  const left = Math.min(...rects.map((rect) => rect.left)) - margin;
  const top = Math.min(...rects.map((rect) => rect.top)) - margin;
  const right = Math.max(...rects.map((rect) => rect.right)) + margin;
  const bottom = Math.max(...rects.map((rect) => rect.bottom)) + margin;
  return new DOMRect(left, top, right - left, bottom - top);
}

/**
 * Closes a card the pointer opened once the pointer is off its way to it:
 * outside the box around the card and what it is about (`about`), 4px
 * wider, which takes in the gap the card is placed across, or out of the
 * page. Leaving the mark itself closes nothing, or the pointer could never
 * cross that gap. `card` is null while nothing the pointer opened is shown:
 * a card opened from the keyboard or by focus stays however the pointer
 * moves.
 */
export function useCloseOffTheWay(card: HTMLElement | null, about: () => DOMRect | null, close: () => void) {
  const moved = useEffectEvent((event: PointerEvent) => {
    const anchor = about();
    if (!card || !anchor) return close();
    const box = around([anchor, card.getBoundingClientRect()], 4);
    if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) close();
  });
  const left = useEffectEvent(close);
  useEffect(() => {
    if (!card) return;
    const move = (event: PointerEvent) => moved(event);
    // Off the page the pointer sends no moves, so its leaving closes the card.
    const out = (event: MouseEvent) => {
      if (!event.relatedTarget) left();
    };
    window.addEventListener("pointermove", move);
    document.addEventListener("mouseout", out);
    return () => {
      window.removeEventListener("pointermove", move);
      document.removeEventListener("mouseout", out);
    };
  }, [card]);
}

/** The editor's layer, which holds the document and the margin's pins. */
export const layerOf = (surface: HTMLElement) => surface.closest<HTMLElement>(".lx-md-editor") ?? surface;

/**
 * The box around a comment's passage and its pin: every piece the editor
 * drew of it, as many as its formatting split it into. Null once none is
 * drawn (the passage was edited away).
 */
export function passageBox(surface: HTMLElement, id: string): DOMRect | null {
  const key = CSS.escape(id);
  const rects = [...layerOf(surface).querySelectorAll(`[data-lx-comment="${key}"], [data-lx-comment-pin~="${key}"], [data-lx-comment-block~="${key}"]`)]
    .map((piece) => (piece.hasAttribute("data-lx-comment-block") ? drawnBox(piece) : piece).getBoundingClientRect())
    // A piece with no box is not laid out; its zero rect would stretch the box to the window's corner.
    .filter((rect) => rect.width > 0 || rect.height > 0);
  return rects.length ? around(rects) : null;
}
