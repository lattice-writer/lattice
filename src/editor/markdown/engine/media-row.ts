/**
 * Pictures and embedded pages side by side: the file's own line of two to four
 * `<img>` or `<iframe>` tags with percentage widths, read, drawn (media-row-view.tsx)
 * and rewritten. The widths written add up, with 2 for each space between, to
 * the whole line, so the same file lines up on GitHub. Laying a row out changes
 * only an item's width, and how wide a page in it was laid out; every other
 * byte is the author's.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { iframeSize, readTag, resizeIframe } from "./iframe-source";

export const ROW_MAX = 4;
/** The narrowest share of the line an item may be given. */
const MIN_SHARE = 15;
/** The share of the line a space between two items takes. */
export const GAP_SHARE = 2;
/** A dragged bar this near the place where the two are level takes it. */
const SNAP = 1.6;

export type MediaTag = "img" | "iframe";
/** One item: its exact source, where it starts in the row's, and its width in percent. */
export type RowItem = { tag: MediaTag; source: string; from: number; width: number };
/** `before` and `after` surround the items (nothing, or a `<p align="center">` pair); `between` is what stands between them. */
export type MediaRow = { items: RowItem[]; before: string; after: string; between: string[] };

/** The share of the line the items of a row of `count` add up to. */
const rowShare = (count: number): number => 100 - GAP_SHARE * (count - 1);

const WRAPPER = /^\s*<(p|div)(?:\s+align\s*=\s*(?:"[a-z]+"|'[a-z]+'|[a-z]+))?\s*>/i;

/** Where the `<img>` or `<iframe>…</iframe>` starting at `at` ends, or null. */
function itemEnd(source: string, at: number): { tag: MediaTag; end: number } | null {
  const image = readTag(source, "img", at);
  if (image) return { tag: "img", end: image.end };
  const frame = readTag(source, "iframe", at);
  if (!frame) return null;
  const closing = /<\/iframe\s*>/gi;
  closing.lastIndex = frame.end;
  const found = closing.exec(source);
  // A second opening tag before the closing one would be the frame's own text.
  if (!found || /<iframe[\s/>]/i.test(source.slice(frame.end, found.index))) return null;
  return { tag: "iframe", end: closing.lastIndex };
}

const PERCENT = /^\s*(\d+(?:\.\d+)?)%\s*$/;

/** An item's width in percent, or null where its source gives none. */
function itemWidth(tag: MediaTag, source: string): number | null {
  const written = tag === "iframe"
    ? iframeSize(source)?.width
    : element(source)?.getAttribute("width");
  const percent = PERCENT.exec(written ?? "");
  return percent && Number(percent[1]) > 0 ? Number(percent[1]) : null;
}

/** The element an item's source spells, with its character references read. */
export function element(source: string): Element | null {
  return new DOMParser().parseFromString(source, "text/html").body.firstElementChild;
}

/**
 * `source` as a row, or null for anything else: a single item, an item without
 * a percentage width (a line of badges), more than four, or text between them.
 * Read widely: the items may stand on several lines, need not add up, and may
 * be wrapped in a `<p align="center">`.
 */
export function parseRow(source: string): MediaRow | null {
  if (!/^\s*<(?:img|iframe|p|div)[\s/>]/i.test(source)) return null;
  const wrapper = WRAPPER.exec(source);
  let at = wrapper ? wrapper[0].length : 0;
  const items: RowItem[] = [];
  for (;;) {
    const from = at + /^\s*/.exec(source.slice(at))![0].length;
    const found = itemEnd(source, from);
    if (!found) break;
    const own = source.slice(from, found.end);
    const width = itemWidth(found.tag, own);
    if (width === null || (found.tag === "img" && !element(own)?.getAttribute("src"))) return null;
    items.push({ tag: found.tag, source: own, from, width });
    at = found.end;
  }
  if (items.length < 2 || items.length > ROW_MAX) return null;
  const last = items[items.length - 1]!;
  const rest = source.slice(last.from + last.source.length);
  const closed = wrapper ? new RegExp(`^\\s*</${wrapper[1]}\\s*>\\s*$`, "i").test(rest) : !rest.trim();
  if (!closed) return null;
  const between = items.slice(1).map((item, index) => source.slice(items[index]!.from + items[index]!.source.length, item.from));
  return { items, before: source.slice(0, items[0]!.from), after: rest, between };
}

/** `tag`'s source with `name` set to `value`, or without it. */
export function setAttribute(source: string, name: string, value: string | null): string {
  const tag = readTag(source, "img");
  if (!tag) return source;
  const attribute = tag.attributes.get(name);
  // eslint-disable-next-line lingui/no-unlocalized-strings -- character references
  const quoted = value === null ? "" : `"${value.replace(/[&"|\n\r]/g, (char) => (char === "&" ? "&amp;" : char === "\"" ? "&quot;" : `&#${char.charCodeAt(0)};`))}"`;
  if (!attribute) return value === null ? source : `${source.slice(0, tag.attributesEnd)} ${name}=${quoted}${source.slice(tag.attributesEnd)}`;
  // An attribute written without a value (`alt`) has an empty range after its name.
  const written = attribute.value ? quoted : `=${quoted}`;
  if (value !== null) return source.slice(0, attribute.from) + written + source.slice(attribute.to);
  const start = source.slice(0, attribute.from).search(new RegExp(`\\s+${name}(?:\\s*=\\s*)?$`, "i"));
  return start < 0 ? source : source.slice(0, start) + source.slice(attribute.to);
}

