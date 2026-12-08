/**
 * Where a press or a drag lands among a text layer's glyphs when it is not on
 * one. The layer lets blank space and links take the press (see
 * pdf-viewer.css), so WebKit starts no selection there; pdf-text-layer-selection
 * starts and extends one from the caret found here instead.
 */

/* eslint-disable lingui/no-unlocalized-strings -- DOM selector only. */

const GLYPH_SPANS = "span:not(.markedContent):not(.endOfContent)";

export type GlyphCaret = { node: Text; offset: number };

type Item = { span: HTMLElement; left: number; top: number; right: number; bottom: number };

/** A glyph box farther than this many line heights above or below a press is not "beside text". */
const PRESS_REACH = 1;

const itemsOf = (textLayer: HTMLElement): Item[] => {
  const origin = textLayer.getBoundingClientRect();
  const items: Item[] = [];
  for (const span of textLayer.querySelectorAll<HTMLElement>(GLYPH_SPANS)) {
    if (!span.textContent) continue;
    const box = span.getBoundingClientRect();
    if (box.width < 0.5 || box.height < 0.5) continue;
    items.push({ span, left: box.left - origin.left, top: box.top - origin.top, right: box.right - origin.left, bottom: box.bottom - origin.top });
  }
  return items;
};

const gap = (value: number, low: number, high: number) => (value < low ? low - value : value > high ? value - high : 0);

function firstText(span: HTMLElement): Text | null {
  const walker = document.createTreeWalker(span, NodeFilter.SHOW_TEXT);
  return walker.nextNode() as Text | null;
}

/** The character boundary of `length` characters nearest `x` along the box, spread evenly: the layer stretches each run to the PDF's own width. */
function offsetAt(length: number, x: number, box: Item, origin: DOMRect): number {
  const fraction = (x - origin.left - box.left) / (box.right - box.left);
  return Math.min(length, Math.max(0, Math.round(fraction * length)));
}

/** Glyph boxes of a layer, measured once per drag: they hold still while the pointer moves. */
export class GlyphCarets {
  private readonly cache = new Map<HTMLElement, Item[]>();

  /**
   * The caret nearest the point: the glyph box on its own line first, then the
   * horizontally nearest on that line. With `reach`, a point farther from every
   * line than a line height is beside no text and gives null.
   */
  at(textLayer: HTMLElement, x: number, y: number, reach = false): GlyphCaret | null {
    let items = this.cache.get(textLayer);
    if (!items) this.cache.set(textLayer, items = itemsOf(textLayer));
    const origin = textLayer.getBoundingClientRect();
    const px = x - origin.left;
    const py = y - origin.top;
    let best: Item | null = null;
    let bestDy = Infinity;
    let bestDx = Infinity;
    for (const item of items) {
      const dy = gap(py, item.top, item.bottom);
      const dx = gap(px, item.left, item.right);
      if (dy < bestDy - 0.5 || (Math.abs(dy - bestDy) <= 0.5 && dx < bestDx)) {
        best = item;
        bestDy = dy;
        bestDx = dx;
      }
    }
    if (!best || (reach && bestDy > (best.bottom - best.top) * PRESS_REACH)) return null;
    const text = firstText(best.span);
    return text ? { node: text, offset: offsetAt(text.length, x, best, origin) } : null;
  }
}
