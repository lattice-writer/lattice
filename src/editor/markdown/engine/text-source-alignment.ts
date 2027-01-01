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

/**
 * For a text run and the source it was written as (backslash escapes and
 * character references), the source offset of each position of the text;
 * null when the two do not line up that way.
 */
export function escapedOffsets(text: string, source: string): number[] | null {
  const offsets: number[] = [];
  let at = 0;
  for (let index = 0; index < text.length;) {
    offsets.push(at);
    const char = text[index]!;
    const reference = source[at] === "&" ? referenceAt(source, at) : null;
    if (reference && text.startsWith(reference.value, index)) {
      // A reference stands for its characters; positions inside them have no source of their own.
      for (let extra = 1; extra < reference.value.length; extra += 1) offsets.push(at);
      index += reference.value.length;
      at = reference.end;
    } else if (source[at] === char) {
      index += 1;
      at += 1;
    } else if (source[at] === "\\" && source[at + 1] === char) {
      index += 1;
      at += 2;
    } else {
      return null;
    }
  }
  offsets.push(at);
  return at === source.length ? offsets : null;
}

/**
 * The source offset of each position of `text`, at the first place from
 * `cursor` where its characters follow one another with nothing between them
 * but what `skips` allows before the character at `index`; null when there is
 * none. Each character takes the earliest source character that can spell it,
 * which loses no match as long as whatever was passed over to reach a later one
 * could be skipped too. Walked by hand: a pattern built from a whole text run
 * is too large to compile past about 30,000 characters.
 *
 * Only a `skippable` character is ever passed over, so a match reads the same
 * as `text` with all of those left out of both. One pass (Knuth-Morris-Pratt)
 * finds the places that do, and only they are walked: walking from every place
 * takes time in the square of a long run.
 */
function spacedOffsets(
  text: string,
  source: string,
  cursor: number,
  skippable: RegExp,
  spells: (char: string, at: number) => boolean,
  skips: (index: number, at: number) => boolean,
): number[] | null {
  const chars = Array.from(text);
  const walk = (start: number): number[] | null => {
    if (!spells(chars[0]!, start)) return null;
    const offsets: number[] = [];
    let at = start;
    let index = 0;
    for (const char of chars) {
      while (!spells(char, at)) {
        if (!skips(index, at)) return null;
        at += 1;
      }
      for (let unit = 0; unit < char.length; unit += 1) offsets.push(at + unit);
      at += char.length;
      index += char.length;
    }
    while (skips(index, at)) at += 1;
    offsets.push(at);
    return offsets;
  };
  const kept = text.split("").filter((unit) => !skippable.test(unit));
  if (!kept.length) {
    for (let start = cursor; start < source.length; start += 1) {
      const offsets = walk(start);
      if (offsets) return offsets;
    }
    return null;
  }
  /** For each prefix of `kept`, the length of its longest end that also starts it. */
  const fallback = [0];
  for (let index = 1, length = 0; index < kept.length; index += 1) {
    while (length && kept[index] !== kept[length]) length = fallback[length - 1]!;
    if (kept[index] === kept[length]) length += 1;
    fallback.push(length);
  }
  /** Where each unit kept from `source` stands. */
  const places: number[] = [];
  let matched = 0;
  for (let at = cursor; at < source.length; at += 1) {
    const unit = source[at]!;
    if (skippable.test(unit)) continue;
    places.push(at);
    while (matched && unit !== kept[matched]) matched = fallback[matched - 1]!;
    if (unit === kept[matched]) matched += 1;
    if (matched < kept.length) continue;
    const first = places[places.length - kept.length]!;
    // Text that opens with a skippable character may start ahead of the first kept one.
    let start = first;
    if (skippable.test(text[0]!)) while (start > cursor && skippable.test(source[start - 1]!)) start -= 1;
    for (; start <= first; start += 1) {
      const offsets = walk(start);
      if (offsets) return offsets;
    }
    matched = fallback[matched - 1]!;
  }
  return null;
}

const SPACE = /\s/;

/**
 * For text whose spaces the source may write as a line break and indentation
 * (a wrapped code span), the source offset of each position of the text,
 * found from `cursor`; null when it is not there that way.
 */
export function wrappedOffsets(text: string, source: string, cursor: number): number[] | null {
  return spacedOffsets(
    text,
    source,
    cursor,
    SPACE,
    (char, at) => (char === " " ? SPACE.test(source[at] ?? "") : source.startsWith(char, at)),
    (index, at) => text[index - 1] === " " && SPACE.test(source[at] ?? ""),
  );
}

/** What can split a nested run's text in the source: emphasis, strikethrough and highlight delimiters. */
const DELIMITER = /[*_~=]/;

/**
 * For text drawn as one run whose source splits it with delimiters
 * (`**by Friday **noon** at the latest**` is bold holding a bold "noon", one
 * bold run of text), the source offset of each position of the text, found from
 * `cursor`; null when it is not there that way.
 */
export function delimitedOffsets(text: string, source: string, cursor: number): number[] | null {
  return spacedOffsets(
    text,
    source,
    cursor,
    DELIMITER,
    (char, at) => source.startsWith(char, at),
    // Delimiters after the text belong to what follows it.
    (index, at) => index < text.length && DELIMITER.test(source[at] ?? ""),
  );
}

/** The character reference (`&amp;`, `&#35;`, `&#x1F600;`) starting at `at`, with what it stands for. */
function referenceAt(source: string, at: number): { value: string; end: number } | null {
  const match = /^&(?:#(\d{1,7})|#[xX]([0-9a-fA-F]{1,6})|([A-Za-z][A-Za-z0-9]{1,31}));/.exec(source.slice(at, at + 40));
  if (!match) return null;
  const [whole, decimal, hex, name] = match;
  let value: string | false;
  if (name) {
    value = decodeNamedCharacterReference(name);
  } else {
    const code = decimal ? Number(decimal) : Number.parseInt(hex!, 16);
    value = code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "\uFFFD";
  }
  return value ? { value, end: at + whole.length } : null;
}
