import { escapeRegExp } from "../../../lib/escape-regexp";
import { decodeNamedCharacterReference } from "decode-named-character-reference";
import { decodeNumericCharacterReference } from "micromark-util-decode-numeric-character-reference";

const ASCII_PUNCTUATION = /[!-/:-@[-`{-~]/;
const CHARACTER_REFERENCE = /^&(?:#([0-9]{1,7})|#[xX]([0-9a-fA-F]{1,6})|([A-Za-z][A-Za-z0-9]{0,31}));/;

/**
 * Map a text node's value back onto its source, line by line: which source
 * characters spelled each line of text. Container prefixes and the whitespace
 * a soft break swallows belong to no line. `null` when the two cannot be
 * aligned, in which case the text is written from its value.
 */
export function alignTextSource(value: string, source: string): string[] | null {
  const lines: string[] = [];
  let lineStart = 0;
  let i = 0;
  let j = 0;
  while (j < value.length) {
    const expected = value[j]!;
    if (expected === "\n") {
      const lineEnd = i;
      while (source[i] === " " || source[i] === "\t") i += 1;
      if (source[i] !== "\n") return null;
      lines.push(source.slice(lineStart, lineEnd));
      i += 1;
      const next = value[j + 1];
      while ((source[i] === " " || source[i] === "\t" || source[i] === ">") && source[i] !== next) i += 1;
      lineStart = i;
      j += 1;
      continue;
    }
    const current = source[i];
    if (current === "\\" && ASCII_PUNCTUATION.test(source[i + 1] ?? "") && source[i + 1] === expected) {
      i += 2;
      j += 1;
      continue;
    }
    if (current === "&") {
      const reference = source.slice(i).match(CHARACTER_REFERENCE);
      const decoded = reference && (
        reference[1] ? decodeNumericCharacterReference(reference[1], 10)
          : reference[2] ? decodeNumericCharacterReference(reference[2], 16)
            : decodeNamedCharacterReference(reference[3]!)
      );
      if (reference && typeof decoded === "string" && decoded && value.startsWith(decoded, j)) {
        i += reference[0].length;
        j += decoded.length;
        continue;
      }
    }
    if (current !== expected) return null;
    i += 1;
    j += 1;
  }
  if (i !== source.length) return null;
  lines.push(source.slice(lineStart, i));
  return lines;
}

/**
 * Where `text` is first spelled from `cursor` with any of its characters as a
 * hex reference, as the writer puts the letter beside a formatting run. A node
 * in the live editor does not carry that spelling until the file is read again.
 */
export function referencedSpelling(text: string, source: string, cursor: number): RegExpExecArray | null {
  // eslint-disable-next-line lingui/no-unlocalized-strings -- the start of a Markdown character reference
  if (!source.includes("&#x")) return null;
  const pattern = new RegExp(Array.from(text, (character) => (
    `(?:${escapeRegExp(character)}|&#x${character.codePointAt(0)!.toString(16).toUpperCase()};)`
  )).join(""), "g");
  pattern.lastIndex = cursor;
  return pattern.exec(source);
}
