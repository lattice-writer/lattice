import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState, NodeSelection } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { content, drops, gaps, movable, numbered, open, SOURCE, WORDS, wordsIn, written } from "./block-bounded-cases";
import { moveRun, BLOCK_MOVE, runAt } from "./block-move";
import { moveBlockUp } from "./block-moves";
import { serializeMarkdown } from "./markdown-document";
import { rememberMove } from "./source-move";

// Rules, from LATT-967's brief ("任何情况下成立的规则"): after a move every block is in the file exactly once; except the
// moved block and the blank lines around it, no byte changes. A moved ordered item takes the number of its new place.
//
// Bounded check: every block and list item of the document in block-bounded-cases.ts moved to every place a drag may
// drop it.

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
