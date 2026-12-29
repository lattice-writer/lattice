import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { moveRun, runAt } from "./block-move";
import { moveBeside, type Carried } from "./columns-edit";
import { tidyColumns } from "./columns-tidy";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";
import { semanticKey } from "./semantic-key";

// Rules, from LATT-970's goal and plan ("写出去再读回来内容和宽度不变", "移动后每块恰好出现一次", "读回时两到四格、
// 都带百分比宽度才当分栏，其他表格一个字节不动", at most four columns, none narrower than 15%): a row written and
// read back holds the same blocks at the same widths; a move keeps every block exactly once; widths fill the line
// less 2 for each space; a table of any other shape keeps its bytes.

const schema = engineSchema();

/** One block of each kind a column may hold, as an author writes it, with the word that marks it. */
const BLOCKS = [
  ["para", "Some **para** text."],
  ["list", "- list one\n- list two"],
  ["task", "- [ ] task open\n- [x] task done"],
  ["table", "| table | b |\n| - | - |\n| 1 | 2 |"],
  ["code", "```js\nconst code = 1;\n\nconst more = 2;\n```"],
  ["math", "$$\nmath^2\n$$"],
  ["quote", "> quote line"],
  ["html", "<div>html block</div>"],
  ["picture", "![picture](a.png)"],
  ["heading", "## heading"],
] as const;

const cell = (width: number, body: string) => `<td valign="top" width="${width}%">\n\n${body}\n\n</td>`;
const rowOf = (cells: string[]) => `<table><tr>\n${cells.join("\n")}\n</tr></table>`;
const WIDTHS: Record<number, number[]> = { 2: [49, 49], 3: [32, 32, 32], 4: [24, 24, 23, 23] };

function open(text: string) {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}
const written = (doc: PmNode, baseline: ReturnType<typeof open>["baseline"]) => serializeMarkdown(doc, baseline).text;
/** `doc` with no cell's source kept, so every column is written from its blocks. */
function unkept(doc: PmNode): PmNode {
  const strip = (node: PmNode): PmNode => (node.isTextblock || node.isLeaf ? node
    : node.type.create(node.type.name === "latticeColumn" ? { ...node.attrs, inner: null, bodyKey: null } : node.attrs, node.content.content.map(strip), node.marks));
  return strip(doc);
}
const words = (doc: PmNode) => doc.textBetween(0, doc.content.size, " ", " ");
const rows = (doc: PmNode) => {
  const found: number[][] = [];
  doc.descendants((node) => {
    if (node.type.name === "latticeColumns") found.push(node.content.content.map((column) => Number(column.attrs.width)));
  });
  return found;
};

describe("columns as Markdown", () => {
  it("read back the same blocks and widths for every pair of kinds, in two to four columns", () => {
    const wrong: string[] = [];
    for (const [, first] of BLOCKS) {
      for (const [, second] of BLOCKS) {
        for (const count of [2, 3, 4]) {
          const bodies = Array.from({ length: count }, (_, index) => (index % 2 ? second : first));
          const text = rowOf(bodies.map((body, index) => cell(WIDTHS[count]![index]!, body)));
          const { doc, baseline } = open(text);
          // Untouched, the bytes are the author's; written from the nodes alone, it reads back the same.
          const again = open(written(unkept(doc), { ...baseline, entries: [], trailing: "" })).doc;
          if (doc.childCount !== 1 || rows(doc)[0]?.join() !== WIDTHS[count]!.join() || written(doc, baseline) !== text
            || semanticKey(unkept(again).children) !== semanticKey(unkept(doc).children)) wrong.push(text);
        }
      }
    }
    expect(wrong).toEqual([]);
  });

  it("reads a row inside a quote and a list item", () => {
    const row = rowOf([cell(49, "left"), cell(49, "- right")]);
    const quoted = row.split("\n").map((line) => (line ? `> ${line}` : ">")).join("\n");
    const item = `- item\n\n${row.split("\n").map((line) => (line ? `  ${line}` : "")).join("\n")}`;
    for (const text of [quoted, item]) {
      const { doc, baseline } = open(text);
      expect(rows(doc)).toEqual([[49, 49]]);
      expect(written(doc, baseline)).toBe(text);
    }
  });

  it("leaves every other table as its bytes", () => {
    const one = cell(100, "only");
    const tables = [
      rowOf([one]),
      rowOf(Array.from({ length: 5 }, () => cell(18, "five"))),
      rowOf([cell(49, "a"), "<td>\n\nno width\n\n</td>"]),
      rowOf([cell(49, "a"), '<td width="49%" colspan="2">\n\nspan\n\n</td>']),
      rowOf([cell(49, "a"), '<td width="300">\n\npixels\n\n</td>']),
      `<table border="1"><tr>\n${cell(49, "a")}\n${cell(49, "b")}\n</tr></table>`,
      `<table><tr>\n${cell(49, "a")}\n${cell(49, "b")}\n</tr><tr>\n${cell(49, "c")}\n</tr></table>`,
      "<table>\n  <tr><td width=\"50%\">a</td><td width=\"50%\">b</td></tr>\n</table>",
    ];
    for (const text of tables) {
      const { doc, baseline } = open(`${text}\n\nAfter.`);
      expect(rows(doc), text).toEqual([]);
      expect(written(doc, baseline)).toBe(`${text}\n\nAfter.`);
    }
  });
});

