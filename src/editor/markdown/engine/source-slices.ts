/**
 * Reading the source bytes an mdast node was parsed from.
 */

/** Thrown inside a block the engine cannot model; the block is kept raw. */
export class Unmodelled extends Error {}

/**
 * Only the position is read structurally. (Typed loosely on purpose: other
 * code in the project augments mdast's node unions with its own node types.)
 */
export type Positioned = { position?: { start: { offset?: number }; end: { offset?: number } } };

export const start = (node: Positioned) => node.position?.start.offset;
export const end = (node: Positioned) => node.position?.end.offset;

export function sliceOf(node: Positioned, context: { source: string }): string {
  const from = start(node);
  const to = end(node);
  if (from == null || to == null) throw new Unmodelled();
  return context.source.slice(from, to);
}

/** `node`'s source without its containers' line prefixes and nothing else: a row it spells keeps every other byte. */
export function withoutPrefixes(node: Positioned, context: { source: string; nested: boolean }): string {
  const source = sliceOf(node, context);
  if (!context.nested) return source;
  const from = start(node)!;
  const first = context.source.slice(context.source.lastIndexOf("\n", from - 1) + 1, from);
  // Later lines carry each quote's marker, and spaces where the first line has a list's.
  const prefix = (first.match(/>[ \t]?|[^>]+/g) ?? [])
    // eslint-disable-next-line lingui/no-unlocalized-strings -- regular expression source
    .map((part) => (part.startsWith(">") ? "(?: {0,3}>[ \\t]?)?" : `[ \\t]{0,${part.length}}`))
    .join("");
  return source.replace(new RegExp(`\n${prefix}`, "g"), "\n");
}
