import type { Node as PmNode } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { moveRun, runAt, sameListKind } from "./block-move";
import { joinMediaColumns, moveBeside, type Carried } from "./columns-edit";
import { tidyColumns } from "./columns-tidy";
import { engineSchema } from "./engine-schema";
import { isItem, isList } from "./list-fold-model";
import { adoptNodes, openMarkdown, serializeMarkdown } from "./markdown-document";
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
  ["html table", "<table>\n<tr>\n<td>\n\nhtml **cell** one\n\n</td>\n<td>\n\ncell two\n\n</td>\n</tr>\n</table>"],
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

/**
 * Every block a drag may carry or stand beside: the page's, each column's, and those inside list items and quotes
 * (an item's own line aside, which is the item's). A row's columns are not blocks of this kind.
 */
function blocksIn(doc: PmNode): number[] {
  const found: number[] = [];
  const walk = (node: PmNode, start: number) => node.forEach((child, offset, index) => {
    const pos = start + offset;
    if (child.type.name === "latticeColumns" || child.type.name === "latticeColumn" || isItem(child)) walk(child, pos + 1);
    else if (!(isItem(node) && index === 0)) {
      found.push(pos);
      if (isList(child) || child.type.name === "blockquote") walk(child, pos + 1);
    }
  });
  walk(doc, 0);
  return found;
}

/** The columns of every row, and where a gap drop may go: the page's ends and each column's. */
function columnsAndGaps(doc: PmNode): { columns: number[]; gaps: number[] } {
  const columns: number[] = [];
  const gaps = [0, doc.content.size];
  doc.descendants((node, pos) => {
    if (node.type.name !== "latticeColumn") return true;
    columns.push(pos);
    gaps.push(pos + 1, pos + node.nodeSize - 1);
    return true;
  });
  return { columns, gaps };
}

const tidied = (state: EditorState) => {
  const tidy = tidyColumns(state);
  return tidy ? state.apply(tidy) : state;
};

/** Lists of one kind side by side, which Markdown would read as one. */
function parted(doc: PmNode): boolean {
  let apart = true;
  const look = (node: PmNode) => node.forEach((child, _offset, index) => {
    const before = index ? node.child(index - 1) : null;
    if (before && isList(before) && isList(child) && sameListKind(before, child)) apart = false;
  });
  look(doc);
  doc.descendants(look);
  return apart;
}

const ALIGNED = "| table    | b |\n| -------- | - |\n| one      | 2 |";

/** `markdown` without the markers and indents of the quotes and list items around its lines. */
const bare = (markdown: string) => markdown.replace(/^(?:> ?| {2})+/gm, "");
const inside = (prefix: string, text: string) => text.split("\n").map((line) => `${prefix}${line}`).join("\n");

const DOCS = [
  "alpha\n\n- bravo\n- charlie\n\ndelta",
  `${rowOf([cell(49, "alpha"), cell(49, "bravo\n\ncharlie")])}\n\ndelta`,
  `echo\n\n${rowOf([cell(32, "alpha"), cell(32, "bravo"), cell(32, "charlie")])}\n\ndelta`,
  rowOf([cell(24, "alpha"), cell(24, "bravo"), cell(23, "charlie"), cell(23, "delta\n\necho")]),
  "- alpha\n\nbravo\n\n- charlie\n\ndelta",
  `${ALIGNED}\n\nalpha\n\nbravo`,
  "> alpha\n>\n> bravo\n\n- charlie\n\n  delta\n\necho",
  "![alpha](alpha.png)\n\n![bravo](bravo.png)\n\ncharlie",
  `- alpha\n\n${inside("  ", ALIGNED)}\n\nbravo\n\ncharlie`,
  `> alpha\n>\n${inside("> ", ALIGNED)}\n\nbravo`,
  // A tight item with more under the place a row is made: a row's HTML runs on to the next blank line.
  "- alpha\n  ```\n  bravo\n  ```\n  - charlie\n\ndelta",
  `${rowOf([cell(49, `- alpha\n\n${inside("  ", ALIGNED)}`), cell(49, "bravo")])}\n\ncharlie`,
];

/** How often each word of `text` stands in `markdown`: a picture's name stays twice over, however it is written. */
const counts = (markdown: string, text: string) => [...new Set(text.match(/alpha|bravo|charlie|delta|echo/g))]
  .map((word) => `${word} ${markdown.split(word).length - 1}`);

