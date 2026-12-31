/**
 * A list written behind a leading indent at the start of a file stays nested
 * after an edit is saved and read back (spec R-RT-12).
 */
import { Fragment, Slice, type Node as PmNode } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

const schema = engineSchema();

function open(text: string): OpenedMarkdown {
  const opened = openMarkdown(text, schema);
  if ("unavailable" in opened) throw new Error(`unavailable: ${opened.unavailable}`);
  return opened;
}

/** Type "new " before the first text reading "a". */
function retype(doc: PmNode): PmNode {
  let at = -1;
  doc.descendants((node, pos) => {
    if (at < 0 && node.isText && node.text === "a") at = pos;
    return at < 0;
  });
  if (at < 0) throw new Error("no such text");
  return doc.replace(at, at, new Slice(Fragment.from(schema.text("new ")), 0, 0));
}

/** Open `text`, delete its first block and save, as a person does before editing on. */
function withoutFirstBlock(text: string) {
  const { doc, baseline } = open(text);
  const removed = doc.copy(doc.content.cut(doc.firstChild!.nodeSize));
  const saved = serializeMarkdown(removed, baseline);
  return { doc: removed, baseline: saved.baseline, text: saved.text };
}

describe("an indented list at the start of a file", () => {
  it("keeps a nested item nested when the parent's text changes", () => {
    const { doc, baseline } = open("  - a\n    - b\n");
    const next = retype(doc);
    const written = serializeMarkdown(next, baseline).text;
    expect(written).toBe("- new a\n  - b\n");
    expect(semanticKey(open(written).doc.children)).toBe(semanticKey(next.children));
  });

  it("keeps a nested item nested when editing after the paragraph above was removed and saved", () => {
    const { doc, baseline, text } = withoutFirstBlock("Intro\n\n  - a\n    - b\n");
    expect(text).toBe("  - a\n    - b\n");
    const next = retype(doc);
    const written = serializeMarkdown(next, baseline).text;
    expect(written).toBe("- new a\n  - b\n");
    expect(semanticKey(open(written).doc.children)).toBe(semanticKey(next.children));
  });

  // A list the editor shows as source keeps its own later indents, so it needs the first one too.
  it.each(["", "Intro\n\n"])("keeps a sibling a sibling in a list shown as source, after %j", (above) => {
    const { doc, baseline } = open(`${above}  - Title\n    ---\n  - b\n`);
    let end = -1;
    doc.descendants((node, pos) => {
      if (end < 0 && node.isText && node.text!.includes("Title")) end = pos + node.text!.indexOf("Title") + "Title".length;
      return end < 0;
    });
    const next = doc.replace(end, end, new Slice(Fragment.from(schema.text("s")), 0, 0));
    expect(serializeMarkdown(next, baseline).text).toBe(`${above}  - Titles\n    ---\n  - b\n`);
  });

  // Bounded check: a list shown as source keeps its lines when it, the paragraph above it, or both change before a save.
  const sourceCases = ["", " ", "  ", "   "].flatMap((indent) => ["-", "1."].flatMap(
    (marker) => ["the paragraph above", "the list", "both"].map((edited) => ({ indent: indent.length, marker, edited })),
  ));

  it.each(sourceCases)("keeps the lines of a list shown as source: indent $indent, marker $marker, editing $edited", ({ indent, marker, edited }) => {
    const lead = " ".repeat(indent);
    const written = (above: string, title: string) =>
      `${above}\n\n${lead}${marker} ${title}\n${lead}${" ".repeat(marker.length + 1)}---\n${lead}${marker} b\n`;
    const { doc, baseline } = open(written("Intro", "Title"));
    expect(doc.lastChild!.type.name).toBe("latticeRawBlock");
    let next = doc;
    const type = (after: string) => {
      let end = -1;
      next.descendants((node, pos) => {
        if (end < 0 && node.isText && node.text!.includes(after)) end = pos + node.text!.indexOf(after) + after.length;
        return end < 0;
      });
      next = next.replace(end, end, new Slice(Fragment.from(schema.text("s")), 0, 0));
    };
    if (edited !== "the list") type("Intro");
    if (edited !== "the paragraph above") type("Title");
    const saved = serializeMarkdown(next, baseline);
    expect(saved.text).toBe(written(edited === "the list" ? "Intro" : "Intros", edited === "the paragraph above" ? "Title" : "Titles"));
    expect(semanticKey(open(saved.text).doc.children)).toBe(semanticKey(next.children));
  });

  // Bounded check (LATT-1243: a list shown as source keeps its level when the list above it is edited). The list
  // above has two spaces after its marker, so it holds less once written with one.
  it.each([
    ["ordered, indent 3", ["1.  a"], "   ", "-", ["1.  as"]],
    ["ordered, indent 2", ["1.  a"], "  ", "-", ["1. as"]],
    ["bullet, indent 2", ["-  a"], "  ", "1.", ["-  as"]],
    ["bullet, indent 1", ["-  a"], " ", "1.", ["- as"]],
    ["parenthesis, indent 3", ["1)  a"], "   ", "-", ["1)  as"]],
    ["task, indent 2", ["-  [ ] a"], "  ", "1.", ["-  [ ] as"]],
    ["only the last item, with a second paragraph", ["1.  a", "2.  b", "", "    c"], "   ", "-", ["1. as", "2.  b", "", "    c"]],
  ])("keeps a list shown as source beside the edited list above it: %s", (_name, above, lead, marker, saved) => {
    const source = (title: string) => `${lead}${marker} ${title}\n${lead}${" ".repeat(marker.length + 1)}---\n${lead}${marker} b\n`;
    const { doc, baseline } = open(`${above.join("\n")}\n\n${source("Title")}`);
    expect(doc.lastChild!.type.name).toBe("latticeRawBlock");
    for (const both of [false, true]) {
      const type = (target: PmNode, after: string) => {
        let end = -1;
        target.descendants((node, pos) => {
          if (end < 0 && node.isText && node.text!.startsWith(after)) end = pos + after.length;
          return end < 0;
        });
        return target.replace(end, end, new Slice(Fragment.from(schema.text("s")), 0, 0));
      };
      let next = type(doc, "a");
      if (both) {
        let end = -1;
        next.descendants((node, pos) => {
          if (end < 0 && node.isText && node.text!.includes("Title")) end = pos + node.text!.indexOf("Title") + "Title".length;
          return end < 0;
        });
        next = next.replace(end, end, new Slice(Fragment.from(schema.text("s")), 0, 0));
      }
      const written = serializeMarkdown(next, baseline);
      expect(written.text).toBe(`${saved.join("\n")}\n\n${source(both ? "Titles" : "Title")}`);
      expect(semanticKey(open(written.text).doc.children)).toBe(semanticKey(next.children));
    }
  });

  // Bounded check: the indent typed in a source block stays when the edit leaves a plain list (R-ELIG-5).
  const table = "| a    | b |\n| ---- | - |\n| 1    | 2 |\n\n";
  const plainCases = [" ", "  ", "   "].flatMap((indent) => ["-", "1."].flatMap(
    (marker) => ["", table].map((above) => ({ indent: indent.length, marker, above })),
  ));

  it.each(plainCases)("keeps siblings when a source list becomes a plain one: indent $indent, marker $marker, after $above", ({ indent, marker, above }) => {
    const lead = " ".repeat(indent);
    const underline = `\n${lead}${" ".repeat(marker.length + 1)}---`;
    const { doc, baseline } = open(`${above}${lead}${marker} Title${underline}\n${lead}${marker} b\n`);
    let from = -1;
    doc.descendants((node, pos) => {
      if (from < 0 && node.isText && node.text!.includes(underline)) from = pos + node.text!.indexOf(underline);
      return from < 0;
    });
    const next = doc.replace(from, from + underline.length, Slice.empty);
    const expected = `${above}${lead}${marker} Title\n${lead}${marker} b\n`;
    const saved = serializeMarkdown(next, baseline);
    expect(saved.text).toBe(expected);
    expect(serializeMarkdown(next, saved.baseline).text).toBe(expected);
  });

  // Bounded check: every indent CommonMark allows before a list, with each kind of thing an item can hold.
  const holds = { nothing: [], "a nested item": ["- b"], "a second paragraph": ["", "b"], "a code block": ["```", "b", "```"] };
  const cases = ["", " ", "  ", "   "].flatMap((indent) => ["-", "1."].flatMap((marker) => Object.entries(holds).flatMap(
    ([held, lines]) => ["", "Intro\n\n"].map((above) => ({ indent: indent.length, marker, held, lines, above })),
  )));

  it.each(cases)("reads back as shown: indent $indent, marker $marker, holding $held, above $above", ({ indent, marker, lines, above }) => {
    const lead = " ".repeat(indent);
    const inside = lead + " ".repeat(marker.length + 1);
    const source = `${above}${[`${lead}${marker} a`, ...lines.map((line) => (line ? inside + line : ""))].join("\n")}\n`;
    const { doc, baseline } = above ? withoutFirstBlock(source) : open(source);
    const next = retype(doc);
    const written = serializeMarkdown(next, baseline);
    expect(written.verified).toBe(true);
    expect(semanticKey(open(written.text).doc.children)).toBe(semanticKey(next.children));
  });
});
