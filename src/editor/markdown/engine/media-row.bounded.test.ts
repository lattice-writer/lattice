import type { Node as PmNode } from "@tiptap/pm/model";
import { DOMParser as SchemaParser, DOMSerializer } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, serializeMarkdown } from "./markdown-document";
import { dropBeside, dropOutOfRow, mediaAt, type MediaPlace, type MediaTarget } from "./media-move";
import { dragBar, evenWidths, parseRow, setWidths, writeRow, type MediaTag } from "./media-row";

// Rules, from LATT-968's brief ("任何情况下成立的规则"): a row's widths and spaces add up to the whole line; dragging a
// bar changes only the two beside it; what is written reads back as the same items at the same widths; no other byte
// of an iframe's source changes. And from its goal: at most four to a row, none narrower than 15%. From the ask that a
// page is resized whole: a size given by hand is for the place it was given in, so a page that joins or leaves a row
// drops it and sizes itself.

const COUNTS = [2, 3, 4];
/** Every list of `length` entries of `values`. */
const tuples = <T>(values: readonly T[], length: number): T[][] => (length === 0 ? [[]] : tuples(values, length - 1).flatMap((head) => values.map((value) => [...head, value])));
/** The line less 2% for each space between `count` items. */
const share = (count: number) => [0, 100, 98, 96, 94][count]!;

/** Every row of whole widths of at least 15 that fills the line. */
function fullRows(count: number, room = share(count)): number[][] {
  if (count === 1) return room >= 15 ? [[room]] : [];
  const rows: number[][] = [];
  for (let first = 15; first <= room - 15 * (count - 1); first += 1) rows.push(...fullRows(count - 1, room - first).map((rest) => [first, ...rest]));
  return rows;
}

describe("row widths", () => {
  it("fill the line, none under 15, whatever shapes join", () => {
    const wrong = COUNTS.flatMap((count) => tuples([null, 0.05, 0.4, 1, 16 / 9, 4, 30], count).filter((ratios) => {
      const widths = evenWidths(ratios);
      return widths.length !== count || widths.some((width) => !Number.isInteger(width) || width < 15) || widths.reduce((a, b) => a + b, 0) !== share(count);
    }));
    expect(wrong).toEqual([]);
  });

  it("change only beside the dragged bar, and still fill the line", () => {
    const wrong: unknown[] = [];
    for (const count of COUNTS) {
      for (const widths of fullRows(count)) {
        for (let bar = 0; bar < count - 1; bar += 1) {
          for (let wanted = -3; wanted <= 101; wanted += 2.6) {
            const next = dragBar(widths, bar, wanted);
            const others = next.some((width, index) => index !== bar && index !== bar + 1 && width !== widths[index]);
            if (others || next.some((width) => !Number.isInteger(width) || width < 15) || next.reduce((a, b) => a + b, 0) !== share(count)) wrong.push({ widths, bar, wanted, next });
          }
        }
      }
    }
    expect(wrong).toEqual([]);
  });

  // The captain's choice on imported rows: the first drag brings the whole row to fit in proportion, then as above.
  it("fill the line, none under 15, after the first drag of any imported row", () => {
    const wrong: unknown[] = [];
    for (const count of COUNTS) {
      for (const widths of tuples([1, 15, 20, 33.3, 49, 80, 100], count)) {
        for (let bar = 0; bar < count - 1; bar += 1) {
          for (const wanted of [-3, 30, 101]) {
            const next = dragBar(widths, bar, wanted);
            if (next.some((width) => !Number.isInteger(width) || width < 15) || next.reduce((a, b) => a + b, 0) !== share(count)) wrong.push({ widths, bar, wanted, next });
          }
        }
      }
    }
    expect(wrong).toEqual([]);
    // 20, 20 and 80 share the 96 as 16, 16 and 64; the drag then moves only the first two.
    expect(dragBar([20, 20, 80], 0, 17)).toEqual([17, 15, 64]);
  });
});

/** Items a writer's file holds; `%` marks where the width stands. */
const SOURCES: { tag: MediaTag; source: (width: string) => string }[] = [
  { tag: "img", source: (width) => `<img src="a.png" alt="A &amp; &quot;B&quot;" width="${width}" />` },
  { tag: "img", source: (width) => `<img   src='b c.png' width="${width}">` },
  { tag: "iframe", source: (width) => `<iframe src="p.html"  width="${width}" height="140" allowfullscreen></iframe>` },
  { tag: "iframe", source: (width) => `<iframe title='a > b' src=p.html width="${width}" style="border:0">fallback</iframe>` },
  { tag: "iframe", source: (width) => `<iframe\n  src="p.html"\n  width="${width}"\n></iframe>` },
];

