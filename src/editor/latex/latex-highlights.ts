/**
 * Highlights in LaTeX source: the `\colorbox[HTML]{FFF1A6}{…}` the selection
 * toolbar writes, the GPUI app's breakable `\latticehl{FFF1A6}{…}` (lattice#1476), a `\colorbox{yellow}{…}` typed by hand, and soul's `\hl{…}`
 * (coloured by `\sethlcolor`, which this does not follow). Pure text, so the
 * toolbar, its Remove and the Annotations panel read highlights the same way.
 */
import type { TextEdit } from "./latex-edits";

export type LatexHighlight = {
  /** The command's backslash. */
  from: number;
  /** Just past the closing brace. */
  to: number;
  /** The highlighted text, inside the last pair of braces. */
  contentFrom: number;
  contentTo: number;
  /** `#RRGGBB` for an HTML colour, a colour name as written, or null for `\hl`. */
  color: string | null;
  /** A `\colorbox`: one box TeX never breaks across lines. */
  boxed: boolean;
};

const START = /\\(?:colorbox|latticehl|hl)(?![A-Za-z@])/g;
const COMMAND = /^\\(?:colorbox|latticehl|hl)(?![A-Za-z@])/;

/** Just past the brace that closes the group opened at `open`, or -1 when it never closes. */
function groupEnd(text: string, open: number): number {
  let depth = 0;
  for (let index = open; index < text.length; index += 1) {
    const char = text[index];
    if (char === "\\") index += 1;
    else if (char === "{") depth += 1;
    else if (char === "}" && --depth === 0) return index + 1;
  }
  return -1;
}

function skipSpace(text: string, index: number): number {
  while (text[index] === " " || text[index] === "\t") index += 1;
  return index;
}

/** The highlight whose command starts at `from`, or null when the text there is not one. */
function highlightFrom(text: string, from: number): LatexHighlight | null {
  // `\\colorbox` is a line break followed by the word: an even run of
  // backslashes in front means this one is escaped.
  let slashes = 0;
  while (text[from - 1 - slashes] === "\\") slashes += 1;
  if (slashes % 2) return null;
  const boxed = text.startsWith("\\colorbox", from);
  const breakable = text.startsWith("\\latticehl", from);
  let index = skipSpace(text, from + (boxed ? 9 : breakable ? 10 : 3));
  let color: string | null = null;
  if (boxed || breakable) {
    // `\latticehl`'s colour is always HTML.
    let model = breakable ? "HTML" : "";
    if (boxed && text[index] === "[") {
      const close = text.indexOf("]", index);
      if (close < 0) return null;
      model = text.slice(index + 1, close).trim();
      index = skipSpace(text, close + 1);
    }
    if (text[index] !== "{") return null;
    const specEnd = groupEnd(text, index);
    if (specEnd < 0) return null;
    const spec = text.slice(index + 1, specEnd - 1).trim();
    color = /^html$/i.test(model) && /^[0-9a-f]{6}$/i.test(spec) ? `#${spec.toUpperCase()}` : spec;
    index = skipSpace(text, specEnd);
  }
  if (text[index] !== "{") return null;
  const to = groupEnd(text, index);
  if (to < 0) return null;
  return { from, to, contentFrom: index + 1, contentTo: to - 1, color, boxed };
}

/** Every highlight in `text`, in order; a highlight nested in another follows it. */
export function latexHighlights(text: string): LatexHighlight[] {
  const found: LatexHighlight[] = [];
  START.lastIndex = 0;
  for (let match = START.exec(text); match; match = START.exec(text)) {
    const highlight = highlightFrom(text, match.index);
    if (highlight) found.push(highlight);
  }
  return found;
}

/** How far from a selection a highlight's ends may lie (a highlighted paragraph, not a chapter). */
const REACH = 4000;

/** A document as CodeMirror's `Text` reads it, so a selection need not copy the whole file. */
type Doc = { length: number; sliceString: (from: number, to?: number) => string };

