/** Which pages are fitted (fitted-page.tsx), and how large the box of one is, from what the source writes and the page reports. */
import { htmlPreviewProjectPath } from "../../../../canvas/html-sandbox-document";
import { element } from "../media-row";
import type { FrameFit } from "./html-sandbox-frame";

export const MIN_PAGE_WIDTH = 160;
/** A taller page scrolls inside its box; an unbounded one would push the rest of the note away. */
export const PAGE_MAX_HEIGHT = 1600;
/** A page with no height of its own, and none written, takes this share of its width. */
const FILL_RATIO = 0.6;
const LONG_PAGE_HEIGHT = 720;

const pixels = (length: string | null) => (length?.endsWith("px") ? Number.parseFloat(length) : null);

/** The project .html page that `source`, one iframe, embeds, or null for any other address. */
export function fittedPagePath(source: string, activePath: string): string | null {
  const path = htmlPreviewProjectPath(element(source)?.getAttribute("src") ?? "", activePath);
  return path?.toLowerCase().endsWith(".html") ? path : null;
}

export function fitBox({ written, fit, line, share }: {
  written: { width: string | null; height: string | null; aspectRatio?: string };
  fit: FrameFit | null;
  /** The width the box may take; 0 before it is laid out. */
  line: number;
  share: boolean;
}): { width: number; height: number; natural: number; stale: boolean; free: boolean } {
  const measured = fit?.natural ?? null;
  // Measured narrower than the line is now, and filling what it had: how wide the content is stays unknown.
  const stale = measured !== null && line > fit!.measureAt + 1 && measured >= fit!.measureAt - 1;
  const natural = measured === null || stale ? line : Math.min(measured, line);
  const percent = written.width?.endsWith("%") ? (line * Number.parseFloat(written.width)) / 100 : null;
  const asked = share ? line : pixels(written.width) ?? percent ?? line;
  const width = Math.round(Math.min(asked || line, natural || line));

  const free = fit !== null && (fit.fills || fit.height > PAGE_MAX_HEIGHT);
  const [across, down] = (written.aspectRatio ?? "").split("/").map((part) => Number.parseFloat(part));
  const ratio = across! > 0 ? (down ?? 1) / across! : FILL_RATIO;
  const own = pixels(written.height);
  // One pixel off what is written, so a page exactly that tall is not taken for one as tall as its frame.
  const height = fit === null
    ? (own ?? Math.round(width * ratio)) + 1
    : !free ? fit.height : own ?? (fit.fills ? Math.round(width * ratio) : LONG_PAGE_HEIGHT);
  return { width, height: height || LONG_PAGE_HEIGHT, natural, stale, free };
}
