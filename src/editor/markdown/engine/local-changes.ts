/**
 * The writer's own tracked changes (review mode) in the visual engine (spec
 * R-SRC-8). The host works them out from the Markdown; here each is drawn on
 * its words where the words shown are exactly the words changed, and
 * otherwise on the whole block, behind a label whose popover shows the lines
 * before and after. Unlike a collaborator's suggestion, one is never left
 * out: a change nothing marks would be accepted unread.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { rendersMermaid } from "./code-languages";
import type { SourceMap } from "./source-map";

export type LocalChange = {
  /** UTF-16 range of the whole file the new words take; empty where words were only removed. */
  from: number;
  to: number;
  removed: string;
  added: string;
  /** Who made it, as the host names them. */
  author: string;
};

export type LocalReview = {
  /** The file's text before what the editor shows (its front matter). */
  prefix: string;
  /** `textHash` of the file the changes were worked out from. */
  hash: number;
  /** Which working-out of the changes this is; a decision names it. */
  version: number;
  changes: readonly LocalChange[];
  onDecide: (version: number, indices: number[], accept: boolean) => void;
};

/** FNV-1a over UTF-16 units, as the host computes it (`text_hash`). */
export function textHash(text: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index += 1) hash = Math.imul(hash ^ text.charCodeAt(index), 0x01000193);
  return hash >>> 0;
}

export const localId = (version: number, indices: readonly number[]) => `local:${version}:${indices.join(",")}`;

export function parseLocalId(id: string): { version: number; indices: number[] } | null {
  const match = /^local:(\d+):(\d+(?:,\d+)*)$/.exec(id);
  return match ? { version: Number(match[1]), indices: match[2]!.split(",").map(Number) } : null;
}

/** A change drawn on its own words, at document positions; `from === to` for a removal. */
export type WordMark = { index: number; from: number; to: number; removed: string; added: string };

/** Changes drawn on whole blocks, decided together. */
export type BlockMark = {
  /** The changes on those lines, which the popover shows and decides. */
  indices: number[];
  /** Top-level nodes or list items marked, as [from, to]; empty where only the label can stand. */
  nodes: [number, number][];
  /** Where the label stands. */
  at: number;
  kind: "insert" | "delete" | "replace";
};

