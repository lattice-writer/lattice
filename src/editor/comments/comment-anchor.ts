/**
 * Where a note is in the text now. Apart from the rest of the notes' data so
 * that startup, which only reads and writes notes, does not load these rules and
 * the scanner for pictures and pages: nothing startup imports may import this
 * statically.
 */
import type { EditorComment } from "./editor-comment-data";
import { COMMENT_CONTEXT, contextAround, drawnBlocks, quotedBlock, sidesBeside, type DrawnBlock } from "./drawn-blocks";

type Anchor = Pick<EditorComment, "from" | "to" | "quote" | "prefix" | "suffix">;

/**
 * Where a note's passage is in `source` now. A note on one picture or page
 * follows rules of its own (`resolveBlock`). `resolve_anchor`
 * (src-tauri/lattice-mcp/src/notes.rs) is the same rules.
 */
export function resolveCommentAnchor(source: string, comment: Anchor): { from: number; to: number } | null {
  const noted = quotedBlock(comment.quote);
  if (noted) return resolveBlock(source, comment, noted);

  if (
    comment.from >= 0
    && comment.to <= source.length
    && comment.to > comment.from
    && source.slice(comment.from, comment.to) === comment.quote
  ) {
    return { from: comment.from, to: comment.to };
  }
  if (!comment.quote) return null;

  const needle = `${comment.prefix}${comment.quote}${comment.suffix}`;
  if (comment.prefix || comment.suffix) {
    const contextual = source.indexOf(needle);
    if (contextual >= 0) {
      if (source.indexOf(needle, contextual + 1) >= 0) return null;
      const from = contextual + comment.prefix.length;
      return { from, to: from + comment.quote.length };
    }
  }

  const direct = source.indexOf(comment.quote);
  if (direct < 0) return null;
  // Without matching context, a repeated quote cannot be anchored safely.
  // Guessing the first occurrence could attach a newly submitted comment to
  // unrelated text after the document changed while its composer was open.
  if (source.indexOf(comment.quote, direct + 1) >= 0) return null;
  return { from: direct, to: direct + comment.quote.length };
}

/**
 * A note on a picture or page, which only ever lands on one the text shows
 * (a sample of its source in code is not the picture), and keeps to it through
 * a new size, alignment or file.
 */
