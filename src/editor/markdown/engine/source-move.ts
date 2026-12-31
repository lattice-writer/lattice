/**
 * A dragged block's move written as a move of its own lines, so nothing but
 * those lines and the blank lines around them changes: a table's padding or a
 * list's indent beside them stays as authored. The lines take the prefix of
 * the place they land in (an item's indent, a quote's `>`), and ordered
 * markers follow their new order. The serializer (markdown-document.ts) reads
 * each candidate back and keeps the first that means what the editor shows;
 * where none does, it writes the changed blocks itself. A copy (block-copy.ts)
 * repeats the lines of what it copies the same way, so a table or an HTML
 * block is copied exactly as it was written.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { pairSyntax, walks } from "./columns-kept";
import { isItem, isList } from "./list-fold-model";
import type { MarkdownBaseline } from "./markdown-document";
import { parseMarkdownTree } from "./markdown-syntax";

type Placed = { first: number; last: number; prefix: string; parent: PmNode | null };
type Point = { line: number; column: number; offset?: number };
type Syntax = { type: string; position?: { start: Point; end: Point }; children?: Syntax[] };
/** A line of the body; `item` marks the line holding that list item's marker. */
type Line = { text: string; item?: PmNode };

const MARKER = /^([-+*]|\d{1,9}[.)])([ \t]{1,4}(?![ \t])|[ \t])?/;
/** A line holding nothing but indentation and quote marks. */
const BLANK = /^[\s>]*$/;
/** A list marker or other text turned into the spaces its continuation lines hold in its place. */
const blank = (prefix: string) => prefix.replace(/[^>\s]/g, " ");

/** Where each block of the entry stands in the body, walking the document and the syntax tree together. */
function place(placed: Map<PmNode, Placed>, lines: readonly Line[], node: PmNode, syntax: Syntax, base: number, parent: PmNode | null): void {
  const { position } = syntax;
  if (!position) return;
  const first = base + position.start.line - 1;
  let last = base + position.end.line - 1;
  while (last > first && BLANK.test(lines[last]?.text ?? "")) last -= 1;
  // A top-level block has no container prefix: spaces its text opens with (a fence's, a source list's) are its own.
  const prefix = parent ? lines[first]!.text.slice(0, position.start.column - 1) : "";
  placed.set(node, { first, last, prefix, parent });
  if (!walks(node)) return;
  for (const { child, first: head, last: tail } of pairSyntax(node, syntax.children ?? []) ?? []) {
    place(placed, lines, child, { type: head.type, position: { start: head.position!.start, end: tail.position!.end }, children: head.children }, base, node);
  }
}

/** The prefix a child of `container` takes on its lines; `sibling` is one already there. */
function childPrefix(placed: Map<PmNode, Placed>, lines: readonly Line[], container: PmNode | null, sibling: PmNode): string | null {
  if (!container) return "";
  // A component's tags are not placed: its body's blocks take the prefix of one already there.
  if (container.type.name === "latticeComponent") return blank(placed.get(sibling)!.prefix);
  const own = placed.get(container);
  if (!own) return null;
  if (isList(container)) return blank(placed.get(sibling)?.prefix ?? own.prefix);
  if (isItem(container)) {
    const marker = MARKER.exec(lines[own.first]!.text.slice(own.prefix.length))?.[0];
    return marker ? blank(own.prefix) + " ".repeat(marker.length) : null;
  }
  const beside = placed.get(sibling)?.prefix;
  return beside !== undefined ? blank(beside) : null;
}

/** Where `node` stands in `doc`, found by identity. */
function positionOf(doc: PmNode, node: PmNode): number | null {
  let found: number | null = null;
  doc.descendants((child, pos) => {
    if (child === node) found = pos;
    return found === null;
  });
  return found;
}

type Landing = { after: boolean; sibling: PmNode; container: PmNode | null; list: PmNode | null };

/**
 * The unchanged neighbour the moved nodes now stand beside. A list built
 * around them is stepped out of, to the neighbour of that list.
 */
function landing(doc: PmNode, placed: Map<PmNode, Placed>, moved: readonly PmNode[]): Landing | null {
  const pos = positionOf(doc, moved[0]!);
  if (pos === null) return null;
  let $at = doc.resolve(pos);
  let count = moved.length;
  const list = isList($at.parent) ? $at.parent : null;
  for (;;) {
    const { parent } = $at;
    const index = $at.index();
    const before = index > 0 ? parent.child(index - 1) : null;
    const after = index + count < parent.childCount ? parent.child(index + count) : null;
    const sibling = before && placed.has(before) ? before : after && placed.has(after) ? after : null;
    if (sibling) return { after: sibling === before, sibling, container: placed.get(sibling)!.parent, list };
    if (!isList(parent) || $at.depth === 0) return null;
    $at = doc.resolve($at.before());
    count = 1;
  }
}

