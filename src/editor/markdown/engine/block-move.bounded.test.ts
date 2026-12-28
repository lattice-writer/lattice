import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState, NodeSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { moveRun, BLOCK_MOVE, runAt, type Drop } from "./block-move";
import { moveBlockUp } from "./block-moves";
import { engineSchema } from "./engine-schema";
import { isItem, isList } from "./list-fold-model";
import { dropOptions, listRows, rootListPositions } from "./list-relocate";
import { openMarkdown, serializeMarkdown } from "./markdown-document";
import { rememberMove } from "./source-move";

// Rules, from LATT-967's brief ("任何情况下成立的规则"): after a move every block is in the file exactly once; except the
// moved block and the blank lines around it, no byte changes. A moved ordered item takes the number of its new place.
//
// Bounded check: the document below, one block of each kind the editor draws with its source hand-aligned the way a
// writer leaves it, and every block and list item in it moved to every place a drag may drop it. Each block carries a
// word of its own, so where it went and how often it occurs are read off the file alone.

const SOURCE = [
  "# Title here",
  "",
  "Intro paragraph with a [link](https://example.com).",
  "",
  "- alpha item",
  "  - beta nested",
  "- gamma item",
  "",
  "  gammamore continuation",
  "",
  "> quoted first",
  ">",
  "> second quoted",
  "",
  "| Name   |   Score |",
  "|:-------|--------:|",
  "| delta  |       1 |",
  "",
  '<iframe src="https://example.com/frameone"   width="600"></iframe>',
  "",
  "![epsilon](a.png)",
  "",
  "1. zeta one",
  "2. eta two",
  "",
  "- [ ] theta task",
  "",
  "```python",
  "iota = 1",
  "```",
  "",
  "Last   kappa paragraph.",
  "",
].join("\n");

const WORDS = ["Title", "Intro", "alpha", "beta", "gamma", "gammamore", "quoted", "second", "Name", "delta", "frameone", "epsilon", "zeta", "eta", "theta", "iota", "kappa"];

const wordsIn = (text: string) => WORDS.filter((word) => new RegExp(`(^|[^A-Za-z])${word}(?![A-Za-z])`).test(text));
/** A line without its place: quote markers, indentation and a list marker. */
const content = (line: string) => line.replace(/^[\s>]*(?:(?:\d+[.)]|[-*+])\s+)?/, "");
const numbered = (line: string) => line.replace(/^([\s>]*)\d+([.)])/, "$1#$2");
const written = (text: string) => text.split("\n").filter((line) => !/^[\s>]*$/.test(line));

const OPEN = () => {
  const opened = openMarkdown(SOURCE, engineSchema());
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
};

/** Every block and item a drag can pick up. */
function movable(doc: PmNode): number[] {
  const found: number[] = [];
  doc.descendants((node, pos, parent, index) => {
    if (isItem(node)) found.push(pos);
    else if (node.isBlock && parent && (parent.type.name === "doc" || parent.type.name === "blockquote" || (isItem(parent) && index > 0))) found.push(pos);
    return node.isBlock && !node.isTextblock && node.type.name !== "table";
  });
  return found;
}

/** Every place a drag may drop it, as drop-slots.ts offers them, without their places on screen. */
function drops(doc: PmNode, position: number): Drop[] {
  const node = doc.nodeAt(position)!;
  const lists = isItem(node) || isList(node);
  const end = position + node.nodeSize;
  const found: Drop[] = [];
  const walk = (parent: PmNode, start: number) => {
    let at = start;
    for (let index = 0; index <= parent.childCount; index += 1) {
      const before = index > 0 ? parent.child(index - 1) : null;
      const after = index < parent.childCount ? parent.child(index) : null;
      const beside = lists && ((before && isList(before)) || (after && isList(after)));
      if ((!isItem(parent) || (index > 0 && !lists)) && !beside && !(at > position && at < end)) found.push({ kind: "gap", pos: at });
      if (after && !isList(parent) && !after.isTextblock && after.type.name !== "table" && !(at >= position && at < end)) walk(after, at + 1);
      if (after && isList(parent) && !(at >= position && at < end)) walk(after, at + 1);
      at += after?.nodeSize ?? 0;
    }
  };
  walk(doc, 0);
  if (lists) {
    for (const root of rootListPositions(doc)) {
      for (const boundary of dropOptions(listRows(doc, root), { from: position, to: end })) found.push(...boundary.levels.map((level) => level.destination));
    }
  }
  return found;
}

