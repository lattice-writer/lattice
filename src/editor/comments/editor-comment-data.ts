import type { PeerColor } from "../../components/ui/collab-colors";
import { sharedSetting } from "../../settings/shared-setting";
import { COMMENT_CONTEXT, contextAround, drawnBlocks, quotedBlock, sidesBeside, type DrawnBlock } from "./drawn-blocks";

const AUTHOR_ID_KEY = "lattice.editor-comment-author-id.v1";

export type EditorCommentReply = {
  id: string;
  authorId: string;
  authorName: string;
  /** An Overleaf collaborator's colour, so the mark matches them in every collaboration panel; else derived from `authorId`. */
  authorColor?: PeerColor;
  body: string;
  createdAt: string;
};

/**
 * What the writer asks of the agent, when they say: rewrite, shorten,
 * clarify, add a citation, or fix. Stored as these words.
 */
export const ANNOTATION_INTENTS = ["rewrite", "shorten", "clarify", "cite", "fix"] as const;
export type AnnotationIntent = (typeof ANNOTATION_INTENTS)[number];

/**
 * Why a passage cites a paper, as the writer files it: the paper supports
 * the claim, is its counterexample, is where the method comes from, is what
 * it is compared with, or is background. Stored as these words.
 */
export const CITATION_ROLES = ["supporting", "counterexample", "method", "comparison", "background"] as const;
export type CitationRole = (typeof CITATION_ROLES)[number];

/**
 * A citation reason: the annotation is anchored on one key of one `\cite`
 * (its quote is that key), and says why that occurrence cites the paper.
 * Its body is the optional line beside the role. It never takes a pin or
 * goes to the agent, and nothing of it is written into the source.
 */
export type CitationReason = { key: string; role: CitationRole };

/** A box on a PDF page, as fractions of the page's width and height from its top left. */
export type PdfRect = { x: number; y: number; width: number; height: number };

/** Where on the compiled PDF an annotation was made, and the text selected there. */
export type PdfAnchor = { page: number; rects: PdfRect[]; text: string };

/**
 * The agent's answer to an annotation in revision round `round`. `proposed`:
 * replace `original` (the quote it was asked about) with `text`, for
 * `reason`; the writer then accepts or rejects it. `asked`: it needs the
 * writer's answer to `question` first; `answer` is kept for the next round.
 * `failed`: the agent could not answer (`error`).
 */
export type AnnotationRevision = {
  round: number;
  state: "proposed" | "accepted" | "rejected" | "asked" | "failed";
  original?: string;
  text?: string;
  reason?: string;
  question?: string;
  answer?: string;
  error?: string;
  /** The program connected over MCP that made the proposal or asked the question, by the name it connected under; absent for the in-app agent. */
  agent?: string;
};

/**
 * A note anchored in the source: a local annotation (`.research/annotations.json`)
 * or, in a project linked to Overleaf, one of its comment threads. Only local
 * annotations carry a number, an intent, a PDF anchor and the agent's revision.
 */
export type EditorComment = {
  id: string;
  /** The annotation's pin, kept for its life; absent (or 0) for an Overleaf thread. */
  number?: number;
  path: string;
  from: number;
  to: number;
  quote: string;
  prefix: string;
  suffix: string;
  body: string;
  intent?: AnnotationIntent;
  pdf?: PdfAnchor;
  revision?: AnnotationRevision;
  /** Set on a citation reason (see `CitationReason`). */
  citation?: CitationReason;
  authorId: string;
  authorName: string;
  /** As on a reply: an Overleaf thread's author colour. */
  authorColor?: PeerColor;
  resolved: boolean;
  replies: EditorCommentReply[];
  createdAt: string;
  updatedAt: string;
};

/**
 * One revision round: when it started and settled, what became of each
 * annotation it asked about (by id, as `AnnotationRevision["state"]`), and
 * its entry in the project history once settled.
 */
export type AnnotationRound = {
  number: number;
  startedAt: string;
  settledAt?: string;
  outcomes: Record<string, AnnotationRevision["state"]>;
  historyId?: string;
};

/**
 * How a note sent to Overleaf is getting on, for the composer that stays open
 * with it meanwhile: what it is waiting for (`saving`), or why it did not
 * land (`error`), after which it can be sent again; null once Overleaf has it.
 */
export type NoteProgress = { saving: string | null; error: string | null } | null;

/**
 * Where an annotation stands, as its card and pin show it: `asked` is the
 * agent waiting on the writer, `rejected` a proposal turned down (the note
 * stays open), `accepted` and `resolved` are done.
 */
