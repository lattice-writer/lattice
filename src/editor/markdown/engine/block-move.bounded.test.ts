import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState, NodeSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { moveRun, BLOCK_MOVE, runAt, sameListKind, type Drop } from "./block-move";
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
  "---",
  "title: rho",
  "---",
  "",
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
  "",
  "> sigma alone",
  "",
  "> - tau only",
  "",
  "- lambda one",
  "",
  "mu between",
  "",
  "- nu two",
  "",
  "omicron middle",
  "",
  "- [ ] pi boxed",
  "",
  "chi middle",
  "",
  "- upsilon",
  "",
  "1. psi",
  "",
  "- omega",
  "",
  "phi middle",
  "",
  "- beth",
  "",
  "gimel between",
  "",
  "* daleth",
  "",
].join("\n");

const WORDS = ["Title", "Intro", "alpha", "beta", "gamma", "gammamore", "quoted", "second", "Name", "delta", "frameone", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "sigma", "tau", "lambda", "mu", "nu", "omicron", "pi", "chi", "upsilon", "psi", "omega", "phi", "beth", "gimel", "daleth"];

const PATTERNS = WORDS.map((word) => new RegExp(`(^|[^A-Za-z])${word}(?![A-Za-z])`));
const wordsIn = (text: string) => WORDS.filter((_word, index) => PATTERNS[index]!.test(text));
/** A line without its place: quote markers, indentation and a list marker. */
const content = (line: string) => line.replace(/^[\s>]*(?:(?:\d+[.)]|[-*+])\s+)?/, "");
const numbered = (line: string) => line.replace(/^([\s>]*)\d+([.)])/, "$1#$2");
const isBlank = (line: string) => /^[\s>]*$/.test(line);
const written = (text: string) => text.split(/\r?\n/).filter((line) => !isBlank(line));
/** The blank lines under each written line. */
const gaps = (text: string) => {
  const under: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!isBlank(line)) under.push("");
    else if (under.length) under[under.length - 1] += `${line}\n`;
  }
  return under;
};

const open = (source: string) => {
  const opened = openMarkdown(source, engineSchema());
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
  const list = isItem(node) ? doc.resolve(position).parent : isList(node) ? node : null;
  const lists = !!list;
  const end = position + node.nodeSize;
  const found: Drop[] = [];
  const walk = (parent: PmNode, start: number) => {
    let at = start;
    for (let index = 0; index <= parent.childCount; index += 1) {
      const before = index > 0 ? parent.child(index - 1) : null;
      const after = index < parent.childCount ? parent.child(index) : null;
      const beside = !!list && [before, after].some((other) => other && isList(other) && sameListKind(other, list));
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

type Segment = { from: number; to: number; at: number };

/** The segment of `before`'s lines that, lifted out and set down elsewhere, gives `after`'s; null when no one segment does. */
function movedSegment(before: string[], after: string[], words: string[], holds: (segment: Segment) => boolean): Segment | null {
  if (before.length !== after.length) return null;
  // Worked out once per line: this search runs for every case, and the whole check has to fit one test's time limit.
  const perLine = before.map(wordsIn);
  const [wasNumbered, isNumbered, wasContent, isContent] = [before.map(numbered), after.map(numbered), before.map(content), after.map(content)];
  const wanted = words.join();
  for (let from = 0; from < before.length; from += 1) {
    const found = new Set<string>();
    for (let to = from + 1; to <= before.length; to += 1) {
      for (const word of perLine[to - 1]!) found.add(word);
      if (WORDS.filter((word) => found.has(word)).join() !== wanted) continue;
      const size = to - from;
      for (let at = 0; at + size <= after.length; at += 1) {
        const moved = () => wasContent.slice(from, to).every((line, index) => isContent[at + index] === line);
        // The lines outside the segment, in order, on both sides.
        const unmoved = () => wasNumbered.every((line, index) => {
          if (index >= from && index < to) return true;
          const rest = index < from ? index : index - size;
          return isNumbered[rest < at ? rest : rest + size] === line;
        });
        if (moved() && unmoved() && holds({ from, to, at })) return { from, to, at };
      }
    }
  }
  return null;
}

/** Whether the blank lines between two written lines away from the move's ends are no longer the authored ones. */
function changedGap(source: string, result: string, { from, to, at }: { from: number; to: number; at: number }): boolean {
  const order = written(source).map((_line, index) => index);
  const segment = order.splice(from, to - from);
  order.splice(at, 0, ...segment);
  const before = gaps(source);
  const after = gaps(result);
  const inside = (line: number) => line >= from && line < to;
  return order.some((line, index) => {
    if (order[index + 1] !== line + 1 || inside(line) !== inside(line + 1)) return false;
    // Inside the moved block the blank lines take the prefix of where they land.
    return inside(line) ? after[index]!.split("\n").length !== before[line]!.split("\n").length : after[index] !== before[line];
  });
}

describe.each([["LF", SOURCE], ["CRLF", SOURCE.replace(/\n/g, "\r\n")]])("moving a block leaves every other byte as written (%s)", (ending, source) => {
  const { doc, baseline } = open(source);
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
        if (ending === "CRLF" && /(?<!\r)\n/.test(result.text)) failures.push(`${name}: a line ending changed`);
        if (!result.text.startsWith(source.slice(0, source.indexOf("# Title")))) failures.push(`${name}: frontmatter changed`);
        const words = wordsIn(moved.map((node) => JSON.stringify(node.toJSON())).join("\n"));
        const counts = WORDS.filter((word) => wordsIn(result.text).includes(word) && result.text.split(word).length !== source.split(word).length);
        if (counts.length || wordsIn(result.text).length !== WORDS.length) failures.push(`${name}: blocks lost or repeated ${counts}\n${result.text}`);
        const unchanged = written(source).map(numbered).join("\n") === written(result.text).map(numbered).join("\n");
        const kept = (segment: Segment) => !changedGap(source, result.text, segment);
        if (!movedSegment(written(source), written(result.text), words, kept) && !(unchanged && kept({ from: 0, to: 0, at: 0 }))) {
          failures.push(`${name}: other lines, or blank lines away from the move, changed\n${result.text}`);
        }
      }
    }
    expect(failures.slice(0, 8)).toEqual([]);
    expect(failures).toHaveLength(0);
    expect(cases).toBeGreaterThan(900);
    // Over 900 moves in one case, and the shared CI runner is several times slower than a developer's machine.
  }, 60_000);

  // LATT-967's brief: "往上拖一块时，它越过的表格会被重写，手工对齐的空格丢失". The keyboard move remembers no move,
  // so this is the serializer's own matching of blocks to their source.
  it("keeps a crossed table's padding when a block moves up past it by keyboard", () => {
    const image = movable(doc).find((pos) => doc.nodeAt(pos)!.firstChild?.type.name === "image")!;
    let next = EditorState.create({ doc, selection: NodeSelection.create(doc, image) });
    for (let step = 0; step < 2; step += 1) moveBlockUp(next, (transaction) => { next = next.apply(transaction); });
    expect(serializeMarkdown(next.doc, baseline).text.replace(/\r\n/g, "\n")).toContain("\n| Name   |   Score |\n|:-------|--------:|\n| delta  |       1 |\n");
  });
});
