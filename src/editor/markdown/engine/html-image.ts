/**
 * An HTML `<img>` read as an image node, and what an image's attributes mean.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import type { JSONContent } from "@tiptap/core";
import { readOpenTag, type ComponentProp } from "./mdx-components";

const IMAGE_PROPS = new Set(["src", "alt", "title", "width", "align"]);

/** A raster image carried in the file itself; anything else (SVG included) could fetch or script. */
export const RASTER_DATA_URL = /^data:image\/(?:png|jpe?g|gif|webp|avif|bmp);base64,[a-z0-9+/=\s]*$/i;
/** An `<img src>` naming a file in the project: no scheme, not protocol-relative. */
export const PROJECT_SRC = /^(?!\/\/)(?![a-z][a-z\d+.-]*:)[^\s]/i;

/** An address on the network written in full, or protocol-relative. */
export const NETWORK_SRC = /^(?:https?:)?\/\/[^\s/\\]/i;

/**
 * Whether a row, or a picture holding a share of the line, may load `src`: what a picture alone loads, so a file of
 * the project, an image carried in the text or a network address (drawn HTML blocks stay off the network, R-BLK-16).
 * A URL parser drops tabs and line breaks and reads `\` as `/`, so a path holding one is not a file's.
 */
export function drawableSource(src: string): boolean {
  const value = src.trim();
  return RASTER_DATA_URL.test(value) || NETWORK_SRC.test(value) || (PROJECT_SRC.test(value) && !/[\t\n\r\\]/.test(value));
}

/** The meaning of an image's attributes, to tell whether its authored source still describes it. */
export const imageKey = (attrs: { src?: unknown; alt?: unknown; title?: unknown; width?: unknown; align?: unknown }) => JSON.stringify([
  attrs.src ?? "", attrs.alt || null, attrs.title || null, attrs.width ?? null, attrs.align ?? null,
]);

/** Whether an `<img width>` is a share of the line that is kept: a percentage, on a source `drawableSource` takes. */
export const isShare = (width: string, src: string): boolean => /^\d+(?:\.\d+)?%$/.test(width) && drawableSource(src);

/**
 * `<img>` is HTML, so every value, numbers included, is a quoted attribute
 * with character references: CommonMark takes a component's `{"…"}` spelling
 * for text, and browsers and GitHub ignore `width={120}`. `|` is a reference
 * too, or it would split a table cell.
 */
/* eslint-disable lingui/no-unlocalized-strings -- Markdown HTML syntax */
const attributeValue = (value: string) => value.replace(/[&"|\n\r]/g, (char) => (
  char === "&" ? "&amp;" : char === "\"" ? "&quot;" : `&#${char.charCodeAt(0)};`
));

export function writeImageTag(props: readonly ComponentProp[]): string {
  const attributes = props.map((prop) => `${prop.name}="${attributeValue(String(prop.value))}"`);
  return `<img ${attributes.join(" ")} />`;
}
/* eslint-enable lingui/no-unlocalized-strings */

/**
 * An HTML `<img>` with only the attributes Lattice writes (`src`, `alt`,
 * `title`, `width`, `align`) as an image node; any other tag, or an image with
 * other attributes, stays source (R-BLK-3, §11.5). A percentage width, which a
 * picture that stood in a row keeps, is read only for a source `drawableSource` takes.
 */
export function htmlImage(source: string): JSONContent | null {
  const trimmed = source.trim();
  if (!/^<img[\s/>]/i.test(trimmed)) return null;
  const tag = readOpenTag(trimmed, 0);
  if (!tag || tag.end !== trimmed.length || tag.name.toLowerCase() !== "img") return null;
  const values: Record<string, string | number | null> = {};
  for (const prop of tag.props) {
    if (!IMAGE_PROPS.has(prop.name) || prop.name in values) return null;
    if (prop.kind === "string") values[prop.name] = prop.value;
    else if (prop.kind === "number" && prop.name === "width" && Number.isInteger(prop.value) && prop.value > 0) values.width = prop.value;
    else return null;
  }
  if (typeof values.width === "string") {
    if (/^\d+$/.test(values.width)) values.width = Number(values.width);
    else if (!isShare(values.width, String(values.src ?? ""))) return null;
  }
  if (values.align != null && !["left", "center", "right"].includes(String(values.align))) return null;
  const attrs = {
    src: String(values.src ?? ""),
    alt: values.alt == null ? null : String(values.alt),
    title: values.title == null ? null : String(values.title),
    width: values.width ?? null,
    align: (values.align as string | undefined) ?? null,
  };
  return { type: "image", attrs: { ...attrs, source: trimmed, sourceKey: imageKey(attrs), html: true } };
}