/** An item's source at `width` percent of the line. */
function withWidth(tag: MediaTag, source: string, width: number): string {
  return tag === "iframe" ? resizeIframe(source, { width: `${width}%` }) : setAttribute(source, "width", `${width}%`);
}

/**
 * The row's source with its items at `widths`, everything else as it was. `pages` names, for each page, the width it
 * was laid out at when its share changes with it whole, or null for one that sizes itself again.
 */
export function setWidths(row: MediaRow, widths: readonly number[], pages: readonly (number | null | undefined)[] = []): string {
  return replaceItems(row, row.items.map((item, index) => {
    const same = widths[index] === item.width;
    const source = same ? item.source : withWidth(item.tag, item.source, widths[index]!);
    return item.tag === "img" || (same && pages[index] !== null) ? source : resizeIframe(source, { pageWidth: pages[index] });
  }));
}

/** The row's source with its pages kept laid out as wide as `pages` names, their shares as they are. */
export function keepPages(row: MediaRow, pages: readonly (number | undefined)[]): string {
  return replaceItems(row, row.items.map((item, index) => (pages[index] ? resizeIframe(item.source, { pageWidth: pages[index] }) : item.source)));
}

/** The row's source with item `index` written as `source`. */
export function setItem(row: MediaRow, index: number, source: string): string {
  return replaceItems(row, row.items.map((item, at) => (at === index ? source : item.source)));
}

/** The row's source with each item's source replaced, what stands between them kept. */
function replaceItems(row: MediaRow, sources: readonly string[]): string {
  return row.items.reduce((result, _item, index) => result + sources[index]! + (row.between[index] ?? ""), row.before) + row.after;
}

/** A row of these items at these widths, one space apart, inside the wrapper of `like`. */
export function writeRow(sources: readonly { tag: MediaTag; source: string }[], widths: readonly number[], like?: MediaRow): string {
  const items = sources.map((item, index) => withWidth(item.tag, item.source, widths[index]!)).join(" ");
  const row = `${like?.before ?? ""}${items}${like?.after ?? ""}`;
  // A line starting with a frame's tag ends a paragraph, so a row that opens with a picture and holds a tag written
  // over several lines goes in a <p>, which keeps it one HTML block.
  // eslint-disable-next-line lingui/no-unlocalized-strings -- HTML syntax
  return /\n/.test(row) && /^<img/i.test(row) ? `<p>${row}</p>` : row;
}

/**
 * Widths for items joining or leaving a row: whole percentages adding up to
 * the row's share, none under 15. With every item's width-over-height ratio
 * known they come out level, else equal.
 */
export function evenWidths(ratios: readonly (number | null)[]): number[] {
  const count = ratios.length;
  const known = ratios.every((ratio) => ratio !== null && ratio > 0);
  const weights = ratios.map((ratio) => (known ? ratio! : 1));
  const narrow = new Set<number>();
  let shares: number[] = [];
  // Items the proportions would make too narrow are held at the minimum, and the rest share what is left.
  for (;;) {
    const room = rowShare(count) - narrow.size * MIN_SHARE;
    const weight = weights.reduce((sum, value, index) => (narrow.has(index) ? sum : sum + value), 0);
    shares = weights.map((value, index) => (narrow.has(index) ? MIN_SHARE : (value / weight) * room));
    const under = shares.findIndex((share, index) => !narrow.has(index) && share < MIN_SHARE);
    if (under < 0) break;
    narrow.add(under);
  }
  const widths = shares.map(Math.floor);
  const spare = rowShare(count) - widths.reduce((sum, width) => sum + width, 0);
  shares.map((share, index) => ({ index, rest: share - widths[index]! }))
    .sort((a, b) => b.rest - a.rest || a.index - b.index)
    .slice(0, spare)
    .forEach(({ index }) => { widths[index]! += 1; });
  return widths;
}

/**
 * The widths of a row as a resize starts from them: themselves when they fill
 * the line with none under 15, else brought to that in proportion.
 */
export function fitWidths(widths: readonly number[]): number[] {
  const fits = widths.every((width) => Number.isInteger(width) && width >= MIN_SHARE) && widths.reduce((sum, width) => sum + width, 0) === rowShare(widths.length);
  return fits ? [...widths] : evenWidths(widths);
}

/**
 * The widths once the bar after item `bar` is dragged so that item would be
 * `wanted` percent wide. Only the two beside the bar change, after the row is
 * first fitted to the line (`fitWidths`).
 */
export function dragBar(widths: readonly number[], bar: number, wanted: number): number[] {
  const fitted = fitWidths(widths);
  const share = fitted[bar]! + fitted[bar + 1]!;
  const left = Math.round(Math.min(share - MIN_SHARE, Math.max(MIN_SHARE, wanted)));
  return fitted.map((width, index) => (index === bar ? left : index === bar + 1 ? share - left : width));
}

/**
 * The left width at which the two items beside a bar are level: the same height
 * for two pictures of known shape, else the same width.
 */
export function levelWidth(widths: readonly number[], bar: number, ratios: readonly (number | null)[]): { left: number; sameHeight: boolean } {
  const [first, second] = dragBar(widths, bar, widths[bar]!).slice(bar, bar + 2);
  const share = first! + second!;
  const [a, b] = [ratios[bar], ratios[bar + 1]];
  return a && b ? { left: (share * a) / (a + b), sameHeight: true } : { left: share / 2, sameHeight: false };
}

/** `wanted`, taken to the level width when it is near it. */
export function snapWidth(wanted: number, level: number): { wanted: number; snapped: boolean } {
  return Math.abs(wanted - level) < SNAP ? { wanted: level, snapped: true } : { wanted, snapped: false };
}
