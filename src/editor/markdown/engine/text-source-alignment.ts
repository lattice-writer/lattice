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
 * Searches `source` for text spelled with hex references for some of its
 * characters, as the writer puts the letter beside a formatting run: a node in
 * the live editor does not carry that spelling until the file is read again.
 * A search answers for text that starts from `cursor` and before `end`. The
 * references are decoded once, so a long block is not rescanned from every
 * place in it.
 */
export function referenceSearch(source: string): (text: string, cursor: number, end: number) => { from: number; to: number; offsets: number[] } | null {
  // eslint-disable-next-line lingui/no-unlocalized-strings -- the start of a Markdown character reference
  if (!source.includes("&#x")) return () => null;
  let decoded = "";
  /** Where each unit of `decoded` starts in `source`, then the end of `source`. */
  const starts: number[] = [];
  let copied = 0;
  const copy = (to: number) => {
    decoded += source.slice(copied, to);
    for (; copied < to; copied += 1) starts.push(copied);
  };
  for (const reference of source.matchAll(/&#x([0-9A-F]{1,6});/g)) {
    copy(reference.index);
    const character = decodeNumericCharacterReference(reference[1]!, 16);
    decoded += character;
    for (let unit = 0; unit < character.length; unit += 1) starts.push(reference.index);
    copied += reference[0].length;
  }
  copy(source.length);
  starts.push(source.length);
  return (text, cursor, end) => {
    let low = 0;
    let high = decoded.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (starts[middle]! < cursor) low = middle + 1;
      else high = middle;
    }
    const index = decoded.indexOf(text, low);
    if (index < 0 || starts[index]! >= end) return null;
    const offsets = starts.slice(index, index + text.length + 1);
    return { from: offsets[0]!, to: offsets[text.length]!, offsets };
  };
}
