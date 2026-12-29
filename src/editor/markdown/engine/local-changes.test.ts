/**
 * The writer's tracked changes in the visual engine (spec R-SRC-8): the rule
 * is that no change waiting for review goes undrawn.
 */
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { markdownFrontmatterEnd } from "../../../app-utils";
import { formatDocuments } from "./corpus-test-utils";
import { engineSchema } from "./engine-schema";
import { beforeAndAfter, localId, parseLocalId, placeLocalChanges, textHash, type LocalChange } from "./local-changes";
import { openMarkdown } from "./markdown-document";
import { SourceMap } from "./source-map";
import { buildLocalOverlays } from "./source-overlays";

const schema = engineSchema();

/** Each kind of thing the ask names as hard to mark, and the places a page hides or redraws its source. */
const WRITER_NOTES = `---
title: Field notes
---
# 实验记录

The **first** run took *twice* as long as [planned](https://example.org), with $E = mc^2$ inline.

- gather the samples
- [ ] label every tube
  - keep a spare
1. spin
2. read

$$
\\int_0^1 x\\,dx
$$

<img src="figure.png" width="300" alt="the rig">

| run | minutes |
| --- | ------- |
| 1   | 42      |

<table><tr>
<td valign="top" width="50%">

Left column words.

</td>
<td valign="top" width="50%">

- right column item

</td>
</tr></table>

\`\`\`mermaid
graph TD; A-->B;
\`\`\`

<!-- a note to self -->

<details><summary>More</summary>

Hidden until opened.

</details>

[planned]: https://example.org
`;

type Opened = { text: string; offset: number; map: SourceMap };

function open(text: string): Opened | null {
  const offset = markdownFrontmatterEnd(text);
  const body = text.slice(offset);
  const opened = openMarkdown(body, schema, {});
  if ("unavailable" in opened) return null;
  return { text, offset, map: new SourceMap(opened.doc, opened.baseline, body) };
}

const documents = [WRITER_NOTES, ...formatDocuments.map(([, text]) => text)]
  .filter((text) => !text.includes("\r"))
  .map(open)
  .filter((opened): opened is Opened => opened !== null);

/** What a writer or an agent may have taken out, from a space to whole blocks. */
const REMOVED = ["", "old", "旧词", " ", "**", "_", "\n- an item", "$y$", ' width="120"', "# ", "\n\nA paragraph.\n\n", "|"];

/**
 * Changes as the host sends them: in the file's order, never touching, each
 * with words removed, added or both. Picks are fractions of the file, so they
 * shrink towards its start.
 */
function changesOf(text: string, picks: readonly { at: number; length: number; removed: string }[]): LocalChange[] {
  const changes: LocalChange[] = [];
  for (const pick of [...picks].sort((a, b) => a.at - b.at)) {
    const from = Math.max(Math.floor(pick.at * text.length), (changes.at(-1)?.to ?? -1) + 1);
    const to = Math.min(from + pick.length, text.length);
    if (from > text.length || (to <= from && !pick.removed)) continue;
    changes.push({ from, to: Math.max(from, to), removed: pick.removed, added: text.slice(from, to), author: "AI Assistant" });
  }
  return changes;
}