/** The marker a moved item takes in `list`: its own where the kind matches, else one of the list's kind. */
function markerFor(list: PmNode | null, own: string): string {
  if (!list) return own;
  const ordered = list.type.name === "orderedList";
  if (ordered) return /^\d/.test(own) ? own.replace(/[.)]/, String(list.attrs.delimiter ?? ".")) : `1${String(list.attrs.delimiter ?? ".")}`;
  return String(list.attrs.bullet ?? "-");
}

/** The moved lines as they read at their new place, under `prefix`. */
function rewritten(lines: readonly Line[], placed: Map<PmNode, Placed>, moved: readonly PmNode[], to: Landing, prefix: string): Line[] | null {
  const result: Line[] = [];
  let end = -1;
  for (const node of moved) {
    const own = placed.get(node)!;
    const outer = blank(own.prefix);
    // The blank lines authored between two moved siblings come along.
    for (let index = end + 1; end >= 0 && index < own.first; index += 1) result.push({ text: prefix.trimEnd() });
    end = own.last;
    const marker = isItem(node) ? MARKER.exec(lines[own.first]!.text.slice(own.prefix.length)) : null;
    if (isItem(node) && !marker) return null;
    const next = marker ? markerFor(to.list, marker[1]!) + (marker[2] ?? " ") : "";
    for (let index = own.first; index <= own.last; index += 1) {
      const { text, item } = lines[index]!;
      if (index === own.first) {
        const body = text.slice(own.prefix.length + (marker?.[0].length ?? 0));
        result.push({ text: prefix + next + body, item });
        continue;
      }
      const inner = outer + " ".repeat(marker?.[0].length ?? 0);
      const strip = text.startsWith(inner) ? inner.length : text.startsWith(outer) ? outer.length : Math.min(/^[\s>]*/.exec(text)![0].length, outer.length);
      const widen = text.startsWith(inner) ? " ".repeat(next.length) : "";
      const rest = text.slice(strip);
      // A blank line keeps the quote markers that are its own, or a quote would come apart into two.
      result.push({ text: rest ? prefix + widen + rest : prefix.trimEnd(), item });
    }
  }
  return result;
}

/** Ordered markers of every list the move changed, numbered in their new order. */
function renumber(lines: Line[], before: PmNode, after: PmNode): void {
  const old = new Set<PmNode>();
  before.descendants((node) => { old.add(node); });
  const numbers = new Map<PmNode, number>();
  after.descendants((node) => {
    if (node.type.name !== "orderedList" || old.has(node)) return;
    const start = Number(node.attrs.start ?? 1);
    node.forEach((item, _offset, index) => numbers.set(item, start + (node.attrs.incrementListMarker ? index : 0)));
  });
  for (const line of lines) {
    const number = line.item && numbers.get(line.item);
    if (number !== undefined) line.text = line.text.replace(/^([\s>]*)\d+/, `$1${number}`);
  }
}

/** `rest` with `block` put in before line `where`, parted from its neighbours by a blank line as `before` and `after` ask. */
function* put(rest: readonly Line[], where: number, block: readonly Line[], gap: Line, before: boolean, after: boolean): Generator<Line[]> {
  const insert = [...block];
  const above = rest[where - 1];
  const below = rest[where];
  if (before && above && !BLANK.test(above.text)) insert.unshift({ ...gap });
  if (after && below && !BLANK.test(below.text)) insert.push({ ...gap });
  // A list ends without a blank line under it where the file ends.
  if (where === rest.length && above?.text === "") yield [...rest.slice(0, -1), ...insert, above];
  yield [...rest.slice(0, where), ...insert, ...rest.slice(where)];
}

/** The body with the copied lines put in before line `at`, one spacing of blank lines at a time. */
function* inserted(lines: readonly Line[], at: number, block: readonly Line[], prefix: string, loose: boolean): Generator<Line[]> {
  for (const before of [loose, !loose]) {
    for (const after of [loose, !loose]) yield* put(lines, at, block, { text: prefix.trimEnd() }, before, after);
  }
}

/** Each item of the originals to its copy, so a copied line is numbered as the copy it belongs to. */
function pairItems(pairs: Map<PmNode, PmNode>, original: PmNode, copy: PmNode): void {
  if (isItem(original)) pairs.set(original, copy);
  original.forEach((child, _offset, index) => pairItems(pairs, child, copy.child(index)));
}

/** The body with the moved lines taken out and put back, one spacing of blank lines at a time. */
function* spliced(lines: readonly Line[], from: number, to: number, at: number, block: readonly Line[], prefix: string, loose: boolean): Generator<Line[]> {
  const gap: Line = { text: prefix.trimEnd() };
  const isBlank = (line: Line | undefined) => !!line && BLANK.test(line.text);
  // One blank line goes with the removed lines, else both (two lists they stood between become one), else none.
  for (const drop of [1, 2, 0]) {
    for (const before of [loose, !loose]) {
      for (const after of [loose, !loose]) {
        let low = from;
        let high = to + 1;
        // One of the blank lines the removal leaves doubled, or trailing, goes with it.
        if (drop === 2) {
          if (!isBlank(lines[high]) || !isBlank(lines[low - 1])) continue;
          high += 1;
          low -= 1;
        } else if (drop && isBlank(lines[high]) && (low === 0 || isBlank(lines[low - 1]))) {
          // At the end of a quote it is the quote's own `>` line that goes, not the line closing the quote.
          if (low > 0 && lines[low - 1]!.text.length > lines[high]!.text.length) low -= 1;
          else high += 1;
        } else if (drop && isBlank(lines[low - 1]) && !lines.slice(high).some((line) => line.text !== "")) low -= 1;
        const rest = [...lines.slice(0, low), ...lines.slice(high)];
        const where = at >= high ? at - (high - low) : Math.min(at, low);
        yield* put(rest, where, block, gap, before, after);
      }
    }
  }
}

