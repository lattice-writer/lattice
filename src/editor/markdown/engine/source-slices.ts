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
