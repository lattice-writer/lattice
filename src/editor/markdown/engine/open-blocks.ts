/**
 * HTML such as `<!--` or `<pre>` that is never closed runs to the end of what
 * holds it, so anything written after it there reads back as part of it. Where
 * a file already has such a block, what the editor shows below it is written
 * above it: the block's own bytes stay, and it stays last.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { parseMarkdownTree } from "./markdown-syntax";

/** The openers of the HTML blocks that a blank line does not end (CommonMark's first five kinds). */
const OPENER = /<(?:[!?]|(?:pre|script|style|textarea)\b)/i;

const runsOnCache = new WeakMap<PmNode, boolean>();

/** Whether a paragraph written a blank line below this source block would be part of it. */
function runsOn(block: PmNode): boolean {
  let result = runsOnCache.get(block);
  if (result === undefined) {
    const text = block.textContent.replace(/\n+$/, "");
    const last = OPENER.test(text) ? parseMarkdownTree(`${text}\n\nx`).children.at(-1) : undefined;
    result = last != null && (last.position?.start.offset ?? 0) < text.length;
    runsOnCache.set(block, result);
  }
  return result;
}

/** A quote, list item or footnote ends the block with itself; a component's or column's closing tag does not. */
function leavesOpen(node: PmNode): boolean {
  if (node.type.name === "latticeRawBlock") return runsOn(node);
  if (!/^lattice(?:Component|Columns?)$/.test(node.type.name) || node.attrs.legacy) return false;
  return node.children.some(leavesOpen);
}

const openCounts = new WeakMap<PmNode, number>();

export function openCount(node: PmNode): number {
  if (node.type.name === "latticeRawBlock") return runsOn(node) ? 1 : 0;
  if (node.isTextblock) return 0;
  let count = openCounts.get(node);
  if (count === undefined) {
    count = node.children.reduce((sum, child) => sum + openCount(child), 0);
    openCounts.set(node, count);
  }
  return count;
}

/** `node`'s children in the order they are written. */
function writtenChildren(node: PmNode): readonly PmNode[] {
  // Columns stand side by side: their order is not what hides one.
  return node.type.name === "latticeColumns"
    ? node.children
    : [...node.children.filter((child) => !leavesOpen(child)), ...node.children.filter(leavesOpen)];
}

function sink(node: PmNode): PmNode {
  if (node.isTextblock || node.isLeaf || !openCount(node)) return node;
  const children = writtenChildren(node).map(sink);
  return children.every((child, index) => child === node.child(index)) ? node : node.copy(Fragment.fromArray(children));
}

/** Content that stands at `shown` in the editor and at `written` in the order it is written. */
type Span = { shown: number; written: number; size: number };

function spans(node: PmNode, shown: number, written: number, into: Span[]): Span[] {
  const at = new Map<PmNode, number>();
  node.forEach((child, offset) => at.set(child, shown + offset));
  for (const child of writtenChildren(node)) {
    const from = at.get(child)!;
    if (child.isTextblock || child.isLeaf || !openCount(child)) into.push({ shown: from, written, size: child.nodeSize });
    else spans(child, from + 1, written + 1, into);
    written += child.nodeSize;
  }
  return into;
}

/** One block as it is written, and positions relative to the block moved between that and the editor's order. */
export type WrittenBlock = { node: PmNode; toWritten: (pos: number) => number; toShown: (pos: number) => number };

const writtenBlocks = new WeakMap<PmNode, WrittenBlock>();
const same = (pos: number) => pos;

export function writtenBlock(node: PmNode): WrittenBlock {
  let block = writtenBlocks.get(node);
  if (!block) {
    const sunk = sink(node);
    const moved = sunk === node ? [] : spans(node, 1, 1, []).filter((span) => span.shown !== span.written);
    const move = (from: "shown" | "written", to: "shown" | "written") => (pos: number) => {
      const span = moved.find((candidate) => pos >= candidate[from] && pos < candidate[from] + candidate.size);
      return span ? pos - span[from] + span[to] : pos;
    };
    block = moved.length ? { node: sunk, toWritten: move("shown", "written"), toShown: move("written", "shown") } : { node: sunk, toWritten: same, toShown: same };
    writtenBlocks.set(node, block);
  }
  return block;
}

/**
 * `doc` in the order it can be written. Only blocks the file already left open
 * move: one newly opened, by editing source, means what it says.
 */
export function openBlocksLast(doc: PmNode, saved: readonly PmNode[]): PmNode {
  const before = saved.reduce((count, node) => count + openCount(node), 0);
  return before > 0 && openCount(doc) <= before ? sink(doc) : doc;
}
