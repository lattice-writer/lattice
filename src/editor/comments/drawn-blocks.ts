/**
 * Pictures and HTML pages in Markdown, as a note on one of them finds it
 * again after its source changed. `src-tauri/lattice-mcp/src/drawn.rs` is the
 * same rules for the agent's tools: the two must give the same answer on every
 * text, or an agent edits another picture than the one the writer sees marked.
 */

import { COMMENT_CONTEXT } from "./editor-comment-data";

/**
 * `rest` is what the block says besides its file, read rather than as written,
 * so that the editor writing it anew under another file leaves it equal.
 */
export type DrawnBlock = { from: number; to: number; kind: "picture" | "page"; file: string; rest: string };

const SPACE = /[ \t\n\r\f]/;

const ENTITY = /&(?:(amp|lt|gt|quot|apos)|#([0-9]{1,7})|#[xX]([0-9a-fA-F]{1,6}));/g;
const NAMED: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'" };

const decodeEntities = (value: string) => value.replace(ENTITY, (whole, name?: string, decimal?: string, hex?: string) => {
  if (name) return NAMED[name]!;
  const code = decimal ? Number(decimal) : Number.parseInt(hex!, 16);
  return code > 0 && code <= 0x10ffff && (code < 0xd800 || code > 0xdfff) ? String.fromCodePoint(code) : whole;
});

const skipSpace = (text: string, at: number) => {
  while (at < text.length && SPACE.test(text[at]!)) at += 1;
  return at;
};

const unescaped = (value: string) => decodeEntities(value.replace(/\\([!-/:-@[-`{-~])/g, "$1"));

/**
 * Alt text without its inline marks: the editor keeps only the words of one, so
 * `*loss* $x^2$` comes back as `loss x^2` when it writes the picture anew.
 */
const words = (alt: string) => alt.replace(/\]\([^)]*\)|[*_`~$[\]]/g, "");

/** What a picture can say besides its file, in every way it is written. */
const PICTURE_SAYS = ["alt", "title", "width", "align"];

/** `![alt](destination "title")` at `from`. */
function markdownImage(text: string, from: number): DrawnBlock | null {
  let at = from + 2;
  for (let depth = 0; ; at += 1) {
    const char = text[at];
    if (char === undefined || (char === "\n" && text[at + 1] === "\n")) return null;
    if (char === "\\") at += 1;
    else if (char === "[") depth += 1;
    else if (char === "]") {
      if (depth === 0) break;
      depth -= 1;
    }
  }
  if (text[at + 1] !== "(") return null;
  const alt = unescaped(text.slice(from + 2, at));
  let title = "";
  at = skipSpace(text, at + 2);
  let destination: string;
  if (text[at] === "<") {
    const close = text.indexOf(">", at + 1);
    if (close < 0 || text.slice(at, close).includes("\n")) return null;
    destination = text.slice(at + 1, close);
    at = close + 1;
  } else {
    const start = at;
    for (let depth = 0; at < text.length; at += 1) {
      const char = text[at]!;
      if (char === "\\") at += 1;
      else if (SPACE.test(char) || (char === ")" && depth === 0)) break;
      else if (char === "(") depth += 1;
      else if (char === ")") depth -= 1;
    }
    destination = text.slice(start, at);
  }
  at = skipSpace(text, at);
  const open = text[at];
  if (open === "\"" || open === "'" || open === "(") {
    const close = open === "(" ? ")" : open;
    const start = at + 1;
    for (at += 1; at < text.length && text[at] !== close; at += 1) if (text[at] === "\\") at += 1;
    title = unescaped(text.slice(start, at));
    at = skipSpace(text, at + 1);
  }
  if (text[at] !== ")") return null;
  return { from, to: at + 1, kind: "picture", file: unescaped(destination), rest: [words(alt), title, "", ""].join("\0") };
}

/** The opening tag at `from`, whose name ends at `at`: where it ends and what its attributes say. */
function openTag(text: string, at: number): { to: number; attributes: Map<string, string> } | null {
  const attributes = new Map<string, string>();
  for (;;) {
    at = skipSpace(text, at);
    const char = text[at];
    if (char === undefined || char === "<") return null;
    if (char === ">") return { to: at + 1, attributes };
    if (char === "/") {
      at += 1;
      continue;
    }
    const start = at;
    for (at += 1; at < text.length && !SPACE.test(text[at]!) && !"=/>".includes(text[at]!); at += 1);
    const name = text.slice(start, at).toLowerCase();
    let value = "";
    const equals = skipSpace(text, at);
    if (text[equals] === "=") {
      at = skipSpace(text, equals + 1);
      const quote = text[at];
      if (quote === "\"" || quote === "'") {
        const close = text.indexOf(quote, at + 1);
        if (close < 0) return null;
        value = text.slice(at + 1, close);
        at = close + 1;
      } else {
        const from = at;
        while (at < text.length && !SPACE.test(text[at]!) && text[at] !== ">") at += 1;
        value = text.slice(from, at);
      }
    }
    if (!attributes.has(name)) attributes.set(name, decodeEntities(value));
  }
}

/** `<img …>` or `<iframe …></iframe>` at `from`. */
function htmlBlock(text: string, from: number): DrawnBlock | null {
  const name = /^<(img|iframe)(?=[ \t\n\r\f/>])/i.exec(text.slice(from, from + 8));
  if (!name) return null;
  const tag = openTag(text, from + name[0].length);
  if (!tag) return null;
  const file = tag.attributes.get("src") ?? "";
  if (name[1]!.toLowerCase() === "img") {
    const rest = PICTURE_SAYS.map((key) => {
      const said = tag.attributes.get(key) ?? "";
      return key === "alt" ? words(said) : said;
    }).join("\0");
    return { from, to: tag.to, kind: "picture", file, rest };
  }
  const close = skipSpace(text, tag.to);
  if (text.slice(close, close + 9).toLowerCase() !== "</iframe>") return null;
  const rest = [...tag.attributes].filter(([key]) => key !== "src").map(([key, value]) => `${key}=${value}`).sort().join("\0");
  return { from, to: close + 9, kind: "page", file, rest };
}

/** A line's text after the markers of the quotes and list items around it, when it opens or closes a code fence. */
const FENCE = /^(?:[ \t>]|(?:[-*+]|[0-9]{1,9}[.)])[ \t])*(`{3,}|~{3,})([^\n]*)/;

const lineEnd = (text: string, at: number) => {
  const end = text.indexOf("\n", at);
  return end < 0 ? text.length : end;
};

/** Past the fenced code block whose opening line starts at `at`, or null where none does. */
function fencedCode(text: string, at: number): number | null {
  const open = FENCE.exec(text.slice(at, lineEnd(text, at)));
  if (!open || (open[1]![0] === "`" && open[2]!.includes("`"))) return null;
  const [, marks] = open as unknown as [string, string];
  for (let line = lineEnd(text, at) + 1; line < text.length; line = lineEnd(text, line) + 1) {
    const close = FENCE.exec(text.slice(line, lineEnd(text, line)));
    if (close && close[1]![0] === marks[0] && close[1]!.length >= marks.length && /^[ \t\r\f]*$/.test(close[2]!)) return lineEnd(text, line);
  }
  return text.length;
}

/** Past the code span opened by the backticks at `at`, or past the backticks where nothing closes them. */
function codeSpan(text: string, at: number): number {
  let end = at;
  while (text[end] === "`") end += 1;
  const length = end - at;
  for (let next = end; next < text.length;) {
    if (text[next] === "\n" && text[next + 1] === "\n") break;
    if (text[next] !== "`") {
      next += 1;
      continue;
    }
    let close = next;
    while (text[close] === "`") close += 1;
    if (close - next === length) return close;
    next = close;
  }
  return end;
}

/** Every picture and page `text` shows, in order: one written inside code or a comment is only words. */
export function drawnBlocks(text: string): DrawnBlock[] {
  const blocks: DrawnBlock[] = [];
  for (let at = 0; at < text.length;) {
    if (at === 0 || text[at - 1] === "\n") {
      const past = fencedCode(text, at);
      if (past !== null) {
        at = past;
        continue;
      }
    }
    const char = text[at];
    if (char === "\\") at += 2;
    else if (char === "`") at = codeSpan(text, at);
    else if (text.startsWith("<!--", at)) {
      const close = text.indexOf("-->", at + 4);
      at = close < 0 ? text.length : close + 3;
    } else {
      const block = char === "<" ? htmlBlock(text, at) : char === "!" && text[at + 1] === "[" ? markdownImage(text, at) : null;
      if (block) blocks.push(block);
      at = block ? block.to : at + 1;
    }
  }
  return blocks;
}

/** The picture or page `quote` is, exactly and alone; null for a passage of text. */
export function quotedBlock(quote: string): DrawnBlock | null {
  const block = quote.startsWith("<") ? htmlBlock(quote, 0) : quote.startsWith("![") ? markdownImage(quote, 0) : null;
  return block && block.to === quote.length ? block : null;
}

/** The longest picture or page a side is stretched over: an inlined `data:` one is not worth saving. */
const STRETCH = 1024;

/**
 * The text a note on a picture or page keeps on either side of `[from, to)`:
 * 32 units, stretched over a neighbouring picture or page it would cut, whose
 * file may only be named after the cut; in whole characters, since the file of
 * annotations is also read by programs that refuse half of one.
 */
export function contextAround(text: string, from: number, to: number): { prefix: string; suffix: string } {
  let start = Math.max(0, from - COMMENT_CONTEXT);
  let end = Math.min(text.length, to + COMMENT_CONTEXT);
  for (const block of drawnBlocks(text)) {
    if (block.to - block.from > STRETCH) continue;
    if (block.from < start && start <= block.to) start = block.from;
    if (block.from <= end && end < block.to) end = block.to;
  }
  return {
    prefix: text.slice(start, from).replace(/^[\udc00-\udfff]/, ""),
    suffix: text.slice(to, end).replace(/[\ud800-\udbff]$/, ""),
  };
}

/**
 * Whether `prefix` still stands before `block` and `suffix` after it. A side
 * shorter than a note keeps reached that end of the file, and has to reach it
 * still: an empty side would otherwise match beside any block.
 */
export function sidesBeside(text: string, block: { from: number; to: number }, prefix: string, suffix: string): [boolean, boolean] {
  // A side one unit short may have left out half a character, not reached an end.
  return [
    block.from >= prefix.length && text.startsWith(prefix, block.from - prefix.length)
      && (prefix.length >= COMMENT_CONTEXT - 1 || block.from === prefix.length),
    text.startsWith(suffix, block.to) && (suffix.length >= COMMENT_CONTEXT - 1 || text.length - block.to === suffix.length),
  ];
}

/** What a note's passage is called where it is one picture or page: its file's name, without the path. */
export function blockFileName(block: DrawnBlock): string {
  if (block.file.startsWith("data:")) return "";
  return block.file.split(/[?#]/)[0]!.split("/").filter(Boolean).at(-1) ?? "";
}
