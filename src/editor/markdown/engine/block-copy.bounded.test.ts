import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState, type Transaction } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { content, drops, gaps, movable, numbered, open, SOURCE, wordsIn, written } from "./block-bounded-cases";
import { duplicateRun } from "./block-copy";
import { BLOCK_COPY, moveRun, runAt, type Copied } from "./block-move";
import { selectBlocks } from "./block-selection";
import { serializeMarkdown } from "./markdown-document";
import { rememberMove } from "./source-move";

// Rule, from LATT-969's brief ("复制出来的 HTML 和表格源码与原来一字不差") and its spec (⌘D and an ⌥-drag copy a
// block): a copy adds the original's own lines once more and changes no other line, nor any blank line away from it. In
// its new place a line may only take that place's quote markers, indentation, list marker and number.
//
// Bounded check: every block and list item of the document in block-bounded-cases.ts duplicated, and copied to every
// place a drag may drop it; every two neighbouring top-level blocks duplicated together.

const sourceLines = written(SOURCE);
const sourceGaps = gaps(SOURCE);

/** Why `result` is not the source with the lines holding `words` in it once more; null when it is. */
function breaksRule(result: string, words: string[]): string | null {
  const lines = written(result);
  const size = lines.length - sourceLines.length;
  if (size <= 0) return "no lines added";
  // The original's lines: the shortest run of the source that holds exactly its words and is as long as the addition.
  const originals = sourceLines.map((_line, from) => from).filter((from) => wordsIn(sourceLines.slice(from, from + size).join("\n")).join() === words.join());
  if (!originals.length) return `${size} lines added, which is not the block`;
  const under = gaps(result);
  for (let at = 0; at + size <= lines.length; at += 1) {
    const added = lines.slice(at, at + size).map(content);
    if (!originals.some((from) => added.every((line, index) => line === content(sourceLines[from + index]!)))) continue;
    const rest = [...lines.slice(0, at), ...lines.slice(at + size)];
    if (!rest.every((line, index) => numbered(line) === numbered(sourceLines[index]!))) continue;
    // A blank line may change only where the copy meets its neighbours.
    const kept = under.every((gap, index) => {
      if (index >= at - 1 && index < at + size) return true;
      const was = index < at ? index : index - size;
      return was === sourceLines.length - 1 || gap === sourceGaps[was];
    });
    if (kept) return null;
  }
  return "the added lines are not the block's, or other lines or blank lines changed";
}

describe.each([["LF", "\n"], ["CRLF", "\r\n"]])("copying a block adds its own lines and changes nothing else (%s)", (_name, ending) => {
  const { doc, baseline } = open(SOURCE.replace(/\n/g, ending));
  const state = EditorState.create({ doc });

  const check = (transaction: Transaction, name: string, failures: string[]) => {
    const { originals, copies } = transaction.getMeta(BLOCK_COPY) as Copied;
    rememberMove(transaction.doc, doc, originals, copies);
    const result = serializeMarkdown(transaction.doc, baseline);
    if (!result.verified) failures.push(`${name}: not verified`);
    if (ending === "\r\n" && /(?<!\r)\n/.test(result.text)) failures.push(`${name}: a line ending changed`);
    const broken = breaksRule(result.text, wordsIn(originals.map((node: PmNode) => JSON.stringify(node.toJSON())).join("\n")));
    if (broken) failures.push(`${name}: ${broken}\n${result.text}`);
  };
  const called = (position: number) => `${doc.nodeAt(position)!.type.name} ${doc.nodeAt(position)!.textContent.slice(0, 20)}`;

  it("duplicates every block and item", () => {
    const failures: string[] = [];
    let cases = 0;
    for (const position of movable(doc)) {
      const transaction = duplicateRun(state, runAt(state, position));
      if (!transaction) continue;
      cases += 1;
      check(transaction, called(position), failures);
    }
    expect(failures.slice(0, 8)).toEqual([]);
    expect(cases).toBeGreaterThan(30);
  });

  it("duplicates every two neighbouring blocks selected together", () => {
    const failures: string[] = [];
    let cases = 0;
    let at = 0;
    for (let index = 0; index + 1 < doc.childCount; index += 1) {
      const end = at + doc.child(index).nodeSize + doc.child(index + 1).nodeSize;
      const selection = selectBlocks(doc, at, end);
      const transaction = selection && duplicateRun(state, runAt(EditorState.create({ doc, selection }), at));
      if (transaction) {
        cases += 1;
        check(transaction, `blocks ${index} and ${index + 1}`, failures);
      }
      at += doc.child(index).nodeSize;
    }
    expect(failures.slice(0, 8)).toEqual([]);
    expect(cases).toBeGreaterThan(20);
  });

  it("copies every block and item to every place", () => {
    const failures: string[] = [];
    let cases = 0;
    for (const position of movable(doc)) {
      for (const drop of drops(doc, position)) {
        const transaction = moveRun(state, runAt(state, position), drop, true);
        if (!transaction) continue;
        cases += 1;
        check(transaction, `${called(position)} -> ${JSON.stringify(drop)}`, failures);
      }
    }
    expect(failures.slice(0, 8)).toEqual([]);
    expect(failures).toHaveLength(0);
    expect(cases).toBeGreaterThan(900);
    // Over 900 copies in one case, and the shared CI runner is several times slower than a developer's machine.
  }, 60_000);
});

// LATT-1243: copying a selection that holds an indented list shown as source leaves a hand-aligned table as written.
const TABLE = "| Name   |   Score |\n|:-------|--------:|\n| delta  |       1 |";

describe.each([" ", "  ", "   "].flatMap((lead) => ["-", "1."].map((marker) => [lead.length, marker] as const)))(
  "duplicating a table with a source list indented %i, marker %s", (indent, marker) => {
    const lead = " ".repeat(indent);
    const list = `${lead}${marker} Title\n${lead}${" ".repeat(marker.length + 1)}---\n${lead}${marker} b`;

    it.each([["the table first", [TABLE, list]], ["the list first", [list, TABLE]]])("repeats both as written, %s", (_name, blocks) => {
      const { doc, baseline } = open(`${blocks.join("\n\n")}\n`);
      const selection = selectBlocks(doc, 0, doc.content.size)!;
      const state = EditorState.create({ doc, selection });
      const transaction = duplicateRun(state, runAt(state, 0))!;
      const { originals, copies } = transaction.getMeta(BLOCK_COPY) as Copied;
      rememberMove(transaction.doc, doc, originals, copies);
      expect(serializeMarkdown(transaction.doc, baseline).text).toBe(`${[...blocks, ...blocks].join("\n\n")}\n`);
    });
  },
);
