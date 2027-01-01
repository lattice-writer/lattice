/**
 * The search for a text run that the source wraps or splits with delimiters
 * finds the first place it stands, or nothing, as a pattern saying so does.
 * Every short text, source and cursor is run. A text is one line, as the source
 * map passes it, while a source may break anywhere.
 */
import { describe, expect, it } from "vitest";
import { delimitedOffsets, wrappedOffsets } from "./text-source-alignment";

const words = (alphabet: string[], length: number): string[] =>
  length ? ["", ...words(alphabet, length - 1).flatMap((word) => alphabet.map((unit) => unit + word))] : [""];

const literal = (unit: string) => unit.replace("*", "\\*");

/** Each unit of the text in its own group, then the place after what follows it. */
const patterns = {
  wrapped: (text: string) => {
    const units = text.split("");
    const parts = units.map((unit, index) => `${units[index - 1] === " " ? "\\s*?" : ""}(${unit === " " ? "\\s" : literal(unit)})`);
    return `${parts.join("")}${text.endsWith(" ") ? "\\s*" : ""}()`;
  },
  delimited: (text: string) => `${text.split("").map((unit, index) => `${index ? "[*_~=]*?" : ""}(${literal(unit)})`).join("")}()`,
};

const search = { wrapped: wrappedOffsets, delimited: delimitedOffsets };

describe("finding a wrapped or delimiter-split run", () => {
  it.each([
    ["wrapped", ["a", " ", "\n", "*"], 3, 6],
    ["wrapped", ["a", "b", " "], 4, 7],
    ["delimited", ["a", " ", "*"], 3, 7],
    ["delimited", ["a", "b", "*"], 4, 7],
  ] as const)("agrees with a pattern: %s over %j", (kind, alphabet, textLength, sourceLength) => {
    const sources = new Set(words([...alphabet], sourceLength));
    const wrong: unknown[] = [];
    for (const text of new Set(words(alphabet.filter((unit) => unit !== "\n"), textLength))) {
      if (!text) continue;
      const pattern = new RegExp(patterns[kind](text), "dg");
      for (const source of sources) {
        for (let cursor = 0; cursor <= source.length; cursor += 1) {
          pattern.lastIndex = cursor;
          const match = pattern.exec(source);
          const expected = match ? match.indices!.slice(1).map((range) => range![0]) : null;
          const found = search[kind](text, source, cursor);
          if (String(found) !== String(expected)) wrong.push({ text, source, cursor, found, expected });
          if (wrong.length) break;
        }
        if (wrong.length) break;
      }
      if (wrong.length) break;
    }
    expect(wrong).toEqual([]);
  }, 60_000);
});