type Move = { before: PmNode; moved: readonly PmNode[]; copies?: readonly PmNode[] };

const moves = new WeakMap<PmNode, Move>();

/** Note that `after` is `before` with the nodes of `moved` moved, or copied as `copies`, for the next time `after` is written. */
export function rememberMove(after: PmNode, before: PmNode, moved: readonly PmNode[], copies?: readonly PmNode[]): void {
  moves.set(after, { before, moved, copies });
}

// Host history rebuilds the document, so that its nodes no longer have
// the identities shared by the original move's two sides. Keep that pair
// for the reverse step, never a chain of the rebuilt documents.
const replay = new WeakMap<PmNode, { here: PmNode; other: PmNode }>();

/** Only an exact undo or redo of a move or copy can distinguish otherwise
 * identical siblings by identity. A removed copy has no position. */
export function replayMove(current: PmNode, restored: PmNode): ((pos: number) => number | null) | null {
  const pair = replay.get(current);
  const from = pair?.here ?? current;
  const to = pair?.other.eq(restored) ? pair.other : moves.get(from)?.before;
  if (!to?.eq(restored)) return null;
  replay.set(restored, { here: to, other: from });
  return (pos) => positionOf(to, from.nodeAt(pos)!);
}

/** The bodies `after` may be written as by moving or repeating lines alone, the likeliest first; none where it is not a remembered move or copy. */
export function* movedBodies(after: PmNode, baseline: MarkdownBaseline): Generator<string> {
  const move = moves.get(after);
  if (!move) return;
  const { before, moved, copies } = move;
  // A move among the page's own blocks is left to the serializer, which keeps each block's bytes without a second read.
  const kept = new Set(before.children);
  if (!copies && after.children.every((block) => kept.has(block))) return;
  const body = baseline.entries.map((entry) => entry.gapBefore + entry.source).join("") + baseline.trailing;
  const lines: Line[] = body.split("\n").map((text) => ({ text }));
  const placed = new Map<PmNode, Placed>();
  let line = 0;
  for (const entry of baseline.entries) {
    line += entry.gapBefore.split("\n").length - 1;
    const syntax = parseMarkdownTree(entry.source).children as unknown as Syntax[];
    const head = syntax[0];
    const tail = syntax[syntax.length - 1];
    // A row of columns, and a table under its layout comment, are one block that reads as several nodes.
    if (head && (syntax.length === 1 || entry.node.type.name === "latticeColumns" || entry.node.type.name === "table")) {
      place(placed, lines, entry.node, { type: head.type, position: { start: head.position!.start, end: tail!.position!.end }, children: head.children }, line, null);
    }
    // A component reads as its two tags with its body's blocks between them.
    else if (entry.node.type.name === "latticeComponent" && syntax.length === entry.node.childCount + 2) {
      entry.node.forEach((child, _offset, index) => place(placed, lines, child, syntax[index + 1]!, line, entry.node));
    }
    line += entry.source.split("\n").length - 1;
  }
  for (const [node, own] of placed) if (isItem(node)) lines[own.first]!.item = node;
  if (!moved.length || !moved.every((node) => placed.has(node))) return;
  const to = landing(after, placed, copies ?? moved);
  if (!to) return;
  const beside = placed.get(to.sibling)!;
  const prefix = childPrefix(placed, lines, to.container, to.sibling);
  const block = prefix === null ? null : rewritten(lines, placed, moved, to, prefix);
  if (prefix === null || !block) return;
  const from = placed.get(moved[0]!)!.first;
  const end = placed.get(moved[moved.length - 1]!)!.last;
  const at = to.after ? beside.last + 1 : beside.first;
  const container = to.container && placed.get(to.container);
  const loose = !container || lines.slice(container.first, container.last + 1).some((row) => BLANK.test(row.text));
  const pairs = new Map<PmNode, PmNode>();
  if (copies) moved.forEach((node, index) => pairItems(pairs, node, copies[index]!));
  const candidates = copies
    ? inserted(lines, at, block.map((row) => ({ ...row, item: row.item && pairs.get(row.item) })), prefix, loose)
    : spliced(lines, from, end, at, block, prefix, loose);
  for (const candidate of candidates) {
    const output = candidate.map((row) => ({ ...row }));
    renumber(output, before, after);
    yield output.map((row) => row.text).join("\n");
  }
}