/** The segment of `before`'s lines that, lifted out and set down elsewhere, gives `after`'s; null when no one segment does. */
function movedSegment(before: string[], after: string[], words: string[]): { from: number; to: number; at: number } | null {
  for (let from = 0; from < before.length; from += 1) {
    for (let to = from + 1; to <= before.length; to += 1) {
      const rest = [...before.slice(0, from), ...before.slice(to)];
      const segment = before.slice(from, to);
      if (wordsIn(segment.join("\n")).join() !== words.join()) continue;
      for (let at = 0; at <= rest.length; at += 1) {
        const unmoved = [...after.slice(0, at), ...after.slice(at + segment.length)];
        const moved = after.slice(at, at + segment.length);
        if (unmoved.map(numbered).join("\n") === rest.map(numbered).join("\n") && moved.map(content).join("\n") === segment.map(content).join("\n")) return { from, to, at };
      }
    }
  }
  return null;
}

describe("moving a block leaves every other byte as written", () => {
  const { doc, baseline } = OPEN();
  const state = EditorState.create({ doc });

  it("moves every block and item to every place, each block once and no other line changed", () => {
    const failures: string[] = [];
    let cases = 0;
    for (const position of movable(doc)) {
      for (const drop of drops(doc, position)) {
        const transaction = moveRun(state, runAt(state, position), drop);
        if (!transaction) continue;
        cases += 1;
        const moved = transaction.getMeta(BLOCK_MOVE) as PmNode[];
        rememberMove(transaction.doc, doc, moved);
        const result = serializeMarkdown(transaction.doc, baseline);
        const name = `${doc.nodeAt(position)!.type.name} ${doc.nodeAt(position)!.textContent.slice(0, 20)} -> ${JSON.stringify(drop)}`;
        if (!result.verified) failures.push(`${name}: not verified`);
        const words = wordsIn(moved.map((node) => JSON.stringify(node.toJSON())).join("\n"));
        const counts = WORDS.filter((word) => wordsIn(result.text).includes(word) && result.text.split(word).length !== SOURCE.split(word).length);
        if (counts.length || wordsIn(result.text).length !== WORDS.length) failures.push(`${name}: blocks lost or repeated ${counts}\n${result.text}`);
        const before = written(SOURCE);
        const after = written(result.text);
        const unchanged = before.map(numbered).join("\n") === after.map(numbered).join("\n");
        if (!unchanged && !movedSegment(before, after, words)) failures.push(`${name}: other lines changed\n${result.text}`);
      }
    }
    expect(failures.slice(0, 8)).toEqual([]);
    expect(failures).toHaveLength(0);
    expect(cases).toBeGreaterThan(400);
  });

  // LATT-967's brief: "往上拖一块时，它越过的表格会被重写，手工对齐的空格丢失". The keyboard move remembers no move,
  // so this is the serializer's own matching of blocks to their source.
  it("keeps a crossed table's padding when a block moves up past it by keyboard", () => {
    const image = movable(doc).find((pos) => doc.nodeAt(pos)!.firstChild?.type.name === "image")!;
    let next = EditorState.create({ doc, selection: NodeSelection.create(doc, image) });
    for (let step = 0; step < 2; step += 1) moveBlockUp(next, (transaction) => { next = next.apply(transaction); });
    expect(serializeMarkdown(next.doc, baseline).text).toContain("\n| Name   |   Score |\n|:-------|--------:|\n| delta  |       1 |\n");
  });
});