/** Where each block that can be dragged starts: the page's blocks and each column's. */
function movable(doc: PmNode): number[] {
  const found: number[] = [];
  doc.forEach((node, pos) => {
    if (node.type.name !== "latticeColumns") found.push(pos);
    else node.forEach((column, at) => column.forEach((_block, inner) => found.push(pos + 2 + at + inner)));
  });
  return found;
}

/** Every block and column a drop may stand beside. */
function targets(doc: PmNode): number[] {
  const found: number[] = [];
  doc.forEach((node, pos) => {
    if (node.type.name !== "latticeColumns") found.push(pos);
    else node.forEach((_column, at) => found.push(pos + 1 + at));
  });
  return found;
}

const tidied = (state: EditorState) => {
  const tidy = tidyColumns(state);
  return tidy ? state.apply(tidy) : state;
};

const sorted = (doc: PmNode) => words(doc).split(/\s+/).filter(Boolean).sort().join(" ");

const DOCS = [
  "alpha\n\n- bravo\n- charlie\n\ndelta",
  `${rowOf([cell(49, "alpha"), cell(49, "bravo\n\ncharlie")])}\n\ndelta`,
  `echo\n\n${rowOf([cell(32, "alpha"), cell(32, "bravo"), cell(32, "charlie")])}\n\ndelta`,
  rowOf([cell(24, "alpha"), cell(24, "bravo"), cell(23, "charlie"), cell(23, "delta\n\necho")]),
];

describe("moving blocks beside one another", () => {
  it("keeps every block once, two to four columns filling the line, for every move in each document", () => {
    const wrong: unknown[] = [];
    let moves = 0;
    for (const text of DOCS) {
      const state = EditorState.create({ doc: open(text).doc });
      const before = sorted(state.doc);
      const attempts: (() => ReturnType<typeof moveBeside>)[] = [];
      for (const from of movable(state.doc)) {
        const carried: Carried = { kind: "run", run: runAt(state, from) };
        for (const pos of targets(state.doc)) for (const side of ["left", "right"] as const) attempts.push(() => moveBeside(state, carried, { pos, side }, () => null));
        for (const pos of [0, state.doc.content.size]) attempts.push(() => moveRun(state, runAt(state, from), { kind: "gap", pos }));
      }
      for (const attempt of attempts) {
        const transaction = attempt();
        if (!transaction) continue;
        moves += 1;
        const after = tidied(state.apply(transaction)).doc;
        after.check();
        const bad = rows(after).some((widths) => widths.length < 2 || widths.length > 4 || widths.some((width) => width < 15) || widths.reduce((a, b) => a + b, 0) !== 100 - 2 * (widths.length - 1));
        const reread = open(written(after, open(text).baseline)).doc;
        if (bad || sorted(after) !== before || sorted(reread) !== before || JSON.stringify(rows(reread)) !== JSON.stringify(rows(after))) wrong.push({ text, after: String(after) });
      }
    }
    expect(moves).toBeGreaterThan(50);
    expect(wrong).toEqual([]);
  });

  it("writes a paragraph dropped beside a picture as the plan's table", () => {
    const state = EditorState.create({ doc: open("![a](a.png)\n\nRight text").doc });
    const move = moveBeside(state, { kind: "run", run: runAt(state, state.doc.child(0).nodeSize) }, { pos: 0, side: "right" }, () => null)!;
    expect(written(tidied(state.apply(move)).doc, open("![a](a.png)\n\nRight text").baseline)).toBe(rowOf([cell(49, "![a](a.png)"), cell(49, "Right text")]));
  });
});