export type AnnotationStatus = "open" | "proposed" | "asked" | "accepted" | "rejected" | "failed" | "resolved";

export function annotationStatus(annotation: Pick<EditorComment, "resolved" | "revision">): AnnotationStatus {
  const state = annotation.revision?.state;
  if (state === "accepted") return "accepted";
  if (annotation.resolved) return "resolved";
  return state ?? "open";
}

/** The number the next annotation's pin takes. */
export function nextAnnotationNumber(annotations: readonly Pick<EditorComment, "number">[]): number {
  return annotations.reduce((highest, annotation) => Math.max(highest, annotation.number ?? 0), 0) + 1;
}

export function loadEditorCommentAuthorId(): string {
  try {
    const existing = localStorage.getItem(AUTHOR_ID_KEY);
    if (existing) return existing;
    const id = crypto.randomUUID();
    localStorage.setItem(AUTHOR_ID_KEY, id);
    return id;
  } catch {
    return "anonymous";
  }
}

const [AUTHOR_NAME_KEY, SHARES_AUTHOR_NAME_KEY] = ["lattice.author-name.v1", "lattice.collab.name"];

/**
 * The "Your name" setting. A name typed into the retired Lattice Shares
 * dialog is read until the setting is first saved, so it keeps signing.
 */
function loadAuthorNameSetting(): string {
  try {
    return localStorage.getItem(AUTHOR_NAME_KEY) ?? localStorage.getItem(SHARES_AUTHOR_NAME_KEY) ?? "";
  } catch {
    return "";
  }
}

/** Shared by every window (shared-setting.ts); saved as typed, and trimmed when it signs (`resolveAuthorName`). */
export const authorNameSetting = sharedSetting(AUTHOR_NAME_KEY, loadAuthorNameSetting, { serialize: (name) => name });

/**
 * The name comments are signed with: the writer's Git
 * `user.name`, else their Overleaf account name, else the "Your name"
 * setting. Empty when none is known (the comment code shows "Anonymous").
 */
export function resolveAuthorName(sources: { git?: string | null; overleaf?: string | null; setting?: string | null }): string {
  return [sources.git, sources.overleaf, sources.setting].map((name) => name?.trim() ?? "").find(Boolean) ?? "";
}

export function editorCommentAuthorDisplayName(authorName: string, anonymousLabel: string): string {
  const trimmed = authorName.trim();
  return !trimmed || trimmed === "Anonymous" ? anonymousLabel : trimmed;
}

type Authored = { body: string; authorId: string; authorName: string };

export function createEditorComment(options: Authored & {
  path: string;
  source: string;
  from: number;
  to: number;
  /** The pin's number; the annotation store gives a new one the next free number. */
  number?: number;
  intent?: AnnotationIntent;
  pdf?: PdfAnchor;
}): EditorComment | null {
  const from = Math.max(0, Math.min(options.from, options.to));
  const to = Math.min(options.source.length, Math.max(options.from, options.to));
  const quote = options.source.slice(from, to);
  if (to <= from || !quote.trim()) return null;
  const now = new Date().toISOString();
  return {
    id: crypto.randomUUID(),
    ...options.number ? { number: options.number } : {},
    path: options.path.replace(/\\/g, "/"),
    from,
    to,
    quote,
    prefix: options.source.slice(Math.max(0, from - COMMENT_CONTEXT), from),
    suffix: options.source.slice(to, to + COMMENT_CONTEXT),
    body: options.body.trim(),
    ...options.intent ? { intent: options.intent } : {},
    ...options.pdf ? { pdf: options.pdf } : {},
    authorId: options.authorId,
    // eslint-disable-next-line lingui/no-unlocalized-strings -- stored sentinel; editorCommentAuthorDisplayName localizes it
    authorName: options.authorName.trim() || "Anonymous",
    resolved: false,
    replies: [],
    createdAt: now,
    updatedAt: now,
  };
}

export function createEditorCommentReply(options: Authored): EditorCommentReply | null {
  const body = options.body.trim();
  if (!body) return null;
  return {
    id: crypto.randomUUID(),
    authorId: options.authorId,
    // eslint-disable-next-line lingui/no-unlocalized-strings -- stored sentinel; editorCommentAuthorDisplayName localizes it
    authorName: options.authorName.trim() || "Anonymous",
    body,
    createdAt: new Date().toISOString(),
  };
}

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
