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

function openCount(node: PmNode): number {
  if (node.type.name === "latticeRawBlock") return runsOn(node) ? 1 : 0;
  return node.isTextblock ? 0 : node.children.reduce((count, child) => count + openCount(child), 0);
}

function sink(node: PmNode): PmNode {
  if (node.isTextblock || node.isLeaf) return node;
  const children = node.children.map(sink);
  // Columns stand side by side: their order is not what hides one.
  const ordered = node.type.name === "latticeColumns"
    ? children
    : [...children.filter((child) => !leavesOpen(child)), ...children.filter(leavesOpen)];
  return ordered.every((child, index) => child === node.child(index)) ? node : node.copy(Fragment.fromArray(ordered));
}

/**
 * `doc` in the order it can be written. Only blocks the file already left open
 * move: one newly opened, by editing source, means what it says.
 */
export function openBlocksLast(doc: PmNode, saved: readonly PmNode[]): PmNode {
  const before = saved.reduce((count, node) => count + openCount(node), 0);
  return before > 0 && openCount(doc) <= before ? sink(doc) : doc;
}
