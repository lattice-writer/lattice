/** The link and footnote labels a file defines, for reading part of it on its own. */
export type Labels = { links: Set<string>; footnotes: Set<string> };

export function collectLabels(node: { type: string; label?: string | null; children?: unknown[] }, labels: Labels) {
  if (node.type === "definition" && node.label) labels.links.add(node.label);
  if (node.type === "footnoteDefinition" && node.label) labels.footnotes.add(node.label);
  for (const child of (node.children ?? []) as (typeof node)[]) collectLabels(child, labels);
}

/**
 * Definitions appended after a run parsed on its own, so references inside it
 * resolve exactly as they do in the whole file.
 */
export function definitionContext(labels: { links: ReadonlySet<string>; footnotes: ReadonlySet<string> }): string {
  const lines = [
    ...[...labels.links].map((label) => `[${label}]: #`),
    ...[...labels.footnotes].map((label) => `[^${label}]: .`),
  ];
  return lines.length ? `\n\n${lines.join("\n\n")}\n` : "";
}
