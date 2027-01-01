/* eslint-disable lingui/no-unlocalized-strings -- the Markdown of test documents, never interface text */
import { Transform } from "@tiptap/pm/transform";
import { describe, expect, it } from "vitest";
import { engineSchema } from "./engine-schema";
import { semanticKey, serializeMarkdown } from "./markdown-document";
import { open } from "./roundtrip-untouched";

// Rules: a format added over a space beside a formatted run saves as a file that opens as the editor showed it, and a
// file whose last line is a tag opens the same with and without the final newline.
//
// Bounded checks: every combination of the spellings below, on the real reader and writer.

const schema = engineSchema();

const HOLDERS = [
  (line: string) => `${line}\n`,
  (line: string) => `- x\n\n  | h |\n  | - |\n  | ${line} |\n`,
  (line: string) => `> | h |\n> | - |\n> | ${line} |\n`,
];
const RUNS = ["_def_", "*def*", "**def**", "__def__", "~~def~~", "==def=="];
const TAILS = ["", " b", " **a**", " _a_"];
const LEADS = ["", "c "];
const MARKS = ["italic", "bold", "strike", "highlight"];

const ABOVE = ["- a", "1. a", "- [ ] a", "- a\n- b", "> a", "> - a", "a", "## a", "| h |\n| - |\n| b |", "```\nx\n```", "- a\n\n  b", "term[^1]\n\n[^1]: n"];
const TAGS = ['<img src="a.png" />', "<br>", "<b>", "<span>x</span>", "<div>x</div>", "</details>", '<iframe src="https://e.com/f"></iframe>'];

describe("saving and reopening beside formatted runs and tag lines", () => {
  it("opens as shown after a format is added over a space", () => {
    const failed: string[] = [];
    for (const holder of HOLDERS) for (const run of RUNS) for (const tail of TAILS) for (const lead of LEADS) {
      const { doc, baseline } = open(holder(`${lead}${run}${tail}`));
      const spaces: number[] = [];
      doc.descendants((node, pos) => {
        Array.from(node.text ?? "").forEach((character, index) => {
          if (character === " ") spaces.push(pos + index);
        });
      });
      // The space alone, with the character before it, and with the one after it.
      for (const at of spaces) for (const [from, to] of [[at, at + 1], [at - 1, at + 1], [at, at + 2]] as const) for (const mark of MARKS) {
        const edited = new Transform(doc).addMark(from, to, schema.marks[mark]!.create()).doc;
        const saved = serializeMarkdown(edited, baseline).text;
        if (semanticKey(open(saved).doc.children) !== semanticKey(edited.children)) failed.push(`${mark} ${from - at} ${JSON.stringify(saved)}`);
      }
    }
    expect(failed).toEqual([]);
  }, 60_000);

  it("opens the same with and without the final newline", () => {
    const failed = ABOVE.flatMap((above) => TAGS.flatMap((tag) => ["\n", "\n\n"].map((gap) => `${above}${gap}${tag}`)))
      .filter((file) => semanticKey(open(file).doc.children) !== semanticKey(open(`${file}\n`).doc.children));
    expect(failed).toEqual([]);
  });
});
