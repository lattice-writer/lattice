/**
 * Where a draft would write, as an offset of the Markdown without its
 * byte-order mark. A caret that shows at the end of a line stands after the
 * syntax closing that line, and an empty line the page alone holds stands after
 * the whole block above it; a draft writing at the caret's nearest character
 * would otherwise write inside the formatting, table or code block above.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { inTable, lineBefore, lineIsEmpty } from "./draft-lock";
import { offsetAt, source, wordsAt } from "./draft-probe";
import { adoptNodes, serializeMarkdown } from "./markdown-document";
import { SourceMap } from "./source-map";

/** Closing syntax that may follow a line's last character. */
const CLOSING = /^(?:\*|_|~~|==|\+\+|`|\$|\]\((?:[^()\n]|\([^()\n]*\))*\)|\]\[[^\]\n]*\]|\]|<\/[A-Za-z][\w-]*>|>|[ \t]+#+(?=[ \t]*(?:\r?\n|$)))+(?=[ \t]*(?:\||\r?\n|$))/;
const FENCE = /^\r?\n[ \t>]*(?:`{3,}|~{3,})/;

/** The last top-level block within `limit`, as its child index and where it ends; `inFile` takes the one ending last in the file. */
export function blockAbove(doc: PmNode, map: SourceMap, limit: (child: number, end: number) => boolean, inFile = false): { child: number; end: number } | null {
  const bom = map.text.length - source(map).length;
  let found: { child: number; end: number } | null = null;
  for (let child = doc.childCount - 1; child >= 0; child -= 1) {
    const node = doc.child(child);
    const range = map.blockRange(child);
    if (!range || (node.type.name === "paragraph" && !node.content.size) || !limit(child, range.to - bom)) continue;
    if (!found || range.to - bom > found.end) found = { child, end: range.to - bom };
    if (!inFile) break;
  }
  return found;
}

/** Where words would go in the file, and what has to precede them there. */
/** `cut` is the page without a line break the file lacks, which is then typed like any new one. */
/** `guard` marks a `lead` the file does not miss: only a word typed against the point needs it. */
export type Place = { at: number; lead: string; guard?: boolean; cut?: { doc: PmNode; pos: number } };

/**
 * The place for words typed on the empty textblock at `head`, as the serializer
 * would write them (the space after a bare marker). Null where the file holds
 * no such line, so it is written like any new one.
 */
export function emptyLine(doc: PmNode, map: SourceMap, head: number): Place | null {
  const $head = doc.resolve(head);
  if (!$head.parent.isTextblock || $head.parent.content.size) return null;
  // A blank line of the source is not a node: an empty paragraph at the top level is the page's own.
  if ($head.depth === 1 && $head.parent.type.name === "paragraph") return null;
  let written: string;
  try {
    written = serializeMarkdown(new Transform(doc).insert(head, doc.type.schema.text("\uE000")).doc, map.baseline).text.replace(/^\uFEFF/, "");
  } catch {
    return null;
  }
  const held = source(map);
  const mark = written.indexOf("\uE000");
  const at = held.length - (written.length - mark - 1);
  // A list the serializer would restyle (hand-indented, say) is read from the file instead.
  if (mark < 0 || at < 0 || at > mark || !held.endsWith(written.slice(mark + 1)) || !written.startsWith(held.slice(0, at))) return bareItem(doc, map, head);
  const lead = written.slice(at, mark).replace(/\r\n/g, "\n");
  // A new line in `lead` is a line the file lacks, except inside a code block's own fences.
  return lead.includes("\n") && !$head.parent.type.spec.code ? null : { at, lead };
}

/** A list marker with nothing after it. */
const BARE = /^[ \t>]*(?:[-*+]|\d+[.)])(?:[ \t]+\[[ xX]\])?[ \t]*$/;

/** An empty list item's own line: the bare marker after the words above, one further on for each empty item between. */
function bareItem(doc: PmNode, map: SourceMap, head: number): Place | null {
  const $head = doc.resolve(head);
  if ($head.depth < 2 || !/item$/i.test($head.node(-1).type.name) || $head.index(-1)) return null;
  let skip = 0;
  let above = lineBefore(doc, head);
  while (above != null && !doc.resolve(above).parent.content.size) {
    skip += 1;
    above = lineBefore(doc, above);
  }
  const from = above == null ? 0 : offsetAt(map, above);
  if (from == null) return null;
  const text = source(map);
  let start = above == null ? 0 : text.indexOf("\n", from) + 1;
  if (above != null && !start) return null;
  for (const raw of text.slice(start).split("\n")) {
    const line = raw.replace(/\r$/, "");
    if (BARE.test(line)) {
      if (!skip) return { at: start + line.length, lead: /[ \t]$/.test(line) ? "" : " " };
      skip -= 1;
    } else if (line.trim()) {
      return null;
    }
    start += raw.length + 1;
  }
  return null;
}

