/**
 * Whether words written at an offset of the file read back at the caret. At the
 * edge of markup the source map only says where neighbouring characters are,
 * not which side of the markup new words belong on, so the caret's block is
 * read again with a letter there.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { readFragment } from "./markdown-document";
import type { SourceMap } from "./source-map";

/** A private-use letter: it flanks markup as a letter does, and no text holds it. */
const PROBE = "\uE000";
/** A block is read once per offset tried. */
const TRIES = 400;

export const source = (map: SourceMap) => map.text.replace(/^\uFEFF/, "");

export function offsetAt(map: SourceMap, pos: number): number | null {
  const at = map.positionToRowColumn(pos);
  if (!at) return null;
  const text = source(map);
  let start = 0;
  for (let row = 0; row < at[0]; row += 1) start = text.indexOf("\n", start) + 1;
  return start + at[1];
}

/**
 * What a block shows, as one entry per character, atom and block edge. Marks and
 * attributes are left out, and so is what Markdown cannot hold: spaces and
 * breaks ending a line, and empty paragraphs.
 */
function outline(nodes: readonly PmNode[]): string {
  const out: string[] = [];
  const visit = (node: PmNode) => {
    if (node.isText) out.push(...node.text!);
    else if (node.isLeaf) out.push(`@${node.type.name}`);
    else {
      const open = `<${node.type.name}`;
      out.push(open);
      node.forEach(visit);
      while (out.at(-1) === " " || out.at(-1) === "@hardBreak") out.pop();
      if (out.at(-1) === "<paragraph") out.pop();
      else out.push(">");
    }
  };
  nodes.forEach(visit);
  return out.join("\u0000");
}

const formats = (node: PmNode | null | undefined) => (node?.marks ?? []).map((mark) => mark.type.name).filter((name) => name !== "latticeSource");
const bare = (node: PmNode | null) => !node || (node.isText && !formats(node).length);

/**
 * The offset, nearest `guess`, where a word reads at `head` and takes no format
 * the text before it lacks, with what has to precede the word there. `guess`
 * where no offset can be told; null without one.
 */
export function wordsAt(doc: PmNode, map: SourceMap, head: number, guess: number | null): { at: number; lead: string; guard?: boolean } | null {
  const plain = guess == null ? null : { at: guess, lead: "" };
  const $head = doc.resolve(head);
  if (!$head.parent.isTextblock || !$head.parent.content.size) return plain;
  const { nodeBefore, nodeAfter } = $head;
  // Inside text, or between runs without formats, the map is exact. This runs on every caret move.
  if (plain && ($head.textOffset > 0 || (nodeBefore && bare(nodeBefore) && bare(nodeAfter)))) return plain;
  const child = $head.index(0);
  const range = map.blockRange(child);
  if (!range) return plain;
  const bom = map.text.length - source(map).length;
  const from = range.from - bom;
  const block = map.text.slice(range.from, range.to);
  const read = (text: string) => readFragment(text.replace(/\r\n/g, "\n"), doc.type.schema, map.baseline, child === 0);
  // A block that leans on more of the file than its definitions reads differently alone.
  const alone = read(block);
  if (!alone || outline(alone) !== outline([doc.child(child)])) return plain;
  // What typing here would take: at a block's start, the format of the word after.
  const allowed = $head.marks().map((mark) => mark.type.name);
  const holds = (at: number, lead: string) => {
    const want = outline([new Transform(doc).insert(head, doc.type.schema.text(lead + PROBE)).doc.child(child)]);
    const nodes = read(block.slice(0, at - from) + lead + PROBE + block.slice(at - from));
    if (!nodes || outline(nodes) !== want) return false;
    let gained = false;
    const visit = (node: PmNode) => {
      if (node.isText && node.text!.includes(PROBE)) gained = formats(node).some((name) => !allowed.includes(name));
      return true;
    };
    for (const node of nodes) {
      visit(node);
      node.descendants(visit);
    }
    return !gained;
  };
  // At a line's end the point stays past its closing syntax, with a space where a letter would undo that.
  if (!nodeAfter && guess != null) {
    for (const lead of ["", " "]) if (holds(guess, lead)) return { at: guess, lead, guard: lead !== "" };
  }
  // Only between the nearest characters the map places: an atom just inserted has no place of its own.
  const near = (step: 1 | -1) => {
    for (let pos = head + step; pos > $head.before(1) && pos < $head.after(1); pos += step) {
      const offset = doc.resolve(pos).parent.isTextblock ? offsetAt(map, pos) : null;
      if (offset != null) return offset;
    }
    return null;
  };
  const low = Math.min(near(-1) ?? from, guess ?? Infinity);
  const high = Math.max(near(1) ?? from + block.length, guess ?? 0);
  const start = guess ?? low;
  let tries = 0;
  for (let step = 0; step <= high - low && tries < TRIES; step += 1) {
    for (const at of step ? [start - step, start + step] : [start]) {
      if (at < low || at > high) continue;
      tries += 1;
      if (holds(at, "")) return { at, lead: "" };
    }
  }
  return plain;
}
