/**
 * An imported Paper's two reading files, the full text and the alphaXiv
 * overview, and which of them to show.
 */
import { invoke } from "@tauri-apps/api/core";

export type PaperView = "blog" | "fulltext";

/** The two cached reading files of an imported Paper. */
export function paperDocumentPath(arxivId: string, view: PaperView): string {
  // eslint-disable-next-line lingui/no-unlocalized-strings -- project-relative file path
  return `.research/papers/${arxivId}/${view === "blog" ? "blog.md" : "paper.md"}`;
}

/** The repairs under way or done, by project and rewritten file, each settled once the file is. */
const rewrites = new Map<string, Promise<void>>();
const rewriteKey = (root: string | undefined, path: string) => `${root}\n${path}`;

/** Reads of the Paper's full text in `root` wait out `repair`, which may rewrite it. */
export function rewritingPaper(root: string, arxivId: string, repair: Promise<boolean>): Promise<boolean> {
  const key = rewriteKey(root, paperDocumentPath(arxivId, "fulltext"));
  // One that wrote nothing leaves no read to do again.
  const forget = () => { rewrites.delete(key); };
  rewrites.set(key, repair.then((rewrote) => { if (!rewrote) forget(); }, forget));
  return repair;
}

/** `read` of `path`, after a repair rewriting it; `overtaken` once one began since, so the value may be older. */
export async function readPastRewrite<T>(root: string | undefined, path: string, read: () => Promise<T>) {
  const key = rewriteKey(root, path);
  const before = rewrites.get(key);
  if (before) await before;
  const value = await read();
  return { value, overtaken: () => { const now = rewrites.get(key); return now !== undefined && now !== before; } };
}

/**
 * A Paper's full text and overview, read from the local library. They are
 * independent: an arxiv2md conversion can fail while alphaXiv still supplied
 * a useful blog, so keep either readable result rather than letting one
 * rejection discard the other. Library rows stay local on open — refreshing
 * alphaXiv in the foreground made a cached Paper switch wait on the network.
 */
export async function readPaperDocuments(arxivId: string, root: string | undefined) {
  const { value: [fullText, blog], overtaken } = await readPastRewrite(root, paperDocumentPath(arxivId, "fulltext"), () => (
    Promise.allSettled([
      invoke<string>("read_paper", { arxivId }),
      invoke<string | null>("read_paper_blog_local", { arxivId }),
    ])
  ));
  return {
    markdown: fullText.status === "fulfilled" ? fullText.value : "",
    blog: blog.status === "fulfilled" ? blog.value : null,
    failure: fullText.status === "rejected" ? fullText.reason as unknown : null,
    overtaken,
  };
}

/**
 * The view a Paper opens in: the one last shown for it when that file is
 * readable, else its full text, and the overview only when there is no full
 * text. A Paper opened for the first time is read from its own first page.
 */
export function preferredPaperView(remembered: PaperView | undefined, markdown: string, blog: string | null): PaperView {
  if (remembered === "blog" && blog) return "blog";
  return markdown || !blog ? "fulltext" : "blog";
}