describe("local tracked changes (R-SRC-8)", () => {
  // The ask: 一处都不能漏画 - whatever was changed, and wherever in the file.
  it("draws every change, on its words or on the blocks it stands in, with its text in the popover", () => {
    expect(documents.length).toBeGreaterThan(formatDocuments.length / 2);
    fc.assert(fc.property(
      // A document by number, the first half the time: a failure prints what was drawn from, never a whole editor document.
      fc.oneof(fc.constant(0), fc.nat(documents.length - 1)),
      fc.array(fc.record({
        at: fc.double({ min: 0, max: 1, noNaN: true }),
        length: fc.oneof(fc.nat(6), fc.nat(120)),
        removed: fc.constantFrom(...REMOVED),
      }), { minLength: 1, maxLength: 6 }),
      (document, picks) => {
        const { text, offset, map } = documents[document]!;
        const changes = changesOf(text, picks);
        if (!changes.length) return;
        const doc = map.doc;
        const review = { prefix: text.slice(0, offset), hash: textHash(text), version: 7, changes, onDecide: () => undefined };
        const { words, blocks } = placeLocalChanges(doc, map, text, offset, changes);
        const drawn = buildLocalOverlays(doc, map, review)!.find();
        const ids = new Set(drawn.flatMap((decoration) => {
          const spec = decoration.spec as { change?: { id: string }; key?: string };
          const id = spec.change?.id ?? /local:\d+:[\d,]+/.exec(spec.key ?? "")?.[0];
          return id ? parseLocalId(id)!.indices : [];
        }));
        changes.forEach((change, index) => {
          expect(ids, `change ${index} has nothing on the page`).toContain(index);
          const word = words.find((mark) => mark.index === index);
          if (word) {
            expect(doc.textBetween(word.from, word.to)).toBe(change.added);
            return;
          }
          const block = blocks.find((mark) => mark.indices.includes(index))!;
          const sides = beforeAndAfter(text, changes, block.indices);
          expect(sides.after).toContain(change.added);
          expect(sides.before).toContain(change.removed);
          for (const [from, to] of block.nodes) {
            // ProseMirror drops a node decoration whose range is not one node, without a word.
            expect(drawn.some((decoration) => decoration.from === from && decoration.to === to)).toBe(true);
          }
          // Blank space at either end of new words belongs to no block, as between two list items.
          const added = change.added.trim();
          const first = change.from + (added ? change.added.indexOf(added) : 0);
          const last = added ? first + added.length : change.to;
          const [from, to] = [first - offset, last - offset];
          if (from < 0) return;
          const start = map.offsetToPosition(from, "forward");
          const end = to > from ? map.offsetToPosition(to, "backward") : start;
          // Every block the change reaches into is marked, or else the one list item in it holding the whole change.
          for (const label of map.labels()) {
            if (label.from < to && label.to > from) {
              const after = label.pos + doc.nodeAt(label.pos)!.nodeSize;
              expect(block.nodes.some(([open, close]) => (open <= label.pos && label.pos < close) || (
                open > label.pos && close <= after && doc.nodeAt(open)!.type.name.endsWith("Item")
                && start !== null && end !== null && open <= start && end <= close
              )), `block at line ${label.line}`).toBe(true);
            }
          }
          if (map.labels().length) expect(block.nodes.length).toBeGreaterThan(0);
        });
      },
    ), { seed: 0x1a77981, numRuns: 1500 });
  });

  // The ask: what the words cannot show (markers, formulas, widths, front matter, a drawn diagram) is marked on the block.
  it.each([
    ["a changed word", "Say hello today.", "hello", "hi", 0],
    ["bold markers", "A **very** day.", "**", "", 1],
    ["a formula", "Then $x^2$ holds.", "x^2", "x", 1],
    ["an image width", '<img src="a.png" width="300">', "300", "200", 1],
    ["front matter", "---\ntitle: New\n---\nBody.", "New", "Old", 1],
    ["a diagram's source", "```mermaid\ngraph TD; A-->B;\n```", "B", "C", 1],
  ])("marks %s", (_what, text, added, removed, onBlocks) => {
    const { offset, map } = open(text)!;
    const from = text.indexOf(added);
    const changes = [{ from, to: from + added.length, removed, added, author: "You" }];
    const { words, blocks } = placeLocalChanges(map.doc, map, text, offset, changes);
    expect([words.length, blocks.length]).toEqual([1 - onBlocks, onBlocks]);
  });

  // The ask: ids must not collide with Overleaf's, and the host reads them back.
  it("names a decision so that it reads back", () => {
    expect(parseLocalId(localId(3, [0, 2]))).toEqual({ version: 3, indices: [0, 2] });
    expect(parseLocalId("ol-3:1")).toBeNull();
  });
});
