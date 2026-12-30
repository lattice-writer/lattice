/**
 * How large an embedded page is drawn: laid out `page` of its own pixels wide,
 * then drawn whole at `scale`, so its words, lines and pictures keep their
 * proportions and the page never lays itself out again for a resize.
 *
 * A source that says how wide the page was laid out (`data-page-width`) was
 * resized by hand, and its page is drawn as wide as the source asks. Any other
 * page sizes itself: as wide as its content, scaled as the note's text is.
 */
import type { CSSProperties } from "react";
import { htmlPreviewProjectPath } from "../../../../canvas/html-sandbox-document";
import { element } from "../media-row";
import type { FrameFit } from "./html-sandbox-frame";

const MIN_PAGE_WIDTH = 160;
/** The smallest scale a drag gives a page, and the smallest a page too wide for its frame takes (html-fit-bridge.js). */
const MIN_SCALE = 0.4;
/** A taller page scrolls inside its box; an unbounded one would push the rest of the note away. */
export const PAGE_MAX_HEIGHT = 1600;
/** A page with no height of its own, and none written, takes this share of its width. */
const FILL_RATIO = 0.6;
const LONG_PAGE_HEIGHT = 720;
/** What a browser gives an iframe with no height. */
const FRAME_HEIGHT = 150;

/** What the source says of a page's size. `width` is as drawn; `height` and `pageWidth` are in the page's own pixels. */
export type WrittenSize = { width: string | null; height: string | null; aspectRatio?: string; pageWidth: number | null };

const pixels = (length: string | null) => (length?.endsWith("px") ? Number.parseFloat(length) : null);

/** The width `length` asks for on a line `line` wide, or null for a unit only a browser resolves. */
const asPixels = (length: string | null, line: number) => pixels(length) ?? (length?.endsWith("%") ? (line * Number.parseFloat(length)) / 100 : null);

/** Height over width, or null where `aspectRatio` names none. */
function heightRatio(aspectRatio: string | undefined): number | null {
  const [across, down] = (aspectRatio ?? "").split("/").map((part) => Number.parseFloat(part));
  return across! > 0 ? (down ?? 1) / across! : null;
}

/** The narrowest a page laid out `page` wide may be dragged. */
export const narrowest = (page: number) => Math.max(MIN_SCALE * page, Math.min(MIN_PAGE_WIDTH, page));

/** The project .html page that `source`, one iframe, embeds, or null for any other address. */
export function fittedPagePath(source: string, activePath: string): string | null {
  const path = htmlPreviewProjectPath(element(source)?.getAttribute("src") ?? "", activePath);
  return path?.toLowerCase().endsWith(".html") ? path : null;
}

type FittedBox = {
  /** The page's own layout, in its own pixels. */
  page: number;
  pageHeight: number;
  scale: number;
  /** As drawn; 0 before the line is known. */
  width: number;
  /** The frame width at which the page should measure its content again, or null. */
  ask: number | null;
  /** The page has no height of its own that could be shown whole, so its height is set by hand. */
  free: boolean;
};

/** The box of a page that reports its own size. */
export function fitBox({ written, fit, line, auto, share = false, whole = false, unsized = false }: {
  written: WrittenSize;
  fit: FrameFit | null;
  /** The width the box may take; 0 before it is laid out. */
  line: number;
  /** The scale of a page nobody has resized. */
  auto: number;
  /** An item of a row: its width is the line, whatever its source says. */
  share?: boolean;
  /** The box keeps the whole line, and only what is in it is scaled. */
  whole?: boolean;
  /** Nothing can write a height for it, so it starts short and may grow as tall as any page. */
  unsized?: boolean;
}): FittedBox {
  const resized = written.pageWidth;
  const room = resized ?? line;
  const measured = fit?.natural ?? null;
  // Measured narrower than the room is now, and filling what it had: how wide the content is stays unknown.
  const stale = measured !== null && room > fit!.measureAt + 1 && measured >= fit!.measureAt - 1;
  const content = measured === null || stale ? room : Math.min(measured, room);
  const asked = Math.min((share ? null : asPixels(written.width, line)) ?? line, line);

  let page = resized ? content : Math.round(Math.min(asked || line, content));
  let scale = !line || !page ? 1 : resized ? asked / resized : Math.min(auto, line / page);
  let width = Math.round(line && page * scale);
  if (whole && line) {
    scale = Math.min(auto, line / content);
    page = Math.round(line / scale);
    width = line;
  }
  // The box is whole pixels wide, and the page fills it exactly.
  if (width) scale = width / page;

  const free = fit !== null && (fit.fills || fit.height > PAGE_MAX_HEIGHT);
  const own = pixels(written.height);
  const filled = Math.round(page * (heightRatio(written.aspectRatio) ?? FILL_RATIO));
  // One pixel off what is written, so a page exactly that tall is not taken for one as tall as its frame.
  const pageHeight = fit === null
    ? (own ?? (unsized ? 96 : filled)) + 1
    : !free ? fit.height : own ?? (fit.fills ? filled : unsized ? PAGE_MAX_HEIGHT : LONG_PAGE_HEIGHT);
  return { page, pageHeight: pageHeight || LONG_PAGE_HEIGHT, scale, width, ask: stale && page >= room - 1 ? page : null, free };
}

/**
 * The box of a page that cannot be measured (another site, or a file that is
 * not a page), drawn at the size its source gives. `page` is null for a width
 * in a unit only a browser resolves, which is left as written.
 */
export function frameBox({ written, line, auto, share }: { written: WrittenSize; line: number; auto: number; share: boolean }): { page: number | null; scale: number; width: number | null } {
  const limit = line || Number.POSITIVE_INFINITY;
  const asked = share ? line || null : asPixels(written.width, line) || null;
  if (asked === null) return { page: written.pageWidth, scale: 1, width: null };
  const width = Math.min(asked, limit);
  if (written.pageWidth) return { page: written.pageWidth, scale: width / written.pageWidth, width };
  const scale = line ? Math.min(auto, line / width) : 1;
  return { page: Math.round(width), scale, width: Math.round(width * scale) };
}

/**
 * A frame laid out `page` wide and drawn whole at `scale`, over the start of its box. A transform rather than `zoom`:
 * the page's own pointer positions and widths stay those of its layout in every engine the app runs in. It is out of
 * the flow, so its unscaled height neither stretches the box nor counts when Export PDF looks for a page's end.
 */
export const scaledFrame = (page: number | null, scale: number): CSSProperties => (
  page === null || scale === 1 ? {} : { position: "absolute", top: 0, left: 0, width: page, transform: `scale(${scale})`, transformOrigin: "0 0" }
);

/** The height of a frame's box: `height`, any CSS length or `auto`, in the page's own pixels, drawn at `scale`. */
export function drawnHeight(height: string | number | undefined, aspectRatio: string | undefined, page: number, scale: number): string | number {
  if (typeof height === "number") return Math.ceil(height * scale);
  const ratio = heightRatio(aspectRatio);
  const own = !height || height === "auto" ? (ratio === null ? FRAME_HEIGHT : page * ratio) : pixels(height);
  return own === null ? `calc(${height} * ${scale})` : Math.ceil(own * scale);
}
