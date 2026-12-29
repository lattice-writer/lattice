/**
 * What shape.ts needs, read from a page: the ink box of each line of a
 * selected text node, and of the glyph left unselected beside each end of the
 * range. Only the glyphs at a line's ends are measured one by one.
 */
import type { Rect } from "./shape";

/** A full-width mark fills only half its box; these are empty on the right and on the left. */
const CLOSING = /[，。、：；！？」』）》】]/;
const OPENING = /[「『（《【]/;
const CJK = /[\u2e80-\u9fff\uff00-\uffef]/;
const RIGHT_TO_LEFT = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]/;

const boxOf = (rect: DOMRect): Rect => ({ left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom });

function charRect(node: Text, index: number, range: Range): DOMRect | undefined {
  range.setStart(node, index);
  range.setEnd(node, index + 1);
  const rects = range.getClientRects();
  // At a wrap WebKit gives an empty rect on the line above first.
  return rects[rects.length - 1];
}

/** The glyph at `index`, without the empty half of a full-width mark. */
function inkBox(node: Text, index: number, em: number, range: Range): Rect | null {
  const rect = charRect(node, index, range);
  if (!rect) return null;
  const box = boxOf(rect);
  const char = node.data[index]!;
  if (box.right - box.left > 0.8 * em) {
    if (OPENING.test(char)) box.left += 0.5 * em;
    else if (CLOSING.test(char)) box.right -= 0.5 * em;
  }
  return box;
}

/** Each text node's last measured part: its lines as the page gave them, and their ink boxes. */
const measured = new WeakMap<Text, { key: string; at: Rect; boxes: Rect[] }>();

/**
 * The selected part `[from, to)` of a text node, a box per line it wraps onto,
 * each from its first glyph to its last: the spaces a line was broken at are
 * left out. A line of nothing but spaces, code (whose indentation is its text)
 * and right-to-left text keep the boxes the page gives.
 */
export function textLineBoxes(node: Text, from: number, to: number, em: number, keepSpaces: boolean): Rect[] {
  const range = node.ownerDocument.createRange();
  range.setStart(node, from);
  range.setEnd(node, to);
  const rects = [...range.getClientRects()];
  if (keepSpaces || RIGHT_TO_LEFT.test(node.data.slice(from, to))) return rects.map(boxOf);
  if (!rects.length) return [];
  // A selection being dragged asks again for every line on every frame. The
  // same characters in lines of the same size end at the same ink, wherever
  // the page has moved them, so only a part that changed is searched again.
  const at = boxOf(rects[0]!);
  const tenth = (value: number) => Math.round(value * 10);
  const key = [em, from, to, node.data, ...rects.map((rect) => [tenth(rect.left - at.left), tenth(rect.top - at.top), tenth(rect.width), tenth(rect.height)].join())].join("|");
  const known = measured.get(node);
  if (known?.key === key) {
    const x = at.left - known.at.left;
    const y = at.top - known.at.top;
    return known.boxes.map((box) => ({ left: box.left + x, right: box.right + x, top: box.top + y, bottom: box.bottom + y }));
  }
  const boxes = rects.flatMap((line) => {
    if (line.width < 0.5) return [];
    // Characters come in line order, so each end of a line is found by halving.
    const first = (past: (middle: number) => boolean) => {
      let low = from;
      let high = to;
      while (low < high) {
        const mid = (low + high) >> 1;
        const rect = charRect(node, mid, range);
        if (rect && past((rect.top + rect.bottom) / 2)) high = mid;
        else low = mid + 1;
      }
      return low;
    };
    let start = first((middle) => middle > line.top);
    let end = first((middle) => middle > line.bottom) - 1;
    while (start <= end && !node.data[start]!.trim()) start++;
    while (end >= start && !node.data[end]!.trim()) end--;
    const head = start <= end ? inkBox(node, start, em, range) : null;
    const tail = head && inkBox(node, end, em, range);
    if (!head || !tail) return [boxOf(line)];
    return [{ left: head.left, right: tail.right, top: line.top, bottom: line.bottom }];
  });
  measured.set(node, { key, at, boxes });
  return boxes;
}

/**
 * The nearest glyph of `block` left unselected before the range's start
 * (`step` -1) or after its end (1), in whichever text node it is, as far as
 * its ink reaches towards the selection. Null when the block has none.
 */
export function neighbourBox(block: Element, range: Range, step: -1 | 1): Rect | null {
  const walker = block.ownerDocument.createTreeWalker(block, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node as Text);
  if (step < 0) nodes.reverse();
  const probe = block.ownerDocument.createRange();
  for (const node of nodes) {
    const length = node.data.length;
    // The whole node lies on the selected side of the end asked about.
    if (step < 0 ? range.comparePoint(node, 0) >= 0 : range.comparePoint(node, length) <= 0) continue;
    for (let i = step < 0 ? length - 1 : 0; i >= 0 && i < length; i += step) {
      if (!node.data[i]!.trim()) continue;
      if (step < 0 ? range.comparePoint(node, i) >= 0 : range.comparePoint(node, i + 1) <= 0) continue;
      const element = node.parentElement!;
      const em = parseFloat(element.ownerDocument.defaultView!.getComputedStyle(element).fontSize) || 16;
      const rect = charRect(node, i, probe);
      // Hidden markup (a formula's source) has no box; look further.
      if (!rect || rect.width < 0.1) continue;
      const box = boxOf(rect);
      // A CJK glyph's ink stops short of its box; a full-width mark's far short.
      const marks = step < 0 ? CLOSING : OPENING;
      const inset = box.right - box.left > 0.8 * em && marks.test(node.data[i]!) ? 0.5 * em : CJK.test(node.data[i]!) ? 0.06 * em : 0;
      if (step < 0) box.right -= inset;
      else box.left += inset;
      return box;
    }
  }
  return null;
}
