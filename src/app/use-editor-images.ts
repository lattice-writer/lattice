import { useEffect, useRef, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { OpenDocuments } from "./use-open-documents";

/** What `tidy_editor_images` did (lattice-core's `editor_images.rs` `Report`). */
type EditorImageReport = { held: string[]; restored: string[]; removed: string[]; kept: string[] };

/** After the text stops changing, as long as it takes to be sure it is not mid-edit. */
const HOLD_DELAY_MS = 500;
/** How long a closing project waits for an Overleaf sync to finish before it settles anyway. */
const SYNC_WAIT_MS = 30_000;
const SYNC_POLL_MS = 250;

const tidy = (projectRoot: string, pass: "hold" | "settle", buffers: string[]) => (
  invoke<EditorImageReport>("tidy_editor_images", { projectRoot, pass, buffers })
);

/**
 * Looks after the images the Markdown editor saved into the project: once
 * nothing mentions one, lattice-core moves it out of the tree (and back when
 * the text mentions it again), and sends it to the Trash when the document or
 * the project closes. See `project/editor_images.rs`; the native app does the
 * same through the same calls.
 *
 * Only the document in front has a buffer here: every other open file was
 * saved when it left the front.
 */
export function useEditorImages(
  projectRoot: string | undefined,
  { text, tabs, live: { text: textRef, file: activeFileRef } }: Pick<OpenDocuments, "text" | "tabs" | "live">,
  overleafSyncingRef: RefObject<boolean>,
  refreshProject: () => Promise<unknown>,
) {
  const refreshRef = useRef(refreshProject);
  refreshRef.current = refreshProject;

  const run = (pass: "hold" | "settle", root: string) => tidy(root, pass, [textRef.current])
    .then((report) => {
      if (report.held.length + report.restored.length + report.removed.length > 0) return refreshRef.current();
      return undefined;
    })
    .catch(() => undefined);
  const runRef = useRef(run);
  runRef.current = run;

  // The text as the last commit left it: a project's cleanup runs after the
  // next project's first render, when `text` is already the other one's.
  const lastText = useRef(text);
  useEffect(() => { lastText.current = text; });

  // Opening a project settles what an earlier run left behind (a crash, an
  // image saved but never inserted); leaving it settles what this one did.
  useEffect(() => {
    if (!projectRoot) return undefined;
    const root = projectRoot;
    void runRef.current("settle", root);
    return () => {
      const buffer = lastText.current;
      void (async () => {
        const waitUntil = Date.now() + SYNC_WAIT_MS;
        while (overleafSyncingRef.current && Date.now() < waitUntil) {
          await new Promise((resolve) => setTimeout(resolve, SYNC_POLL_MS));
        }
        await tidy(root, "settle", [buffer]).catch(() => undefined);
      })();
    };
  }, [overleafSyncingRef, projectRoot]);

  useEffect(() => {
    if (!projectRoot) return undefined;
    const timer = setTimeout(() => { void runRef.current("hold", projectRoot); }, HOLD_DELAY_MS);
    return () => clearTimeout(timer);
  }, [projectRoot, text]);

  // A document that left the tabs is closed: settle what it left unmentioned.
  const openTabs = useRef(tabs);
  useEffect(() => {
    const closed = openTabs.current.some((tab) => !tabs.includes(tab));
    openTabs.current = tabs;
    if (closed && projectRoot) void runRef.current("settle", projectRoot);
  }, [projectRoot, tabs]);

  /** The open buffer, unless `path` (a file or a folder) holds the document it belongs to. */
  const bufferOutside = (path: string) => {
    const open = activeFileRef.current;
    return open === path || open.startsWith(`${path}/`) ? [] : [textRef.current];
  };

  /** How many saved images deleting `paths` would leave unmentioned, for the confirmation. */
  const countLeavingImages = async (paths: string[]) => {
    let count = 0;
    for (const path of paths) {
      const images = await invoke<string[]>("editor_images_leaving_with", {
        projectRoot, path, buffers: bufferOutside(path),
      }).catch(() => []);
      count += images.length;
    }
    return count;
  };

  /** After `paths` were deleted: their images go with them unless something else mentions them. */
  const settleImagesOf = async (paths: string[]) => {
    if (!projectRoot) return;
    for (const path of paths) {
      await invoke("tidy_editor_images", {
        projectRoot, pass: "settle", buffers: bufferOutside(path), onlyDocumentsUnder: path,
      }).catch(() => undefined);
    }
    await refreshRef.current();
  };

  return { countLeavingImages, settleImagesOf };
}
