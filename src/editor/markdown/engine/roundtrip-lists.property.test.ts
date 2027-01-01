/**
 * Adding a list beside one the file holds leaves that one's bytes as they were,
 * over random files (spec R-RT-2). For a wide search, set LATTICE_ROUNDTRIP_RUNS
 * and LATTICE_ROUNDTRIP_SEED.
 */
import { Transform } from "@tiptap/pm/transform";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { semanticKey, serializeMarkdown } from "./markdown-document";
import { markdownFile, TYPED } from "./roundtrip-random-cases";
import { open } from "./roundtrip-untouched";

const schema = engineSchema();
const RUNS = Number(process.env.LATTICE_ROUNDTRIP_RUNS ?? 0);
const SEED = Number(process.env.LATTICE_ROUNDTRIP_SEED ?? 1);

/** A list of one item holding `text`, as typing a new one makes it. */
const typedList = (type: "bulletList" | "orderedList", text: string) => (
  schema.nodes[type]!.create(null, schema.nodes.listItem!.create(null, schema.nodes.paragraph!.create(null, schema.text(text))))
);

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
});