/** `doc` with an `s` typed after the first `word`. */
function typed(doc: PmNode, word: string): PmNode {
  let at = 0;
  doc.descendants((node, pos) => {
    if (!at && node.isText && node.text!.includes(word)) at = pos + node.text!.indexOf(word) + word.length;
    return !at;
  });
  return EditorState.create({ doc }).tr.insertText("s", at).doc;
}

// The same rule where the file is written again around a row: "移动一块，除了那一块和它前后的空行，别的字节都不变".
describe("a list or callout written again beside a row", () => {
  const row = rowOf([cell(49, "left"), cell(49, "right")]);

  it("adds no blank line between the blocks of a tight list item", () => {
    for (const list of ["- alpha\n  ```\n  code\n  ```\n  - bravo", "- alpha\n  > quoted\n  - bravo"]) {
      const { doc, baseline } = open(`${list}\n\n${row}`);
      expect(written(typed(doc, "alpha"), baseline)).toBe(`${list.replace("alpha", "alphas")}\n\n${row}`);
    }
  });

  it("keeps a table's padding in a list indented by four spaces or a tab", () => {
    for (const indent of ["    ", "\t"]) {
      const under = indent === "\t" ? "\t  " : "      ";
      const text = `- alpha\n\n${indent}- bravo\n\n${inside(under, ALIGNED)}\n\n${indent}- charlie\n\n${row}`;
      const { doc, baseline } = open(text);
      const edited = typed(doc, "alpha");
      const markdown = written(edited, baseline);
      expect(markdown).toBe(text.replace("alpha", "alphas"));
      expect(semanticKey(open(markdown).doc.children)).toBe(semanticKey(edited.children));
    }
  });

  it("keeps a table's padding beside a merged table in a quote, and beside an HTML table in a list item's row", () => {
    const merged = "<!-- lattice-table-layout:v1 {\"spans\":[[0,0,1,2]]} -->\n\n| Group | Group | Metric |\n| --- | --- | --- |\n| A | B | 1 |";
    const quote = `${merged}\n\n${ALIGNED}\n\nalpha`.split("\n").map((line) => (line ? `> ${line}` : ">")).join("\n");
    const nested = rowOf([cell(49, "<table>\n<tr>\n<td>\n\none\n\n</td>\n</tr>\n</table>"), cell(49, "two")]);
    const item = `- alpha\n\n${`${nested}\n\n${ALIGNED}`.split("\n").map((line) => (line ? `  ${line}` : "")).join("\n")}`;
    for (const text of [`${quote}\n\n${row}`, item]) {
      const { doc, baseline } = open(text);
      expect(written(typed(doc, "alpha"), baseline)).toBe(text.replace("alpha", "alphas"));
    }
  });

  // A save puts the editor's own nodes in the baseline, and a callout's still carries the body it was first read with.
  it("keeps the padding of a table moved into a callout, when the callout is typed in after the save", () => {
    const { doc, baseline } = open(`<Callout>\n\nalpha\n\n</Callout>\n\n${ALIGNED}\n\n${row}`);
    const state = EditorState.create({ doc });
    const end = doc.child(0).nodeSize;
    const moved = state.apply(moveRun(state, runAt(state, end), { kind: "gap", pos: end - 1 })!).doc;
    const saved = serializeMarkdown(moved, baseline);
    expect(saved.text).toContain(`${ALIGNED}\n\n</Callout>`);
    expect(written(typed(moved, "alpha"), adoptNodes(saved.baseline, moved))).toContain(`alphas\n\n${ALIGNED}`);
  });

  // The body of a callout in a column is written against a callout of the page's, which never held its table.
  it("keeps a table's padding in a column's callout when the page has a callout of its own", () => {
    const column = rowOf([cell(49, `<Callout>\n\nalpha\n\n${ALIGNED}\n\n</Callout>`), cell(49, "right")]);
    const { doc, baseline } = open(`<Callout>\n\nbravo\n\n</Callout>\n\n${column}`);
    expect(written(typed(doc, "alpha"), baseline)).toContain(`alphas\n\n${ALIGNED}`);
  });
});

