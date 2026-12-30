/**
 * The line an embedded page stands on: how wide it is, the scale of the note's
 * text on it, and the layout a page keeps while a gesture changes its line.
 *
 * A page nobody has resized lays itself out for the line it is given, which
 * dragging the divider of a row or of columns would change. For the drag it
 * keeps the layout it has and is scaled with its place, and the drag then
 * writes that size into the page's source.
 */
import { useLayoutEffect, useReducer, type RefObject } from "react";
import { PROSE_FONT_SIZE } from "../../../../settings/editor-fonts";

/** A size to write: how wide the page is drawn, and how wide it was laid out in its own pixels. */
export type KeptSize = { width: number | "100%"; pageWidth: number };

type Page = { kept: KeptSize | null; hold: (kept: KeptSize | null) => void };
/** The class of the element whose width is a page's line. */
export const PAGE_LINE = "lx-md-fit";
const pages = new WeakMap<Element, Page>();

export type HeldPages = {
  /** The size each page is held at, by its line. A page resized by hand keeps its layout anyway, and is left out. */
  kept: ReadonlyMap<Element, KeptSize>;
  /** Those that would lay themselves out anew on the line they have now, whose size must be written. */
  changed: () => ReadonlyMap<Element, KeptSize>;
  release: () => void;
};

/** Keep the layout of every page inside `within` until `release`. */
export function holdPages(within: Element): HeldPages {
  const kept = new Map<Element, KeptSize>();
  const before = new Map<Element, number>();
  for (const line of within.querySelectorAll(`.${PAGE_LINE}`)) {
    const page = pages.get(line);
    if (!page?.kept) continue;
    kept.set(line, page.kept);
    before.set(line, line.clientWidth);
    page.hold(page.kept);
  }
  return {
    kept,
    // A page narrower than its line keeps its layout by itself until the line is narrower than it.
    changed: () => new Map([...kept].filter(([line, { width }]) => (
      Math.abs(line.clientWidth - before.get(line)!) >= 1 && (width === "100%" || line.clientWidth < width)
    ))),
    release: () => {
      for (const line of kept.keys()) pages.get(line)?.hold(null);
    },
  };
}

/** The note's text size over the size a page's own text is drawn for. */
function textScale(line: Element): number {
  const size = Number.parseFloat(getComputedStyle(line.closest(".lx-md-surface") ?? line).fontSize);
  return size > 0 ? size / PROSE_FONT_SIZE : 1;
}

type Line = { width: number; text: number };
const replaceLine = (current: Line, next: Line) => (current.width === next.width && current.text === next.text ? current : next);
const replaceHeld = (_: KeptSize | null, next: KeptSize | null) => next;

export function usePageLine(line: RefObject<HTMLElement | null>): {
  /** 0 before it is laid out. */
  width: number;
  /** The scale of a page nobody has resized. */
  text: number;
  held: KeptSize | null;
  /** Say, once drawn, what size a gesture starting now would hold the page at. */
  offer: (kept: KeptSize | null) => void;
} {
  const [{ width, text }, setLine] = useReducer(replaceLine, { width: 0, text: 1 });
  const [held, hold] = useReducer(replaceHeld, null);
  useLayoutEffect(() => {
    const element = line.current;
    if (!element) return;
    const read = () => setLine({ width: element.clientWidth, text: textScale(element) });
    read();
    const observer = new ResizeObserver(read);
    observer.observe(element);
    // Changing the text size in Settings resizes no line here; both apps send this once the new size is set.
    window.addEventListener("resize", read);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", read);
    };
  }, [line]);
  return {
    width,
    text,
    held,
    offer: (kept) => {
      if (line.current) pages.set(line.current, { kept, hold });
    },
  };
}
