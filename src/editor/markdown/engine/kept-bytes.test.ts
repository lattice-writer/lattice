/**
 * Typing changes the bytes the edit needs and no others (spec, "An edit in a
 * list keeps the list's bytes"), in the shapes where reading back as the editor
 * shows is not enough to tell.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import type { Node as PmNode } from "@tiptap/pm/model";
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

/** `file` saved with `z` typed at the first place `find` gives. */
function typed(file: string, find: (node: PmNode, pos: number) => number | null): string {
  const { doc, baseline } = open(file);
  let at: number | null = null;
  doc.descendants((node, pos) => {
    at ??= find(node, pos);
  });
  const edited = new Transform(doc).insert(at!, schema.text("z", doc.resolve(at!).marks())).doc;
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

  it.each([
    ["italic", "a _it_*more*\n", "a z*itmore*\n"],
    ["strong", "a __it__**more**\n", "a z**itmore**\n"],
  ])("joins an %s run to the one that touches it rather than reference the typed letter", (_name, file, written) => {
    expect(typed(file, after("a "))).toBe(written);
  });
});