describe("moving blocks beside one another", () => {
  it("keeps every block once, two to four columns filling the line, for every move in each document", () => {
    const wrong: unknown[] = [];
    let moves = 0;
    for (const text of DOCS) {
      const opened = open(text);
      const state = EditorState.create({ doc: opened.doc });
      const { columns, gaps } = columnsAndGaps(state.doc);
      const blocks = blocksIn(state.doc);
      const attempts: (() => ReturnType<typeof moveBeside>)[] = [];
      for (const from of blocks) {
        const carried: Carried = { kind: "run", run: runAt(state, from) };
        for (const pos of [...blocks, ...columns]) for (const side of ["left", "right"] as const) attempts.push(() => moveBeside(state, carried, { pos, side }, () => null));
        for (const pos of gaps) attempts.push(() => moveRun(state, runAt(state, from), { kind: "gap", pos }));
      }
      for (const attempt of attempts) {
        const transaction = attempt();
        if (!transaction) continue;
        joinMediaColumns(state, transaction);
        moves += 1;
        const after = tidied(state.apply(transaction)).doc;
        after.check();
        const bad = rows(after).some((widths) => widths.length < 2 || widths.length > 4 || widths.some((width) => width < 15) || widths.reduce((a, b) => a + b, 0) !== 100 - 2 * (widths.length - 1));
        const markdown = written(after, opened.baseline);
        const reread = open(markdown).doc;
        if (
          bad || !parted(after) || JSON.stringify(rows(reread)) !== JSON.stringify(rows(after))
          || counts(markdown, text).join() !== counts(text, text).join()
          // "移动一块，除了那一块和它前后的空行，别的字节都不变": the hand-aligned table, wherever it went or stayed.
          || (text.startsWith(ALIGNED) && !markdown.includes(ALIGNED))
          // Where a row is or was, a table inside a list item or quote keeps its padding behind their markers.
          || (bare(text).includes(ALIGNED) && rows(state.doc).length + rows(after).length > 0 && !bare(markdown).includes(ALIGNED))
        ) wrong.push({ text, markdown });
      }
    }
    expect(moves).toBeGreaterThan(200);
    expect(wrong).toEqual([]);
  });

  // "写出去再读回来内容和宽度不变": only the page and a component's body read these as they are, so no row inside a
  // list item takes one.
  it.each([
    ["callout", "<Callout>\n\nwords\n\n</Callout>"],
    ["component the editor does not know", "<Widget />"],
    ["HTML block with a blank line in it", "<div>\n\n<b>words</b>\n\n</div>"],
    ["one-line drawing", '<svg viewBox="0 0 1 1"><rect /></svg>'],
    ["multi-line formula", "\\[\nx\n\\]"],
  ])("stands a %s beside the page's code, and not beside a list item's", (_name, block) => {
    const { doc } = open(`- item\n\n  \`\`\`\n  inner\n  \`\`\`\n\n\`\`\`\nouter\n\`\`\`\n\n${block}`);
    const state = EditorState.create({ doc });
    const outer = doc.child(0).nodeSize;
    const carried: Carried = { kind: "run", run: runAt(state, outer + doc.child(1).nodeSize) };
    const inner = 2 + doc.child(0).child(0).child(0).nodeSize;
    expect(moveBeside(state, carried, { pos: inner, side: "right" }, () => null)).toBeNull();
    expect(moveBeside(state, carried, { pos: outer, side: "right" }, () => null)).not.toBeNull();
  });

  it("writes a paragraph dropped beside a picture as the plan's table", () => {
    const state = EditorState.create({ doc: open("![a](a.png)\n\nRight text").doc });
    const move = moveBeside(state, { kind: "run", run: runAt(state, state.doc.child(0).nodeSize) }, { pos: 0, side: "right" }, () => null)!;
    expect(written(tidied(state.apply(move)).doc, open("![a](a.png)\n\nRight text").baseline)).toBe(rowOf([cell(49, "![a](a.png)"), cell(49, "Right text")]));
  });

  // "只有图片和 iframe 的一排仍用一行…不换成表格", four to a line; a footnote, a link's definition and half a table's
  // tags keep a line of their own.
  it("refuses a fifth picture, and blocks no column may hold", () => {
    const four = [24, 24, 23, 23].map((width, index) => `<img src="${index}.png" alt="${index}" width="${width}%" />`).join(" ");
    for (const [text, last] of [
      [`${four}\n\n![e](e.png)`, "![e](e.png)"],
      ["text\n\n[link]: https://example.com", "definition"],
      ["text[^1]\n\n[^1]: note", "footnote"],
      ["text\n\n</td>", "half a table"],
    ] as const) {
      const state = EditorState.create({ doc: open(text).doc });
      const from = state.doc.child(0).nodeSize;
      expect(moveBeside(state, { kind: "run", run: runAt(state, from) }, { pos: 0, side: "right" }, () => null), last).toBeNull();
    }
  });
});