describe("a written row", () => {
  it("reads back as the same items at the same widths, only widths changed", () => {
    const wrong: unknown[] = [];
    for (const count of COUNTS) {
      for (const picked of tuples(SOURCES, count)) {
        const widths = evenWidths(picked.map((_item, index) => (index === 0 ? 2 : 1)));
        const written = writeRow(picked.map((item) => ({ tag: item.tag, source: item.source("640") })), widths);
        const read = parseRow(written);
        const expected = picked.map((item, index) => item.source(`${widths[index]}%`));
        if (!read || read.items.some((item, index) => item.source !== expected[index] || item.width !== widths[index]) || read.items.length !== count) wrong.push({ written, expected });
        else if (setWidths(read, widths) !== written) wrong.push({ rewritten: setWidths(read, widths), written });
      }
    }
    expect(wrong).toEqual([]);
  });

  const row = '<img src="a.png" alt="" width="58%" /> <iframe src="p.html" width="40%" height="140"></iframe>';
  it.each([
    ["at the top", row],
    ["on two lines", row.replace(" <iframe", "\n<iframe")],
    ["not adding up", row.replace("58%", "20%")],
    ["in a centred paragraph", `<p align="center">\n  ${row}\n</p>`],
    ["in a third-level item", `- one\n  - two\n    - ${row}`],
    ["under a third-level item's text", `- one\n  - two\n    - three\n\n      ${row}`],
    ["in a quote", `> ${row.replace(" <iframe", "\n> <iframe")}`],
    ["with CRLF line ends", `Text\r\n\r\n${row}\r\n\r\nMore\r\n`],
  ])("is drawn as one row and keeps the file's bytes %s", (_name, file) => {
    const opened = openMarkdown(file, engineSchema());
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    const rows: number[] = [];
    opened.doc.descendants((node) => {
      const read = node.type.name === "latticeRawBlock" ? parseRow(node.textContent) : null;
      if (read) rows.push(read.items.length);
    });
    expect(rows).toEqual([2]);
    expect(serializeMarkdown(opened.doc, opened.baseline).text).toBe(file);
  });

  // The approved plan: "iframe 的其他源码一个字节不变". A container's prefix is taken off a later line, and only that.
  it.each([
    ["a quote", '> <img src="a.png" alt="" width="49%" /> <iframe src="p.html"\n>   title="t" width="49%"></iframe>', '<iframe src="p.html"\n  title="t" width="49%"></iframe>'],
    ["a list item", '- one\n\n  <img src="a.png" alt="" width="49%" /> <iframe src="p.html"\n      title="t" width="49%"></iframe>', '<iframe src="p.html"\n    title="t" width="49%"></iframe>'],
  ])("keeps the indentation inside a frame written over lines in %s", (_name, file, frame) => {
    const opened = openMarkdown(file, engineSchema());
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    const frames: string[] = [];
    opened.doc.descendants((node) => {
      const read = node.type.name === "latticeRawBlock" ? parseRow(node.textContent) : null;
      if (read) frames.push(read.items[1]!.source);
    });
    expect(frames).toEqual([frame]);
  });

  it.each([
    ["badges without percentages", '<img src="a.svg" width="90"> <img src="b.svg">'],
    ["text between pictures", '<img src="a.png" width="49%"> and <img src="b.png" width="49%">'],
    ["one picture", '<img src="a.png" width="49%">'],
    ["five pictures", Array(5).fill('<img src="a.png" width="18%">').join(" ")],
    ["a paragraph closing early", '<p><img src="a.png" width="49%"> <img src="b.png" width="49%"></p> tail'],
  ])("leaves %s alone", (_name, source) => {
    expect(parseRow(source)).toBeNull();
  });
});

const FILE = [
  "- one",
  "  - two",
  "    - ![first](first.png)",
  "",
  "![second](second.png)",
  "",
  '<img src="third.png" width="49%" /> <img src="fourth.png" width="49%" />',
  "",
  'Text ![inline](inline.png) around.',
  "",
  '<iframe src="fifth.html" width="600" height="140" data-page-width="800"></iframe>',
  "",
  '<img src="sixth.png" width="24%" /> <img src="seventh.png" width="24%" /> <img src="eighth.png" width="23%" /> <img src="ninth.png" width="23%" />',
  "",
].join("\n");
const NAMES = ["first", "second", "third", "fourth", "inline", "fifth", "sixth", "seventh", "eighth", "ninth"];

