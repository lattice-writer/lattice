/**
 * Adding a list beside one the file holds leaves that one's bytes as they were,
 * over random files (spec R-RT-2). For a wide search, set LATTICE_ROUNDTRIP_RUNS
 * and LATTICE_ROUNDTRIP_SEED.
 */
import { Transform } from "@tiptap/pm/transform";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { adoptNodes, semanticKey, serializeMarkdown } from "./markdown-document";
import { markdownFile, TYPED } from "./roundtrip-random-cases";
import { open } from "./roundtrip-untouched";

const schema = engineSchema();
const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

/** A list of one item holding `text`, as typing a new one makes it. */
const typedList = (type: "bulletList" | "orderedList", text: string) => (
  schema.nodes[type]!.create(null, schema.nodes.listItem!.create(null, schema.nodes.paragraph!.create(null, schema.text(text))))
);

/** A loose list of two like items right under another block: its blank line must not pair with the writer's own. */
const looseTwins = fc.tuple(
  fc.constantFrom("---\ntitle: x\n---", "+++", "$$\nx\n$$", "> q"),
  fc.constantFrom("- ", "* ", "1. ", "- [ ] "),
  fc.constantFrom("", "  "),
  fc.constantFrom("a", "$x$+$y$"),
).map(([above, marker, indent, text]) => `${above}\n${indent}${marker}${text}\n\n${indent}${marker}${text}\n`);

