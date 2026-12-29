import { EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { BLOCK_MOVE, moveRun, runAt } from "./block-move";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";
import { semanticKey } from "./semantic-key";
import { rememberMove } from "./source-move";

// Rules, from LATT-1032's brief ("任何一块拖进列表项或引用…保存后重新打开内容不变，而且除了那一块和它前后的空行，
// 文件里别的字节都不变；做不到的，编辑器就不提供这种落点"): a drop inside a list item or quote either does not exist, or
// the file reopens as shown with every other line as written.
//
// Bounded check: one block of each kind below, dropped at the end of every list item (loose and tight) and quote.

const schema = engineSchema();

function open(text: string) {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}

const cell = (body: string) => `<td valign="top" width="49%">\n\n${body}\n\n</td>`;
const rowOf = (left: string, right: string) => `<table><tr>\n${cell(left)}\n${cell(right)}\n</tr></table>`;
const MERGED = '<!-- lattice-table-layout:v1 {"spans":[[0,0,1,2]]} -->\n\n| G | G |\n| --- | --- |\n| A | B |';

/** Kinds that read the same inside a list item or quote, and so go there. */
const GOES_IN = [
  ["paragraph", "one\ntwo"],
  ["heading underlined", "Head\n===="],
  ["rule", "---"],
  ["table", "| a    | b |\n| ---- | - |\n| 1    | 2 |"],
  ["merged table", MERGED],
  ["indented code", "    code()"],
  ["quote", "> q\n> r"],
  ["formula", "$$\nx = 1\n$$"],
  ["one-line formula", "\\[x\\]"],
  ["coloured words", 'a <span style="color: #ff0000">red</span> word'],
  ["HTML", "<div>words</div>"],
  ["comment with a blank line", "<!-- a\n\nb -->"],
  ["row of columns", rowOf("c", "d")],
] as const;

/** Kinds that would open again as something else there. */
const STAYS_OUT = [
  ["callout", "<Callout>\n\nwords\n\n</Callout>"],
  ["tight callout", '<Callout type="info">\nwords\n</Callout>'],
  ["fold", "<details>\n<summary>s</summary>\n\nwords\n\n</details>"],
  ["accordion", '<Accordion title="t">\n\nwords\n\n</Accordion>'],
  ["component the editor does not know", "<Widget />"],
  ["drawing whose tag runs over lines", '<svg\n  viewBox="0 0 1 1">\n<rect />\n</svg>'],
  ["one-line drawing", '<svg viewBox="0 0 1 1"><rect /></svg>'],
  ["HTML with a blank line", "<div>\n\n<b>words</b>\n\n</div>"],
  ["reference link over two lines", "see [a\nlink][ref] here\n\n[ref]: https://example.com"],
  ["tag over two lines", 'see <span\nclass="a">tag</span> here'],
  ["multi-line formula", "\\[\nx = 1\n\\]"],
  ["anchor", '<a id="p1"></a>'],
  ["row holding a callout", rowOf("<Callout>\n\nc\n\n</Callout>", "d")],
] as const;

const BASE = "* alpha\n\n  | t    | b |\n  | ---- | - |\n  | 1    | 2 |\n\n* bravo\n\n+ tight\n+ last\n\n> quoted\n\nend";

/** Every drop of the block after `end` into a list item or quote of BASE, and what it writes. */
function drops(block: string) {
  const { doc, baseline } = open(`${BASE}\n\n${block}`);
  const state = EditorState.create({ doc });
  let from = 0;
  doc.forEach((child, offset) => { if (child.textContent === "end") from = offset + child.nodeSize; });
  const places: number[] = [];
  doc.descendants((node, pos) => {
    if (pos < from && (node.type.name === "listItem" || node.type.name === "blockquote")) places.push(pos + node.nodeSize - 1);
    return pos < from;
  });
  return places.map((pos) => {
    const move = moveRun(state, runAt(state, from), { kind: "gap", pos });
    if (!move) return null;
    rememberMove(move.doc, doc, move.getMeta(BLOCK_MOVE));
    return { shown: move.doc, result: serializeMarkdown(move.doc, baseline) };
  });
}

describe("a block dropped into a list item or quote", () => {
  it.each(GOES_IN)("takes a %s, which reopens as shown with every other line as written", (_name, block) => {
    const results = drops(block);
    expect(results).toHaveLength(5);
    for (const drop of results) {
      expect(drop).not.toBeNull();
      const { shown, result } = drop!;
      expect(semanticKey(open(result.text).doc.children)).toBe(semanticKey(shown.children));
      const lines = result.text.split("\n");
      expect(BASE.split("\n").filter((line) => !lines.includes(line))).toEqual([]);
    }
  });

  it.each(STAYS_OUT)("offers no place to a %s", (_name, block) => {
    expect(drops(block)).toEqual([null, null, null, null, null]);
  });
});