/** Every picture and page of the document, and every place beside one. */
function places(state: EditorState): { from: MediaPlace[]; to: MediaTarget[] } {
  const from: MediaPlace[] = [];
  const to: MediaTarget[] = [];
  state.doc.descendants((node: PmNode, pos) => {
    const row = node.type.name === "latticeRawBlock" ? parseRow(node.textContent) : null;
    if (row) {
      row.items.forEach((_item, index) => from.push({ pos, index }));
      for (let index = 0; index <= row.items.length; index += 1) to.push({ pos, index });
    } else if (mediaAt(state.doc, { pos, index: null })) {
      from.push({ pos, index: null });
      to.push({ pos, side: "left" }, { pos, side: "right" });
    }
    return true;
  });
  return { from, to };
}

/** What is wrong with the file a move wrote, or nothing; a copy leaves `copied` there twice. */
function faults(state: EditorState, baseline: Parameters<typeof serializeMarkdown>[1], copied?: string): string[] {
  const text = serializeMarkdown(state.doc, baseline).text;
  const found = NAMES.filter((name) => text.split(`${name}.`).length !== (name === copied ? 3 : 2)).map((name) => `${name} is there the wrong number of times`);
  // Five tags on a line are no row, so the width check below would not see them.
  if (text.split("\n").some((line) => (line.match(/<(?:img|iframe)\b/g)?.length ?? 0) > 4)) found.push("more than four on a line");
  const reopened = openMarkdown(text, engineSchema());
  if ("unavailable" in reopened) return [reopened.unavailable];
  const rowsIn = (doc: PmNode) => {
    const rows: string[] = [];
    doc.descendants((node) => {
      if (node.type.name === "latticeRawBlock" && parseRow(node.textContent)) rows.push(node.textContent);
    });
    return rows;
  };
  if (rowsIn(reopened.doc).join("|") !== rowsIn(state.doc).join("|")) found.push("rows read back differently");
  for (const source of rowsIn(state.doc)) {
    const widths = parseRow(source)!.items.map((item) => item.width);
    if (widths.reduce((a, b) => a + b, 0) !== share(widths.length) || widths.some((width) => width < 15)) found.push(`widths ${widths}`);
  }
  const pages = text.match(/<iframe[^>]*fifth\.html[\s\S]*?<\/iframe>/g) ?? [];
  if (pages.some((page) => !/^<iframe src="fifth\.html" width="(?:600" height="140" data-page-width="800"|\d+%" height="140")><\/iframe>$/.test(page))) found.push("the page's source changed");
  return found.length ? [...found, text] : [];
}

describe("moving pictures and pages", () => {
  it.each([
    { copy: false, does: "keeps each once" },
    { copy: true, does: "adds one of the copied and keeps the rest" },
  ])("$does, in rows that fill the line and read back, from every place to every other", ({ copy }) => {
    const opened = openMarkdown(FILE, engineSchema());
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    const state = EditorState.create({ doc: opened.doc });
    const { from, to } = places(state);
    const gaps = Array.from({ length: state.doc.content.size + 1 }, (_value, pos) => pos);
    const wrong: unknown[] = [];
    let moves = 0;
    const check = (move: ReturnType<typeof dropBeside>, source: MediaPlace, label: unknown) => {
      if (!move) return;
      moves += 1;
      const carried = mediaAt(state.doc, source)!.source;
      const found = faults(state.apply(move), opened.baseline, copy ? NAMES.find((name) => carried.includes(`${name}.`)) : undefined);
      if (found.length) wrong.push({ label, found });
    };
    for (const source of from) {
      for (const target of to) check(dropBeside(state, source, target, () => null, copy), source, { source, target });
      for (const gap of gaps) if (state.doc.resolve(gap).parent.inlineContent === false) check(dropOutOfRow(state, source, gap, () => null, copy), source, { source, gap });
    }
    expect(wrong.slice(0, 5)).toEqual([]);
    // Ten sources and the places beside and between them: far fewer moves would mean most were refused.
    expect(moves).toBeGreaterThan(150);
  });
});

describe("a picture outside a row", () => {
  // The approved plan: the one left of a row, or pictures with text between, stay as written; a cut and paste
  // (which reads the editor's own HTML back) is no edit of their width.
  it("keeps its share of the line through a cut and paste", () => {
    const opened = openMarkdown('see <img src="a.png" alt="a" width="49%" /> here', engineSchema());
    if ("unavailable" in opened) throw new Error(opened.unavailable);
    const clipboard = document.createElement("div");
    clipboard.append(DOMSerializer.fromSchema(opened.doc.type.schema).serializeFragment(opened.doc.content));
    const widths: unknown[] = [];
    SchemaParser.fromSchema(opened.doc.type.schema).parse(clipboard).descendants((node) => {
      if (node.type.name === "image") widths.push(node.attrs.width);
    });
    expect(widths).toEqual(["49%"]);
  });
});