/** A line's trailing space may not be in the file: place the line without it, and give back what the file lacks. */
function beforeSpace(doc: PmNode, map: SourceMap, end: number): Place | null {
  const $end = doc.resolve(end);
  if (!$end.parent.isTextblock || $end.parent.type.spec.code || end !== $end.end()) return null;
  const spaces = /[ \t]+$/.exec($end.nodeBefore?.text ?? "")?.[0];
  if (!spaces) return null;
  const trimmed = new Transform(doc).delete(end - spaces.length, end).doc;
  const place = caretPlace(trimmed, new SourceMap(trimmed, adoptNodes(map.baseline, trimmed), map.text), end - spaces.length);
  // Past a break the file lacks, the spaces are typed along with it.
  if (!place || place.cut) return place;
  return source(map).startsWith(spaces, place.at) ? { at: place.at + spaces.length, lead: "" } : { at: place.at, lead: spaces };
}

/** A line of nothing but spaces, which Markdown reads as an empty one: its content's range. */
export function spacesOnly(doc: PmNode, pos: number): { from: number; to: number } | null {
  const $pos = doc.resolve(pos);
  const { parent } = $pos;
  if (!parent.isTextblock || parent.type.spec.code || parent.childCount !== 1 || !/^[ \t]+$/.test(parent.firstChild!.text ?? "")) return null;
  return { from: $pos.start(), to: $pos.end() };
}

/** The position after the top-level child `child`. */
export function afterChild(doc: PmNode, child: number): number {
  let after = 0;
  for (let index = 0; index <= child; index += 1) after += doc.child(index).nodeSize;
  return after;
}

export function caretPlace(doc: PmNode, map: SourceMap, head: number): Place | null {
  const spaces = spacesOnly(doc, head);
  if (spaces) {
    const blank = new Transform(doc).delete(spaces.from, spaces.to).doc;
    return caretPlace(blank, new SourceMap(blank, adoptNodes(map.baseline, blank), map.text), spaces.from);
  }
  const empty = emptyLine(doc, map, head);
  if (empty) return empty;
  const plain = (at: number | null) => (at == null ? null : { at, lead: "" });
  let pos = head;
  if (lineIsEmpty(doc, head)) {
    const $head = doc.resolve(head);
    if ($head.parent.content.size) {
      // After a line break: just past it where the file has it, else a new line at the break.
      const kept = wordsAt(doc, map, head, null);
      if (kept) return kept;
      const cut = new Transform(doc).delete(head - 1, head).doc;
      const place = caretPlace(cut, new SourceMap(cut, adoptNodes(map.baseline, cut), map.text), head - 1);
      return place && { ...place, cut: place.cut ?? { doc: cut, pos: head - 1 } };
    }
    const above = $head.depth === 1 ? blockAbove(doc, map, (child) => child < $head.index(0)) : null;
    if (above) return plain(above.end);
    // An empty cell of a padded table has its own place; the line above it is another cell.
    const cell = inTable(doc, head) ? offsetAt(map, head) : null;
    if (cell != null) return plain(cell);
    // A new line inside a list or quote: the end of the line above stands for it.
    const before = lineBefore(doc, head);
    if (before == null) return plain(offsetAt(map, head));
    pos = before;
  }
  // Looked for first: a space the file lacks can be matched to the newline after the line.
  const trailing = beforeSpace(doc, map, pos);
  // Seen from the line below, the space is behind the point already.
  if (trailing) return pos === head ? trailing : plain(trailing.at);
  let guess = offsetAt(map, pos);
  const $pos = doc.resolve(pos);
  if (guess != null && $pos.parent.isTextblock && $pos.pos === $pos.end()) {
    const rest = source(map).slice(guess);
    // Past the closing fence only from the line below: at the code's end the caret is still inside it.
    const closing = ($pos.parent.type.spec.code ? (pos === head ? null : FENCE) : CLOSING)?.exec(rest);
    guess += closing?.[0].length ?? 0;
  }
  // From the line below, past the closing syntax is past the whole line.
  if (pos !== head && guess != null) return plain(guess);
  return wordsAt(doc, map, pos, guess);
}

/** The same place as the (row, column) the host is told. */
export function caretRowColumn(doc: PmNode, map: SourceMap, head: number): [number, number] | null {
  const offset = caretPlace(doc, map, head)?.at;
  if (offset == null) return null;
  const lines = source(map).slice(0, offset).split("\n");
  return [lines.length - 1, lines.at(-1)!.length];
}