function resolveBlock(source: string, comment: Anchor, noted: DrawnBlock): { from: number; to: number } | null {
  const blocks = drawnBlocks(source);
  const span = ({ from, to }: DrawnBlock) => ({ from, to });
  const passage = (from: number) => ({ from, to: from + comment.quote.length });
  const drawnAt = (from: number) => blocks.some((block) => block.from === from);
  const sides = (range: { from: number; to: number }) => sidesBeside(source, range, comment.prefix, comment.suffix);
  // A note on a sample of a picture's source is a note on words, which stays
  // where it was while the text around it holds, whole or on one side: a picture
  // of that file elsewhere must not take it.
  if (comment.from >= 0 && source.startsWith(comment.quote, comment.from) && !drawnAt(comment.from)) {
    const start = comment.from - comment.prefix.length;
    if (
      (start >= 0 && source.startsWith(`${comment.prefix}${comment.quote}${comment.suffix}`, start))
      || sides(passage(comment.from)).some(Boolean)
    ) return passage(comment.from);
  }
  const unchanged = blocks.filter((block) => source.slice(block.from, block.to) === comment.quote);
  // The block beside the noted one, moved into its place, would read as the
  // noted one re-pathed; what the note kept of its surroundings names it. A
  // side that full was cut off, maybe inside that neighbour.
  const before = comment.prefix.replace(/[ \t\n\r\f]+$/, "");
  const after = comment.suffix.replace(/^[ \t\n\r\f]+/, "");
  const cut = (side: string) => side.length >= COMMENT_CONTEXT - 1;
  const wasBeside = (block: DrawnBlock) => {
    const text = source.slice(block.from, block.to);
    return (before !== "" && (before.endsWith(text) || (cut(comment.prefix) && text.endsWith(before))))
      || (after !== "" && (after.startsWith(text) || (cut(comment.suffix) && text.startsWith(after))));
  };
  // Another file is the noted one re-pathed only where it starts where the
  // noted one did and says the same besides, and, while the noted one is still
  // shown somewhere, was not its neighbour.
  const rePathed = (block: DrawnBlock) => block.from === comment.from && block.kind === noted.kind && block.rest === noted.rest;
  const couldBeIt = (block: DrawnBlock) => block.file === noted.file
    || (rePathed(block) && (!unchanged.length || !wasBeside(block)));
  const inPlace = blocks.filter((block) => sides(block).every(Boolean) && couldBeIt(block));
  // Words written beside the noted block leave it at its offsets with one side
  // changed, while a copy elsewhere may still read as it did. With both copies
  // in place, text written above can bring the other one to those offsets.
  const stayed = unchanged.find((block) => block.from === comment.from);
  if (stayed && (!inPlace.length || inPlace.includes(stayed) || sides(stayed).some(Boolean))) return span(stayed);
  const exact = inPlace.filter((block) => unchanged.includes(block));
  if (exact.length) return exact.length === 1 ? span(exact[0]!) : null;
  if (inPlace.length) return inPlace.length === 1 ? span(inPlace[0]!) : null;
  if (comment.prefix || comment.suffix) {
    const needle = `${comment.prefix}${comment.quote}${comment.suffix}`;
    const at = source.indexOf(needle);
    if (at >= 0 && source.indexOf(needle, at + 1) < 0 && !drawnAt(at + comment.prefix.length)) return passage(at + comment.prefix.length);
  }
  if (unchanged.length === 1) return span(unchanged[0]!);
  const sameFile = noted.file ? blocks.filter((block) => block.file === noted.file) : [];
  return sameFile.length === 1 ? span(sameFile[0]!) : null;
}

/**
 * The anchor to store for a note on a picture or page whose block or
 * surroundings have changed, so that the next change starts from them and
 * programs reading the file of annotations see the block as it is written now;
 * null for a text note, and where nothing changed.
 */
export function blockReanchor(source: string, comment: Anchor): Anchor | null {
  if (!quotedBlock(comment.quote)) return null;
  const range = resolveCommentAnchor(source, comment);
  if (!range || !drawnBlocks(source).some((block) => block.from === range.from && block.to === range.to)) return null;
  const next = {
    ...range,
    quote: source.slice(range.from, range.to),
    ...contextAround(source, range.from, range.to),
  };
  // The offsets are kept too: they are what tells a re-pathed block from
  // another that moved in, and a block left in place from its copy.
  return next.from === comment.from && next.quote === comment.quote && next.prefix === comment.prefix && next.suffix === comment.suffix
    ? null
    : next;
}

/**
 * The notes as an editor of the body sees them, without the `start`
 * characters of front matter before it (and nothing past `end`).
 */
export function commentsInBody(comments: readonly EditorComment[], start: number, end = Number.POSITIVE_INFINITY): EditorComment[] {
  return comments.flatMap((comment) => (
    // A picture's note may have moved anywhere since its offsets were stored.
    quotedBlock(comment.quote) || (comment.from >= start && comment.to <= end)
      ? [{ ...comment, from: comment.from - start, to: comment.to - start }]
      : []
  ));
}

/** `resolveCommentAnchor` for a note from `commentsInBody`, on the body after `frontMatter`. */
export function resolveBodyAnchor(frontMatter: string, body: string, comment: Anchor): { from: number; to: number } | null {
  // Text notes are found in the body alone, as they were made to be.
  if (!quotedBlock(comment.quote)) return resolveCommentAnchor(body, comment);
  // A block's context is the file's, so it is found in the file, as the tools find it.
  const start = frontMatter.length;
  const range = resolveCommentAnchor(frontMatter + body, { ...comment, from: comment.from + start, to: comment.to + start });
  return range && range.from >= start ? { from: range.from - start, to: range.to - start } : null;
}
