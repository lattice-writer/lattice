/**
 * An edited fence written over the bytes it was read from, keeping its own
 * markers, indent and closing line.
 */
import type { Node as PmNode } from "@tiptap/pm/model";

/**
 * CommonMark strips *up to* the opening indent. Keep untouched lines on both
 * sides in their own bytes: some lost fewer spaces, or none at all.
 */
function fenceBody(value: string, before: PmNode, source: string, ending: string): string {
  const indent = /^ */.exec(source)![0];
  if (!indent || !value) return value;
  const raw = source.split("\n").slice(1, ending ? -1 : undefined);
  const previous = before.textContent.split("\n");
  const lines = value.split("\n");
  const shared = Math.min(raw.length, lines.length);
  let prefix = 0;
  let suffix = 0;
  while (prefix < shared && previous[prefix] === lines[prefix]) prefix += 1;
  while (prefix + suffix < shared && previous.at(-1 - suffix) === lines.at(-1 - suffix)) suffix += 1;
  const changed = lines.slice(prefix, lines.length - suffix).map((line) => (line ? indent + line : ""));
  return raw.slice(0, prefix).concat(changed, raw.slice(raw.length - suffix)).join("\n");
}

/**
 * The closing line has its own spacing, independent of the opener. A draft
 * entering an empty block relies on that whole suffix staying unchanged.
 */
export function spliceFence(node: PmNode, { node: before, source }: { node: PmNode; source: string }): string | null {
  if (!node.hasMarkup(before.type, { ...before.attrs, language: node.attrs.language }, before.marks)) return null;
  const opening = /^( {0,3}(`{3,}|~{3,})[ \t]*)[^ \t\n]*/.exec(source);
  if (!opening) return null;
  if (before.attrs.language !== node.attrs.language) {
    source = opening[1]! + String(node.attrs.language ?? "") + source.slice(opening[0].length);
  }
  if (before.content.eq(node.content)) return source;
  // The last save may have lengthened or closed the fence without changing
  // the live node's style. At EOF an unclosed fence can end in just a newline.
  const head = source.split("\n", 1)[0]!;
  const end = source.lastIndexOf("\n");
  const last = end < 0 ? "" : source.slice(end);
  const close = /^\n {0,3}(`{3,}|~{3,})[ \t]*$/.exec(last)?.[1]?.startsWith(opening[2]!);
  const suffix = close || last === "\n" ? last : "";
  const value = node.textContent;
  const body = fenceBody(value, before, source, suffix);
  // CommonMark discards a terminating newline, even without a closing fence.
  const ending = suffix || (value.endsWith("\n") ? "\n" : "");
  return head + (body ? `\n${body}` : "") + ending;
}
