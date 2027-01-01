/**
 * Every case up to a bound of two things a save must not change on reopening:
 * dividers left at the start of a file, and text holding runs of `=`.
 */
/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { Fragment, type Node as PmNode } from "@tiptap/pm/model";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { openMarkdown, semanticKey, serializeMarkdown, type OpenedMarkdown } from "./markdown-document";

const schema = engineSchema();
const open = (text: string) => openMarkdown(text, schema) as OpenedMarkdown;

/** Every sequence of 1 to `length` of `alphabet`. */
function upTo<Item>(alphabet: readonly Item[], length: number): Item[][] {
  let last: Item[][] = [[]];
  return Array.from({ length }, () => (last = last.flatMap((head) => alphabet.map((item) => [...head, item])))).flat();
}

/** What reopening `doc`, once saved, shows differently: the saved file, or null. */
function changed(doc: PmNode, baseline: OpenedMarkdown["baseline"], shown: (doc: PmNode) => string): string | null {
  const saved = serializeMarkdown(doc, baseline).text;
  return shown(open(saved).doc) === shown(doc) ? null : saved;
}

/** What each character of the first paragraph is formatted as. */
function formatted(doc: PmNode): string {
  const result: string[] = [];
  doc.child(0).forEach((child) => {
    const marks = child.marks.map((mark) => mark.type.name).filter((name) => name !== "latticeSource").sort();
    for (const character of child.text ?? "") result.push(`${character} ${marks.join(" ")}`);
  });
  return `${doc.childCount}|${result.join("|")}`;
}

describe("a saved file reopens as the editor showed it", () => {
  it("with any 4 blocks of dividers and text left after the first block is deleted", () => {
    const failed = upTo(["---", " ---", "***", "+++", "x", "- b"], 4).flatMap((blocks) => {
      const { doc, baseline } = open(`a\n\n${blocks.join("\n\n")}\n`);
      const saved = changed(doc.copy(Fragment.from(doc.children.slice(1))), baseline, (shown) => semanticKey(shown.children));
      return saved === null ? [] : [saved];
    });
    expect(failed.slice(0, 5)).toEqual([]);
  }, 60_000);

  it("with any text of up to 6 of `=`, `*` and a letter, plain or highlighted", () => {
    const empty = open("x\n");
    const failed = upTo(["=", "*", "a"], 6).flatMap((characters) => (
      [[], ["highlight"], ["highlight", "bold"], ["highlight", "italic"]].flatMap((formats) => {
        const marks = formats.map((name) => schema.marks[name]!.create());
        const paragraph = schema.nodes.paragraph!.create(null, [schema.text("x"), schema.text(characters.join(""), marks), schema.text("y")]);
        const saved = changed(empty.doc.copy(Fragment.from(paragraph)), empty.baseline, formatted);
        return saved === null ? [] : [saved];
      })
    ));
    expect(failed.slice(0, 5)).toEqual([]);
  }, 60_000);
});
