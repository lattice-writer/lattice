/**
 * An HTML block that is one `<iframe>`: the size and place its source gives it,
 * and the same source with others (R-BLK-16). Only width, height, align and
 * data-page-width change; every other byte is the author's. A size is written
 * where the author's is read from: a `style` that sets it wins over the
 * attribute, as in a browser.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { EMBED_PAGE_WIDTH } from "../../../canvas/html-sandbox-document";

type Side = "width" | "height";
/** An attribute's value as written, quotes included, from `from` to `to`; empty when it has none (`allowfullscreen`). */
type Attribute = { value: string; from: number; to: number };
export type OpenTag = { attributes: Map<string, Attribute>; attributesEnd: number; end: number };

/** CSS values, as a browser reads them from the source; `height` may be left to `aspectRatio`. */
type IframeSize = { width: string; height: string; aspectRatio?: string };
/**
 * Whole pixels, or a width of the whole line, whatever that is where the file is read. `pageWidth` is how wide the page
 * was laid out in its own pixels, which are drawn to fill `width`; null for a page that sizes itself.
 */
export type NewIframeSize = { width?: number | `${number}%`; height?: number; pageWidth?: number | null };

/** A browser's own width for an iframe that sets none. */
const DEFAULT_WIDTH = "300px";

const ATTRIBUTE = /\s+([^\s"'<>/=]+)(?:\s*=\s*("[^"]*"|'[^']*'|[^\s"'=<>`]+))?/y;

/** The opening `<name>` tag at `from`, its offsets those of `source`, or null. */
export function readTag(source: string, name: string, from = 0): OpenTag | null {
  const start = new RegExp(`\\s*<${name}(?=[\\s/>])`, "iy");
  start.lastIndex = from;
  if (!start.exec(source)) return null;
  const attributes: OpenTag["attributes"] = new Map();
  let end = start.lastIndex;
  for (;;) {
    ATTRIBUTE.lastIndex = end;
    const match = ATTRIBUTE.exec(source);
    if (!match) break;
    end = ATTRIBUTE.lastIndex;
    const attribute = match[1]!.toLowerCase();
    const value = match[2] ?? "";
    // The first of two attributes with one name is the one a browser keeps.
    if (!attributes.has(attribute)) attributes.set(attribute, { value, from: end - value.length, to: end });
  }
  const close = /\s*\/?>/y;
  close.lastIndex = end;
  return close.exec(source) ? { attributes, attributesEnd: end, end: close.lastIndex } : null;
}

/** The opening tag of a `source` that is one iframe and nothing else, or null. */
function openTag(source: string): OpenTag | null {
  const tag = readTag(source, "iframe");
  if (!tag) return null;
  // Whatever stands before the closing tag is the iframe's own text, markup included; without one, all of it is.
  const content = source.slice(tag.end);
  const closing = /<\/iframe\s*>/i.exec(content);
  if (closing && content.slice(closing.index + closing[0].length).trim()) return null;
  return tag;
}

/**
 * Whether `source` is one iframe, closed, and nothing else. Left open, a browser
 * reads whatever follows it as the iframe's own text.
 */
export const isLoneIframe = (source: string): boolean => openTag(source) !== null && /<\/iframe\s*>\s*$/i.test(source);

const quoteLength = (value: string) => (/^["']/.test(value) ? 1 : 0);

/** Where the tag's `style` sets `property`: the last declaration, which is the one that counts. */
function declaration(tag: OpenTag, property: string): Attribute | null {
  const style = tag.attributes.get("style");
  if (!style) return null;
  const quote = quoteLength(style.value);
  const css = style.value.slice(quote, style.value.length - quote);
  const last = [...css.matchAll(new RegExp(`(?:^|;)\\s*${property}\\s*:\\s*([^;!]*[^;!\\s])`, "gi"))].at(-1);
  if (!last) return null;
  const to = style.from + quote + last.index + last[0].length;
  return { value: last[1]!, from: to - last[1]!.length, to };
}

/** The length the tag gives `side`, or `auto`. */
function authored(tag: OpenTag, side: Side): string {
  const css = declaration(tag, side);
  if (css) return css.value.toLowerCase();
  const attribute = tag.attributes.get(side)?.value ?? "";
  const number = /^\s*(\d+(?:\.\d+)?)(%?)/.exec(attribute.slice(quoteLength(attribute)));
  return number ? `${number[1]}${number[2] || "px"}` : "auto";
}

/** The length `source`'s iframe itself sets for `side`, or null where the size is left to whoever draws it. */
export function writtenSize(source: string, side: Side): string | null {
  const tag = openTag(source);
  const value = tag ? authored(tag, side) : "auto";
  return value === "auto" ? null : value;
}

const unquoted = (value: string) => value.replace(/^["']|["']$/g, "");

/** `source` with the tag's `name` set to `value`, or without it for null. */
function setOption(source: string, name: string, value: string | null): string {
  const tag = openTag(source);
  if (!tag) return source;
  const attribute = tag.attributes.get(name);
  if (value === null) {
    if (!attribute) return source;
    const without = source.slice(0, attribute.from).replace(new RegExp(`\\s+${name}(?:\\s*=\\s*)?$`, "i"), "") + source.slice(attribute.to);
    // A second attribute of the name, which a browser ignored, would count from here on.
    return setOption(without, name, null);
  }
  if (!attribute) return `${source.slice(0, tag.attributesEnd)} ${name}="${value}"${source.slice(tag.attributesEnd)}`;
  return source.slice(0, attribute.from) + (attribute.value ? `"${value}"` : `="${value}"`) + source.slice(attribute.to);
}

/** How wide the page was laid out, in its own pixels, when it was resized by hand; null for a page nobody has resized. */
export function pageWidth(source: string): number | null {
  const value = unquoted(openTag(source)?.attributes.get(EMBED_PAGE_WIDTH)?.value ?? "");
  return /^\d+$/.test(value) && Number(value) > 0 ? Number(value) : null;
}

export type IframeAlign = "left" | "center" | "right";

export function iframeAlign(source: string): IframeAlign {
  const value = unquoted(openTag(source)?.attributes.get("align")?.value ?? "").toLowerCase();
  return value === "left" || value === "right" ? value : "center";
}

/** `source` with its `align` written as an image's is: centered, the usual place, is no attribute at all. */
export const alignIframe = (source: string, align: IframeAlign): string => setOption(source, "align", align === "center" ? null : align);

/**
 * The size of a `source` that is one iframe and nothing else. Null for any
 * other markup, and for an iframe whose style limits its size, which a new
 * width or height would not get past.
 */
export function iframeSize(source: string): IframeSize | null {
  const tag = openTag(source);
  if (!tag) return null;
  const limits = ["min-width", "max-width", "min-height", "max-height"].map((property) => declaration(tag, property)?.value);
  if (limits.some((limit) => limit !== undefined && limit !== "100%")) return null;
  const width = authored(tag, "width");
  const height = authored(tag, "height");
  return {
    width: width === "auto" ? DEFAULT_WIDTH : width,
    // A share of a height the page around it never sets is no height at all.
    height: height.endsWith("%") ? "auto" : height,
    aspectRatio: declaration(tag, "aspect-ratio")?.value,
  };
}

function setSide(source: string, side: Side, value: number | string): string {
  const tag = openTag(source);
  if (!tag) return source;
  const replace = ({ from, to }: { from: number; to: number }, text: string) => source.slice(0, from) + text + source.slice(to);
  const css = declaration(tag, side);
  if (css) return replace(css, typeof value === "number" ? `${value}px` : value);
  const attribute = tag.attributes.get(side);
  if (attribute) return replace(attribute, attribute.value ? `"${value}"` : `="${value}"`);
  return replace({ from: tag.attributesEnd, to: tag.attributesEnd }, ` ${side}="${value}"`);
}

/** `source`, one iframe, with what `size` names set to it. */
export function resizeIframe(source: string, { width, height, pageWidth: page }: NewIframeSize): string {
  let next = width === undefined ? source : setSide(source, "width", width);
  if (height !== undefined) next = setSide(next, "height", height);
  return page === undefined ? next : setOption(next, EMBED_PAGE_WIDTH, page === null ? null : String(page));
}