/** Markdown syntax: removed words holding any of it would read as something else on the page. */
const MARKUP = /[\\`*_~=[\]<>|$#!{}\n]|&\S*;|:[\w+-]+:|^\s*([-+]|\d+[.)])(\s|$)/;

/** A block the page draws as a picture of its source, where marks on the source's words would not be seen. */
const drawnInstead = (node: PmNode) => (node.type.name === "latticeRawBlock" && (node.attrs.kind === "html" || node.attrs.kind === "anchor"))
  || (node.type.name === "codeBlock" && rendersMermaid(node.attrs));

function onWords(doc: PmNode, map: SourceMap, change: LocalChange, offset: number): { from: number; to: number } | null {
  const from = change.from - offset;
  const to = change.to - offset;
  if (from < 0 || change.added.includes("\n") || change.removed.includes("\n")) return null;
  let start: number | null;
  let end: number | null;
  if (to > from) {
    start = map.offsetToPosition(from, "forward");
    end = map.offsetToPosition(to, "backward");
    if (start == null || end == null || end <= start || doc.textBetween(start, end) !== change.added) return null;
    if (map.positionToOffset(start) !== from || map.positionToOffset(end, "before") !== to) return null;
    if (!doc.resolve(start).sameParent(doc.resolve(end))) return null;
  } else {
    start = map.offsetToPosition(from);
    if (start == null || (map.positionToOffset(start) !== from && map.positionToOffset(start, "before") !== from)) return null;
    end = start;
  }
  const $start = doc.resolve(start);
  if (!$start.parent.isTextblock || drawnInstead($start.parent)) return null;
  if (change.removed && !$start.parent.type.spec.code && MARKUP.test(change.removed)) return null;
  return { from: start, to: end };
}

/** The list item holding both offsets, or null. */
function itemAround(doc: PmNode, map: SourceMap, from: number, to: number): { pos: number; node: PmNode } | null {
  const start = map.offsetToPosition(from, "forward");
  const end = to > from ? map.offsetToPosition(to, "backward") : start;
  if (start == null || end == null) return null;
  const $start = doc.resolve(start);
  for (let depth = $start.depth; depth > 0; depth -= 1) {
    const node = $start.node(depth);
    if (node.type.name !== "listItem" && node.type.name !== "taskItem") continue;
    const pos = $start.before(depth);
    return end <= pos + node.nodeSize ? { pos, node } : null;
  }
  return null;
}

/** The whole lines of `text` holding `[from, to]`. */
function linesAround(text: string, from: number, to: number): { from: number; to: number } {
  const start = from === 0 ? 0 : text.lastIndexOf("\n", from - 1) + 1;
  const end = text.indexOf("\n", to > from && text[to - 1] === "\n" ? to - 1 : to);
  return { from: start, to: end < 0 ? text.length : end };
}

/** The lines the changes at `indices` stand on, as they were and as they are; `text` is the whole file. */
export function beforeAndAfter(text: string, changes: readonly LocalChange[], indices: readonly number[]): { before: string; after: string } {
  const members = indices.map((index) => changes[index]!);
  const range = linesAround(text, Math.min(...members.map((change) => change.from)), Math.max(...members.map((change) => change.to)));
  const from = Math.min(range.from, ...members.map((change) => change.from));
  const to = Math.max(range.to, ...members.map((change) => change.to));
  let before = "";
  let at = from;
  for (const change of members) {
    before += text.slice(at, change.from) + change.removed;
    at = change.to;
  }
  return { before: before + text.slice(at, to), after: text.slice(from, to) };
}

/**
 * Where every change is drawn. `changes` are in the file's order and do not
 * overlap; `text` is the file they were worked out from, `map` the source map
 * of what follows its first `offset` units.
 */
export function placeLocalChanges(
  doc: PmNode, map: SourceMap, text: string, offset: number, changes: readonly LocalChange[],
): { words: WordMark[]; blocks: BlockMark[] } {
  const words: WordMark[] = [];
  const unplaced: number[] = [];
  changes.forEach((change, index) => {
    const at = onWords(doc, map, change, offset);
    if (at) words.push({ index, ...at, removed: change.removed, added: change.added });
    else unplaced.push(index);
  });

  // Changes on the same lines share one label.
  const groups: { from: number; to: number; unplaced: number[] }[] = [];
  for (const index of unplaced) {
    const change = changes[index]!;
    const lines = linesAround(text, change.from, change.to);
    const last = groups.at(-1);
    if (last && lines.from <= last.to) {
      last.to = Math.max(last.to, lines.to);
      last.unplaced.push(index);
    } else groups.push({ ...lines, unplaced: [index] });
  }

  const labels = map.labels();
  const blocks = groups.map((group): BlockMark => {
    const indices = changes.flatMap((change, index) => (
      group.unplaced.includes(index) || (change.from <= group.to && change.to >= group.from) ? [index] : []
    ));
    const nodes = new Map<number, number>();
    let at: number | null = null;
    for (const index of group.unplaced) {
      const change = changes[index]!;
      // The blank space at either end of new words belongs to no block: a list
      // item added with its line break is that item's change, not the list's.
      const words = change.added.trim();
      const lead = words ? change.added.indexOf(words) : 0;
      const from = change.from + lead - offset;
      const to = words ? from + words.length : change.to - offset;
      // Front matter, which the editor never shows: its label heads the document.
      if (from < 0) at = 0;
      if (to < 0 || (from < 0 && to === 0)) continue;
      const touched = labels.filter((label) => label.from <= to && label.to >= Math.max(0, from));
      const item = touched.length === 1 ? itemAround(doc, map, from, to) : null;
      if (item) {
        nodes.set(item.pos, item.pos + item.node.nodeSize);
        at ??= item.pos + 1;
        continue;
      }
      // Between blocks, or past the last: the one that follows, else the one before.
      const shown = touched.length ? touched : [labels.find((label) => label.from >= from) ?? labels.at(-1)];
      for (const label of shown) {
        const node = label && doc.nodeAt(label.pos);
        if (!node) continue;
        nodes.set(label.pos, label.pos + node.nodeSize);
        at ??= label.pos;
      }
    }
    const members = indices.map((index) => changes[index]!);
    const kind = members.every((change) => !change.removed) ? "insert" : members.every((change) => !change.added) ? "delete" : "replace";
    return { indices, nodes: [...nodes], at: at ?? 0, kind };
  });
  return { words, blocks };
}
