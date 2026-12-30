/**
 * Pictures and HTML pages in Markdown, as a note on one of them finds it
 * again after its source changed. `src-tauri/lattice-mcp/src/drawn.rs` is the
 * same rules for the agent's tools: the two must give the same answer on every
 * text, or an agent edits another picture than the one the writer sees marked.
 */

export type DrawnBlock = { from: number; to: number; kind: "picture" | "page"; file: string };

/** How much text on either side of a passage a note keeps, and how much of it makes a place distinctive. */
export const COMMENT_CONTEXT = 32;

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
    for (at += 1; at < text.length && text[at] !== close; at += 1) if (text[at] === "\\") at += 1;
    at = skipSpace(text, at + 1);
  }
  if (text[at] !== ")") return null;
  const file = decodeEntities(destination.replace(/\\([!-/:-@[-`{-~])/g, "$1"));
  return { from, to: at + 1, kind: "picture", file };
}

/** The opening tag at `from`, whose name ends at `at`: where it ends and what its `src` says. */
function openTag(text: string, at: number): { to: number; src: string } | null {
  let src: string | null = null;
  for (;;) {
    at = skipSpace(text, at);
    const char = text[at];
    if (char === undefined || char === "<") return null;
    if (char === ">") return { to: at + 1, src: src ?? "" };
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
    if (name === "src" && src === null) src = decodeEntities(value);
  }
}

/** `<img …>` or `<iframe …></iframe>` at `from`. */
function htmlBlock(text: string, from: number): DrawnBlock | null {
  const name = /^<(img|iframe)(?=[ \t\n\r\f/>])/i.exec(text.slice(from, from + 8));
  if (!name) return null;
  const tag = openTag(text, from + name[0].length);
  if (!tag) return null;
  if (name[1]!.toLowerCase() === "img") return { from, to: tag.to, kind: "picture", file: tag.src };
  const close = skipSpace(text, tag.to);
  return text.slice(close, close + 9).toLowerCase() === "</iframe>" ? { from, to: close + 9, kind: "page", file: tag.src } : null;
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

/**
 * The text a note keeps on either side of `[from, to)`: up to 32 units, in
 * whole characters, since the file of annotations is also read by programs
 * that refuse half of one.
 */
export function contextAround(text: string, from: number, to: number): { prefix: string; suffix: string } {
  return {
    prefix: text.slice(Math.max(0, from - COMMENT_CONTEXT), from).replace(/^[\udc00-\udfff]/, ""),
    suffix: text.slice(to, to + COMMENT_CONTEXT).replace(/[\ud800-\udbff]$/, ""),
  };
}

/**
 * Whether `block` stands between `prefix` and `suffix`. A side shorter than a
 * note keeps reached that end of the file, and has to reach it still: an empty
 * side would otherwise match beside any block.
 */
export function standsBetween(text: string, block: DrawnBlock, prefix: string, suffix: string): boolean {
  if (block.from < prefix.length || !text.startsWith(prefix, block.from - prefix.length) || !text.startsWith(suffix, block.to)) return false;
  // A side one unit short may have left out half a character, not reached an end.
  return (prefix.length >= COMMENT_CONTEXT - 1 || block.from === prefix.length)
    && (suffix.length >= COMMENT_CONTEXT - 1 || text.length - block.to === suffix.length);
}

/** What a note's passage is called where it is one picture or page: its file's name, without the path. */
export function blockFileName(block: DrawnBlock): string {
  if (block.file.startsWith("data:")) return "";
  return block.file.split(/[?#]/)[0]!.split("/").filter(Boolean).at(-1) ?? "";
}
