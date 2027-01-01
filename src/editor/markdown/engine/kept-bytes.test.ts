/**
 * Typing and deleting a block change the bytes the edit needs and no others
 * (spec, "An edit in a list keeps the list's bytes"), in the shapes where
 * reading back as the editor shows is not enough to tell.
 */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown } from "./markdown-document";

const schema = engineSchema();

function open(text: string) {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}

/** `file` saved with `text` typed at the first place `find` gives. */
function typed(file: string, find: (node: PmNode, pos: number) => number | null, text = "z"): string {
  const { doc, baseline } = open(file);
  let at: number | null = null;
  doc.descendants((node, pos) => {
    at ??= find(node, pos);
  });
  const edited = new Transform(doc).insert(at!, schema.text(text, doc.resolve(at!).marks())).doc;
  const saved = serializeMarkdown(edited, baseline).text;
  expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
  return saved;
}

const after = (text: string) => (node: PmNode, pos: number) => (node.text?.includes(text) ? pos + node.text.indexOf(text) + text.length : null);
const startOf = (type: string) => (node: PmNode, pos: number) => (node.type.name === type ? pos + 1 : null);
const emptyParagraph = (node: PmNode, pos: number) => (node.type.name === "paragraph" && !node.childCount ? pos + 1 : null);

const callout = (body: string) => `<Callout type="note">\n\n${body}\n\n</Callout>\n`;
const cell = (body: string) => `<td valign="top" width="49%">\n\n${body}\n\n</td>`;
const row = `<table><tr>\n${cell("-   a\n-   b")}\n${cell("right")}\n</tr></table>\n`;
const inItem = `-   y\n\n${row.split("\n").map((line) => (line ? `    ${line}` : "")).join("\n")}`;

describe("typing keeps every other byte", () => {
  it.each([
    // The typed body then reads like the other component's.
    ["of the component typed in, beside one of its name", `${callout("- az")}\n${callout("-   a")}`, (node: PmNode, pos: number) => (node.text === "a" ? pos + 1 : null), `${callout("- az")}\n${callout("-   az")}`],
    ["of a list in a column", row, after("a"), row.replace("-   a", "-   az")],
    ["of a list holding columns", inItem, after("y"), inItem.replace("y", "yz")],
    ["of a padded empty bullet", "-   \n- b\n", emptyParagraph, "-   z\n- b\n"],
    ["of a padded empty number", "1.   \n2. b\n", emptyParagraph, "1.   z\n2. b\n"],
    ["on an empty code line in a quote", "> -   a\n>     ```\n>\n>     x\n>     ```\n", startOf("codeBlock"), "> -   a\n>     ```\n>     z\n>     x\n>     ```\n"],
    ["beside a reference and an escape in a list", "-   a &copy; b \\_c\n", after("a"), "-   az &copy; b \\_c\n"],
    ["beside a reference and an escape", "a &copy; b \\_c\n", after("a"), "az &copy; b \\_c\n"],
    ["of an underscored run after an emoji", "a 😀_it_ b\n", after("a"), "az 😀_it_ b\n"],
    ["of a strong underscored run after an emoji", "a 😀__it__ b\n", after("a"), "az 😀__it__ b\n"],
  ])("%s", (_name, file, find, written) => {
    expect(typed(file, find)).toBe(written);
  });

  const table = "\n\n    | h    |   k |\n    |:-----|----:|\n    | y |   2 |\n";

  it("escapes only what is typed when it would read as syntax in a list", () => {
    expect(typed(`-   a b*${table}`, after("a "), "*")).toBe(`-   a \\*b*${table}`);
  });

  // The shortest cases the random and bounded checks are for, outside a list.
  it.each([
    ["in a paragraph", "a *b c\n", "b", "a *b\\* c\n"],
    ["in a heading", "## a *b c\n", "b", "## a *b\\* c\n"],
    ["in a quote", "> a *b c\n", "b", "> a *b\\* c\n"],
    ["in a table cell", "| h    |\n|:-----|\n| a *b |\n", "b", "| h    |\n|:-----|\n| a *b\\* |\n"],
  ])("escapes only what is typed when it would read as syntax %s", (_name, file, behind, written) => {
    expect(typed(file, after(behind), "*")).toBe(written);
  });

  it("escapes only the typed half of a pair the safe spelling escapes twice", () => {
    expect(typed("=*\n", startOf("paragraph"), "*")).toBe("\\*=*\n");
  });

  it("escapes a typed dollar sign that stands before an escaped character", () => {
    expect(typed("*$*a\n", startOf("paragraph"), "$")).toBe("\\$*$*a\n");
  });

  it.each([
    ["in a list", "-   "],
    ["in a paragraph", ""],
  ])("keeps the reference between two edits saved in turn %s", (_name, marker) => {
    const { doc, baseline } = open(`${marker}x a &copy; b y\n`);
    const type = (into: PmNode, behind: string, text: string) => {
      let at = 0;
      into.descendants((node, pos) => {
        at ||= after(behind)(node, pos) ?? 0;
      });
      return new Transform(into).insert(at, schema.text(text, into.resolve(at).marks())).doc;
    };
    const first = type(doc, "a", "z");
    const saved = serializeMarkdown(first, baseline);
    expect(saved.text).toBe(`${marker}x az &copy; b y\n`);
    expect(serializeMarkdown(type(first, "b", "w"), saved.baseline).text).toBe(`${marker}x az &copy; bw y\n`);
  });

  it("keeps an underscored run that a reference stands against", () => {
    expect(typed("x &#97;_it_ y\n", after("x"))).toBe("xz &#97;_it_ y\n");
  });

  it.each([
    ["an italic", "a _it_*more*\n", "a z*itmore*\n"],
    ["a strong", "a __it__**more**\n", "a z**itmore**\n"],
  ])("joins %s run to the one that touches it rather than reference the typed letter", (_name, file, written) => {
    expect(typed(file, after("a "))).toBe(written);
  });
});