/**
 * The innermost highlight around `[from, to)`: one whose text holds the
 * selection, or whose command the selection covers exactly. It reads only
 * the text near the selection, so it is cheap enough for every selection change.
 */
export function highlightAround(doc: Doc, from: number, to: number): LatexHighlight | null {
  const offset = Math.max(0, from - REACH);
  const text = doc.sliceString(offset, Math.min(doc.length, to + REACH));
  const start = from - offset;
  const end = to - offset;
  for (let at = start; at >= 0;) {
    const candidate = Math.max(text.lastIndexOf("\\colorbox", at), text.lastIndexOf("\\latticehl", at), text.lastIndexOf("\\hl", at));
    if (candidate < 0) return null;
    // `\hline` and its like start the same way.
    const found = COMMAND.test(text.slice(candidate, candidate + 10)) ? highlightFrom(text, candidate) : null;
    if (found && ((found.contentFrom <= start && end <= found.contentTo) || (found.from === start && found.to === end))) {
      return {
        from: found.from + offset, to: found.to + offset,
        contentFrom: found.contentFrom + offset, contentTo: found.contentTo + offset,
        color: found.color, boxed: found.boxed,
      };
    }
    at = candidate - 1;
  }
  return null;
}

/**
 * Whether a highlight around the selection `from`…`to` of `text` would leave its braces unbalanced
 * (`crosses_braces` in the GPUI app's highlights.rs): the selection holds a `{` without its `}` or the other way
 * round, as one that starts on an older highlight's `{` and ends inside its text does, or its ends fall where the
 * highlight's own braces would be read as something else: just after a backslash, on the end of a backslash it
 * holds, or inside a comment.
 */
export function crossesBraces(text: string, from: number, to: number): boolean {
  let at = from > 0 ? text.lastIndexOf("\n", from - 1) + 1 : 0;
  for (; at < from; at += 1) {
    if (text[at] === "\\") at += 1;
    else if (text[at] === "%") return true;
  }
  if (at > from) return true;
  let depth = 0;
  for (; at < to; at += 1) {
    const char = text[at];
    if (char === "\\") at += 1;
    else if (char === "%") {
      const newline = text.indexOf("\n", at);
      if (newline < 0 || newline >= to) return true;
      at = newline;
    } else if (char === "{") depth += 1;
    else if (char === "}" && depth-- === 0) return true;
  }
  return at > to || depth !== 0;
}

/** The command that opens a highlight of `color` (`#RRGGBB`, or a colour name). */
export function highlightOpening(color: string): string {
  const hex = color.trim().match(/^#?([0-9a-f]{6})(?:[0-9a-f]{2})?$/i);
  return hex ? `\\colorbox[HTML]{${hex[1]!.toUpperCase()}}{` : `\\colorbox{${color.trim() || "yellow"}}{`;
}

/** Take the highlight off, leaving its text where it was. */
export function removeHighlight(highlight: LatexHighlight): TextEdit[] {
  return [
    { from: highlight.from, to: highlight.contentFrom, insert: "" },
    { from: highlight.contentTo, to: highlight.to, insert: "" },
  ];
}

/** Give the highlight another colour, its text untouched. */
export function recolorHighlight(highlight: LatexHighlight, color: string): TextEdit {
  return { from: highlight.from, to: highlight.contentFrom, insert: highlightOpening(color) };
}

/** The highlight colors a source already uses, most used first, for the custom picker's "In this document". */
export function documentHighlightColors(source: string | undefined): string[] {
  if (!source) return [];
  const counts = new Map<string, number>();
  for (const highlight of latexHighlights(source)) {
    const hex = highlight.color?.toUpperCase();
    if (hex && /^#[0-9A-F]{6}$/.test(hex)) counts.set(hex, (counts.get(hex) ?? 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1]).map(([hex]) => hex);
}
