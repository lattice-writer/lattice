/**
 * Typing in the code block of a list inside a quote keeps every byte outside
 * that code block, over every shape below.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown } from "./markdown-document";

const schema = engineSchema();

const indented = (text: string, by: string) => text.split("\n").map((line) => (line ? by + line : line)).join("\n");
const quoted = (text: string) => text.split("\n").map((line) => (line ? `> ${line}` : ">")).join("\n");
const HOLDERS = [
  ["a quote", quoted],
  ["two quotes", (text: string) => quoted(quoted(text))],
  ["a quote in a list", (text: string) => `- o\n\n${indented(quoted(text), "  ")}`],
] as const;
const TABLE = "| h    |   k |\n|:-----|----:|\n| y |   2 |";

function open(text: string) {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(opened.unavailable);
  return opened;
}

describe("typing in a code block of a quoted list", () => {
  it.each(HOLDERS)("keeps the bytes around it in %s", (_name, held) => {
    for (const marker of ["- ", "-   ", "1.  ", "- [ ] "]) {
      const by = " ".repeat(marker === "- [ ] " ? 2 : marker.length);
      for (const code of ["", "\n", "x\n", "x\n\n"]) for (const below of ["", TABLE]) {
        const body = `${marker}a\n\n${indented(`\`\`\`\n${code}\`\`\``, by)}${below && `\n\n${indented(below, by)}`}`;
        const file = `${held(body)}\n`;
        const { doc, baseline } = open(file);
        let start = -1;
        let size = 0;
        doc.descendants((node, pos) => {
          if (node.type.name === "codeBlock") [start, size] = [pos + 1, node.content.size];
        });
        const opening = file.indexOf("\n", file.indexOf("```")) + 1;
        const closing = file.lastIndexOf("\n", file.lastIndexOf("```")) + 1;
        for (const [at, typed] of [[0, "z"], [size, "z"], [0, "  z"], [size, "\nz"], [0, "z\n"]] as const) {
          const edited = new Transform(doc).insert(start + at, schema.text(typed)).doc;
          const saved = serializeMarkdown(edited, baseline).text;
          const context = JSON.stringify({ file, typed, at, saved });
          expect(saved.slice(0, opening), context).toBe(file.slice(0, opening));
          expect(saved.slice(closing - file.length), context).toBe(file.slice(closing));
          expect(semanticKey(open(saved).doc.children), context).toBe(semanticKey(edited.children));
        }
      }
    }
  });
});