/** A table aligned by hand, which the serializer would pad its own way. */
const aligned = (prefix: string) => ["| h    |   k |", "|:-----|----:|", "| y |   2 |"].map((line) => `${prefix}${line}\n`).join("");

describe("a block the edit did not touch keeps its bytes", () => {
  it.each([
    ["a table in a quote without a list", `> a\n>\n${aligned("> ")}`, `> az\n>\n${aligned("> ")}`],
    ["a table in a quote inside a quote", `> > a\n> >\n${aligned("> > ")}`, `> > az\n> >\n${aligned("> > ")}`],
  ])("typing above %s", (_name, file, written) => {
    expect(typed(file, after("a"))).toBe(written);
  });

  it.each([
    ["the formula above a heading tight under it", "$$\nx\n$$\n\n$$\nx\n$$\n## `a`\n", 1, "$$\nx\n$$\n## `a`\n"],
    ["a block above a list tight under it", "## h\n\na\nb\n\nc\n- d\n", 2, "## h\n\na\nb\n- d\n"],
    ["a block between two lists, which then take different markers", "1. a\n\n## a\n\n1.  b\n\n2.  c\n", 1, "1. a\n\n1)  b\n\n2)  c\n"],
    ["a block above an indented list, which then stands flush", ` - b\n\nx\n\n   - a\n\n${aligned("     ")}`, 1, ` - b\n\n* a\n\n${aligned("  ")}`],
    ["the code between a list and an image, which keeps a blank line", "- a\n\n```\nx\n```\n<img src=\"a.png\" />\n", 1, "- a\n\n<img src=\"a.png\" />\n"],
  ])("deleting %s", (_name, file, index, written) => {
    const { doc, baseline } = open(file);
    const edited = doc.copy(Fragment.from(doc.children.filter((_, at) => at !== index)));
    const saved = serializeMarkdown(edited, baseline).text;
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
    expect(saved).toBe(written);
  });
});
