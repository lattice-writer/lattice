/**
 * What is added below HTML that is never closed is still shown after saving and
 * reopening, and the file keeps the lines it had (spec R-RT-2). For a wide
 * search, set LATTICE_ROUNDTRIP_RUNS and LATTICE_ROUNDTRIP_SEED.
 */
import { type Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { adoptNodes, semanticKey, serializeMarkdown } from "./markdown-document";
import { openBlocksLast } from "./open-blocks";
import { markdownFile, TYPED } from "./roundtrip-random-cases";
import { open } from "./roundtrip-untouched";
import { SourceMap } from "./source-map";

const schema = engineSchema();
const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

const indented = (text: string, by: string) => text.replace(/\n/g, `\n${by}`);
const OPENERS = ["<!-- x", "<!-- x\n\ny", "<![CDATA[ x", "<?x", "<!X x", "<pre>\nx", "<script>", "<style>", "<textarea>", "<div>\n\n<!-- x"];
/** Where the opener stands: on its own, or inside something that holds blocks. */
const HOLDERS = [
  (html: string) => html,
  (html: string) => `> ${indented(html, "> ")}`,
  (html: string) => `- ${indented(html, "  ")}`,
  (html: string) => `1. a\n\n   ${indented(html, "   ")}`,
  (html: string) => `> - ${indented(html, ">   ")}`,
  (html: string) => `t[^1]\n\n[^1]: ${indented(html, "    ")}`,
  (html: string) => `<Callout type="note">\n\n${html}\n\n</Callout>`,
  (html: string) => `<details>\n<summary>More</summary>\n\n${html}\n\n</details>`,
];

const text = (value: string) => schema.text(value);
const paragraph = (value: string) => schema.nodes.paragraph!.create(null, text(value));
const ADDED = [
  paragraph(TYPED),
  schema.nodes.heading!.create({ level: 2 }, text(TYPED)),
  schema.nodes.bulletList!.create(null, schema.nodes.listItem!.create(null, paragraph(TYPED))),
  schema.nodes.blockquote!.create(null, paragraph(TYPED)),
];

const openFile = fc.record({
  head: fc.option(markdownFile.map((file) => `${file.replace(/\r\n/g, "\n")}\n`), { nil: "" }),
  html: fc.constantFrom(...OPENERS),
  holder: fc.constantFrom(...HOLDERS),
  end: fc.constantFrom("", "\n", "\n\n"),
  crlf: fc.boolean(),
}).map(({ head, html, holder, end, crlf }) => {
  const file = `${head}${holder(html)}${end}`;
  return crlf ? file.replace(/\n/g, "\r\n") : file;
});

/** The position just after the last source block holding the opener. */
function afterOpener(doc: PmNode): number | null {
  let after: number | null = null;
  doc.descendants((node, pos) => {
    if (node.type.name === "latticeRawBlock" && /<(!|\?|pre|script|style|textarea)/.test(node.textContent)) after = pos + node.nodeSize;
  });
  return after;
}

const shownAsText = (doc: PmNode) => {
  let found = 0;
  doc.descendants((node) => {
    if (node.isTextblock && node.type.name !== "latticeRawBlock" && node.textContent.startsWith(TYPED)) found += 1;
  });
  return found;
};

/** A line without its container's markers, which move to the new first line when a paragraph is written above it. */
const bare = (line: string) => line.replace(/\r$/, "").replace(/^(?:[ \t>]|[-*+] |\d+\. |\[\^1\]: )*/, "");

/** Every line the file had, in order; blank lines between blocks may be added. */
function keeps(saved: string, file: string) {
  const lines = saved.split("\n");
  let at = 0;
  for (const line of file.split("\n").map(bare).filter(Boolean)) {
    at = lines.findIndex((candidate, index) => index >= at && bare(candidate) === line) + 1;
    expect(at, `${JSON.stringify(line)} in ${JSON.stringify(saved)}`).toBeGreaterThan(0);
  }
}

function addBelow(file: string, added: PmNode, atEnd: boolean) {
  const { doc, baseline } = open(file);
  const after = afterOpener(doc);
  fc.pre(after !== null);
  const at = atEnd ? doc.content.size : after!;
  const $at = doc.resolve(at);
  // A list item opening with a heading, quote or list is shown as source, comment or no comment.
  fc.pre($at.parent.canReplaceWith($at.index(), $at.index(), added.type) && (added.type.name === "paragraph" || !/Item$/.test($at.parent.type.name)));
  const edited = new Transform(doc).insert(at, added).doc;
  const saved = serializeMarkdown(edited, baseline);
  const context = `\nfile:  ${JSON.stringify(file)}\nsaved: ${JSON.stringify(saved.text)}\n`;
  expect(shownAsText(open(saved.text).doc), context).toBe(1);
  // A list added next to a list writes the one above anew, comment or no comment.
  let above = $at.index() - 1;
  while (above >= 0 && /RawBlock|Component/.test($at.parent.child(above).type.name)) above -= 1;
  if (!(added.type.name === "bulletList" && above >= 0 && /List$/.test($at.parent.child(above).type.name))) keeps(saved.text, file);

  // The editor keeps its own order, and what was added still maps to its place in the file, and back. Where the file
  // could not take it where the editor shows it (below a list item that is all comment), it may have no place.
  const written = openBlocksLast(edited, baseline.entries.map((entry) => entry.node)).children;
  const asShown = semanticKey(written.filter((node) => node.type.name !== "paragraph" || node.content.size)) === semanticKey(open(saved.text).doc.children);
  const map = new SourceMap(edited, adoptNodes(saved.baseline, edited), saved.text);
  edited.descendants((node, pos) => {
    if (!node.isTextblock || node.type.name === "latticeRawBlock" || node.textContent !== TYPED) return;
    const offset = saved.text.indexOf(TYPED) + 1;
    const at = map.positionToOffset(pos + 2);
    if (!asShown && at === null) return;
    expect(at, context).toBe(offset);
    expect(map.offsetToPosition(offset), context).toBe(pos + 2);
  });

  // The editor keeps its own order, so the next save starts from it: one more letter typed in what was added.
  let typed = -1;
  edited.descendants((node, pos) => {
    if (node.isTextblock && node.textContent === TYPED) typed = pos + node.nodeSize - 1;
  });
  const more = new Transform(edited).insert(typed, text("z")).doc;
  const again = serializeMarkdown(more, adoptNodes(saved.baseline, edited)).text;
  expect(shownAsText(open(again).doc), context).toBe(1);
  expect(again, context).toBe(saved.text.replace(TYPED, `${TYPED}z`));
}

describe("adding below HTML that is never closed", () => {
  it("shows what was added after saving and reopening, and keeps the file's lines", () => {
    fc.assert(fc.property(openFile, fc.constantFrom(...ADDED), fc.boolean(), addBelow), { seed: SEED, numRuns: RUNS || 600 });
  }, RUNS ? 3_600_000 : 60_000);

  /** `file` saved with a paragraph `z` put just after the opener, or at the document's end. */
  function withParagraph(file: string, atEnd = true) {
    const { doc, baseline } = open(file);
    const edited = new Transform(doc).insert(atEnd ? doc.content.size : afterOpener(doc)!, paragraph("z")).doc;
    return { edited, ...serializeMarkdown(edited, baseline) };
  }

  it.each([
    ["a comment", "a\n\n<!-- x\n", "a\n\nz\n\n<!-- x\n"],
    ["a comment that is the whole file, with no final newline", "<!-- x", "z\n\n<!-- x"],
    ["a <pre> under CRLF line endings", "a\r\n\r\n<pre>\r\nx\r\n", "a\r\n\r\nz\r\n\r\n<pre>\r\nx\r\n"],
  ])("writes the paragraph above %s", (_name, file, written) => {
    expect(withParagraph(file)).toMatchObject({ text: written, verified: true });
  });

  it.each([
    ["a list item", "- a&b\n- <!-- x\n"],
    ["a footnote", "t[^1]\n\n[^1]: a&b\n\n    <!-- x\n"],
  ])("keeps the bytes of %s holding an unclosed comment when a paragraph is added below it", (_name, file) => {
    expect(withParagraph(file)).toMatchObject({ text: `${file}\n\nz`, verified: true });
  });

  it("gives no place to a paragraph the file holds outside the list item it was typed in", () => {
    const file = "1.  a\n\n- T\n  ---\n- b\n\n- <!-- x";
    const { edited, text, baseline } = withParagraph(file, false);
    expect(text).toBe(`${file}\n\nz`);
    let typed = -1;
    edited.descendants((node, pos) => {
      if (node.isTextblock && node.textContent === "z") typed = pos + 1;
    });
    expect(new SourceMap(edited, adoptNodes(baseline, edited), text).positionToOffset(typed)).toBeNull();
  });

  it("writes the paragraph above a comment inside a quote", () => {
    expect(withParagraph("> <!-- x\n", false)).toMatchObject({ text: "> z\n>\n> <!-- x\n", verified: true });
  });

  it("adds no more blank lines each time a list below a list with an unclosed comment is typed in", () => {
    const { doc, baseline } = open("- <!-- x");
    const edited = new Transform(doc).insert(doc.content.size, ADDED[2]!).doc;
    const saved = serializeMarkdown(edited, baseline);
    const more = new Transform(edited).insert(edited.content.size - 3, text("z")).doc;
    expect(saved.text).toBe(`- <!-- x\n\n* ${TYPED}`);
    expect(serializeMarkdown(more, adoptNodes(saved.baseline, edited)).text).toBe(`- <!-- x\n\n* ${TYPED}z`);
  });

  it("keeps the editor's order again once the comment is closed", () => {
    const first = withParagraph("a\n\n<!-- x\n");
    const end = first.edited.child(0).nodeSize + first.edited.child(1).nodeSize - 1;
    const closed = new Transform(first.edited).insert(end, text("-->")).doc;
    const saved = serializeMarkdown(closed, first.baseline).text;
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(closed.children));
  });

  it("leaves a comment newly opened by editing its source where it stands", () => {
    const { doc, baseline } = open("<!-- x -->\n\nb\n");
    const opened = new Transform(doc).delete(1 + "<!-- x".length, 1 + "<!-- x -->".length).doc;
    expect(serializeMarkdown(opened, baseline).text).toBe("<!-- x\n\nb\n");
  });

});
