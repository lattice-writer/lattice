/**
 * A divider that opens a file, with another further down, is how frontmatter is
 * spelled: saved as written, the text between them would reopen as the file's
 * header. The opening line is spelled so that it opens nothing; a file's own
 * frontmatter is a source block and stays as it is.
 */
import type { Node as PmNode } from "@tiptap/pm/model";
import { markdownFrontmatterEnd } from "../../../app-utils";

/** The first block with Markdown of its own: an empty paragraph has none. */
export const firstWritten = (nodes: readonly PmNode[]) => nodes.find((node) => node.type.name !== "paragraph" || node.childCount > 0);

/**
 * `source`, the opening of `body` written from `node`: a divider's `---` as
 * `----`, and a paragraph's `+++`, TOML's spelling of the same, escaped.
 */
export function keptOutOfFrontmatter(source: string, body: string, node: PmNode | undefined): string {
  if (node?.type.name !== "horizontalRule" && node?.type.name !== "paragraph") return source;
  return markdownFrontmatterEnd(body) ? source.replace(/---|\+\+\+/, (fence) => (fence === "---" ? "----" : "\\+++")) : source;
}

/** The saved `entries` with the first spelled out of frontmatter, or null where it already is. */
export function openedAsBody<Entry extends { node: PmNode; source: string; gapBefore: string }>(entries: readonly Entry[], trailing: string): Entry[] | null {
  const [head, ...rest] = entries;
  if (!head) return null;
  const body = entries.map((entry) => entry.gapBefore + entry.source).join("") + trailing;
  const source = keptOutOfFrontmatter(head.source, body, head.node);
  return source === head.source ? null : [{ ...head, source }, ...rest];
}