describe("adding a list", () => {
  it("keeps the file's bytes when a list is added below its last list", () => {
    fc.assert(fc.property(markdownFile, fc.constantFrom("bulletList", "orderedList"), (file, type) => {
      const { doc, baseline } = open(file);
      fc.pre(/List$/.test(doc.lastChild!.type.name));
      const edited = new Transform(doc).insert(doc.content.size, typedList(type, TYPED)).doc;
      const saved = serializeMarkdown(edited, baseline).text;
      const context = `\nfile:  ${JSON.stringify(file)}\nsaved: ${JSON.stringify(saved)}\n`;
      expect(semanticKey(open(saved).doc.children), context).toBe(semanticKey(edited.children));
      expect(saved.startsWith(file.replace(/(\r?\n)+$/, "")), context).toBe(true);
    }), { seed: SEED, numRuns: RUNS || 600 });
  }, RUNS ? 3_600_000 : 60_000);

  const table = (by: string) => ["| h    |   k |", "|:-----|----:|", "| y |   2 |"].map((row) => `${by}${row}\n`).join("");
  it.each([
    ["holding a table indented past its text", `-   a\n\n${table("      ")}`, "\n* z\n"],
    ["indented as a whole", `  -   a\n\n${table("      ")}`, "\n* z\n"],
    ["inside a wider item", `-   o\n\n    - a\n\n${table("        ")}`, "\n    * z\n"],
    ["in a quote", `> -   a\n>\n${table(">       ")}`, ">\n> * z\n"],
  ])("keeps a list %s when a list is added after it", (_name, file, added) => {
    const { doc, baseline } = open(file);
    let at = -1;
    let tables = 0;
    doc.descendants((node, pos) => {
      if (node.type.name === "table") tables += 1;
      if (at < 0 && node.type.name === "bulletList" && node.textContent.startsWith("a")) at = pos + node.nodeSize;
    });
    expect(tables).toBe(1);
    const edited = new Transform(doc).insert(at, typedList("bulletList", "z")).doc;
    const saved = serializeMarkdown(edited, baseline).text;
    expect(saved).toBe(file + added);
    expect(semanticKey(open(saved).doc.children)).toBe(semanticKey(edited.children));
  });

  it("keeps the file's bytes when a list is added above one of its lists", () => {
    const quote = (text: string) => text.replace(/^(?=.)/gm, "> ");
    const footnote = (text: string) => `t[^1]\n\n[^1]: n\n\n${text.replace(/^(?=.)/gm, "    ")}`;
    // A quote below a list, which a holder puts inside a footnote or another quote.
    const underList = (text: string) => `1. **a**\n\n${quote(text)}`;
    const held = fc.constantFrom(
      (text: string) => text,
      quote,
      footnote,
      (text: string) => quote(underList(text)),
      (text: string) => footnote(underList(text)),
    );
    const types = fc.constantFrom("bulletList", "orderedList");
    const body = fc.oneof({ weight: 9, arbitrary: markdownFile }, { weight: 1, arbitrary: looseTwins });
    fc.assert(fc.property(body, held, types, fc.nat(100), (body, holder, type, pick) => {
      const file = holder(body.replace(/\r\n/g, "\n"));
      const { doc, baseline } = open(file);
      // Above a list that no other list stands over, outside any list item.
      const spots: number[] = [];
      doc.descendants((node, pos) => {
        const $pos = doc.resolve(pos);
        if (/List$/.test(node.type.name) && !/List$/.test($pos.nodeBefore?.type.name ?? "") && !/Item$/.test($pos.parent.type.name)) spots.push(pos);
      });
      fc.pre(spots.length > 0);
      const edited = new Transform(doc).insert(spots[pick % spots.length]!, typedList(type, TYPED)).doc;
      const saved = serializeMarkdown(edited, baseline).text;
      const context = `\nfile:  ${JSON.stringify(file)}\nsaved: ${JSON.stringify(saved)}\n`;
      expect(semanticKey(open(saved).doc.children), context).toBe(semanticKey(edited.children));
      // One insertion: every byte of the file is still there, before it or after it.
      let before = 0;
      while (before < file.length && saved[before] === file[before]) before += 1;
      let after = 0;
      while (after < file.length - before && saved[saved.length - 1 - after] === file[file.length - 1 - after]) after += 1;
      expect(before + after, context).toBe(file.length);

      // The next save starts from this one: one more letter typed in the new list changes only that.
      let typed = -1;
      edited.descendants((node, pos) => {
        if (node.isTextblock && node.textContent === TYPED) typed = pos + node.nodeSize - 1;
      });
      const next = serializeMarkdown(edited, baseline).baseline;
      const more = new Transform(edited).insert(typed, schema.text("z")).doc;
      expect(serializeMarkdown(more, adoptNodes(next, edited)).text, context).toBe(saved.replace(TYPED, `${TYPED}z`));
    }), { seed: SEED, numRuns: RUNS || 600 });
  }, RUNS ? 3_600_000 : 60_000);

  it.each([
    ["an indented list", "  - a\n  - b\n", "  * qzj\n\n  - a\n  - b\n"],
    ["an indented list and its table", `  - a\n\n${table("    ")}`, `  * qzj\n\n  - a\n\n${table("    ")}`],
    ["a loose list in a quote", "> - a\n>\n> - a\n", "> * qzj\n>\n> - a\n>\n> - a\n"],
    ["a numbered list in a quote", "> 1. a\n>\n> 2. a\n", "> 1) qzj\n>\n> 1. a\n>\n> 2. a\n"],
    ["a numbered list in a quote below a list in a footnote", "t[^1]\n\n[^1]: n\n\n    1. **a**\n\n    > 1. a\n    >\n    > 2. a\n", "t[^1]\n\n[^1]: n\n\n    1. **a**\n\n    > 1) qzj\n    >\n    > 1. a\n    >\n    > 2. a\n"],
    ["a list in a footnote", "t[^1]\n\n[^1]: n\n\n    -   _a_\n", "t[^1]\n\n[^1]: n\n\n    * qzj\n\n    -   _a_\n"],
    ["a loose list right under a heading in a footnote", "t[^1]\n\n[^1]: n\n\n    ---\n    title: x\n    ---\n    - $x$+$y$\n\n    - $x$+$y$\n", "t[^1]\n\n[^1]: n\n\n    ---\n    title: x\n    ---\n    * qzj\n\n    - $x$+$y$\n\n    - $x$+$y$\n"],
    ["a quote and the task list right under it in a footnote", "t[^1]\n\n[^1]: n\n\n\n    > -   a\n      - [ ] a\n", "t[^1]\n\n[^1]: n\n\n\n    > * qzj\n    >\n    > -   a\n      - [ ] a\n"],
  ])("adds a list above %s without rewriting it", (name, file, written) => {
    const { doc, baseline } = open(file);
    let at = -1;
    doc.descendants((node, pos) => {
      // The quoted list, where there is one below a list.
      if ((at < 0 || name.includes("below a list")) && /List$/.test(node.type.name)) at = pos;
    });
    const edited = new Transform(doc).insert(at, typedList(written.includes("1) ") ? "orderedList" : "bulletList", TYPED)).doc;
    const saved = serializeMarkdown(edited, baseline);
    expect(saved.text).toBe(written);
    // The next save starts from this one.
    let typed = -1;
    edited.descendants((node, pos) => {
      if (node.isTextblock && node.textContent === TYPED) typed = pos + node.nodeSize - 1;
    });
    const more = new Transform(edited).insert(typed, schema.text("z")).doc;
    expect(serializeMarkdown(more, adoptNodes(saved.baseline, edited)).text).toBe(written.replace(TYPED, `${TYPED}z`));
  });
});
