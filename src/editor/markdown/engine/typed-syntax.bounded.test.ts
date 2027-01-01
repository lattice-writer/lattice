/**
 * Typing a syntax character outside a list adds that character, escaped only
 * where it has to be, and no other byte (spec, "Typed syntax escapes only
 * what was typed"): every line up to a bound, typed into at every place.
 */
import { describe, expect, it } from "vitest";
import { DELIMITERS, saveTyped, WRAPPERS } from "./typed-syntax-test-utils";

/** Every line of 1 to `length` characters over a letter, a space and `delimiter`. */
function lines(delimiter: string, length: number): string[] {
  let last = [""];
  return Array.from({ length }, () => (last = last.flatMap((line) => ["a", " ", delimiter].map((next) => line + next)))).flat();
}

describe("typing a syntax character beside another", () => {
  it.each(WRAPPERS.map(([open, close], index) => ({ open, close, length: index ? 3 : 5 })))(
    "adds only what is typed, lines to $length in $open",
    ({ open, close, length }) => {
      const wrong: string[] = [];
      let cases = 0;
      for (const delimiter of DELIMITERS) {
        for (const line of lines(delimiter, length)) {
          for (let offset = 0; offset <= line.length; offset += 1) {
            const result = saveTyped(`${open}${line}${close}`, open.length, line, offset, delimiter);
            if (!result) continue;
            cases += 1;
            if (!result.expected.includes(result.saved)) wrong.push(`${JSON.stringify(line)} at ${offset}: ${JSON.stringify(result.saved)}`);
          }
        }
      }
      expect(cases).toBeGreaterThan(100);
      expect(wrong.slice(0, 20), `${wrong.length} of ${cases}`).toEqual([]);
    },
    120_000,
  );
});
