/**
 * The rtex live preview of a project whose main document builds with LuaLaTeX:
 * whether it runs, and the session while it does.
 *
 * It is offered only there (the document's own engine, else the project's;
 * with an rc file, what its last build used), and is on
 * unless the writer turns it off (Settings › Builds; see
 * loadLivePreviewEnabled). This hook is all that loads with the app. The
 * first such project opened downloads the pinned rtex in the background
 * once the window is idle (the host verifies it), then loads the renderer's
 * chunk and starts rtex on the project's main document. A Mac that cannot run
 * it downloads nothing, and a failed download leaves the normal build alone:
 * neither shows over the PDF, only in Settings. Leaving the project,
 * switching the engine or turning it off stops rtex.
 *
 * rtex that exits on its own (it crashed, macOS ended it, or the host lost
 * it) is started again at once, so a writer sees "Starting live preview…"
 * rather than a preview that stays stopped. A fourth exit within five
 * minutes ends that: the pill says why, and clicking it starts over.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { ProjectSnapshot } from "../app-types";
import { hostErrorMessage } from "../app-utils";
import { flattenProjectPaths } from "../build/compile-diagnostics";
import { whenIdle } from "../app/effect-helpers";
import { useLatestRef } from "../hooks/use-latest-ref";
import { chunk } from "../lib/lazy-chunk";
import { onProjectFilesChanged } from "../project/project-files-changed";
import { disableLivePreviewEverywhere, loadLivePreviewEnabled, persistLivePreviewEnabled } from "../settings/app-settings";
import type { LivePreviewSession } from "./live-preview-session";
import { useFlashtexPreview } from "./flashtex-preview";
import { useMainDocumentEngine } from "../build/use-main-document-engine";

/** The renderer and its session: loaded only once live preview is on. */
export const loadLivePreviewModule = chunk(() => import("./live-preview-chunk"));

export type LivePreviewInstall = { supported: boolean; lualatex: boolean; installed: boolean; version: string };
type InstallProgress = { stage: "downloading" | "verifying" | "complete"; progress: number };

export type LivePreviewState =
  | { kind: "off" }
  | { kind: "downloading"; progress: number }
  | { kind: "starting" }
  | { kind: "running"; session: LivePreviewSession }
  /** rtex could not start, or kept exiting after being started again. */
  | { kind: "failed"; message: string }
  /** Not a Mac, or no working LuaLaTeX: nothing downloaded. */
  | { kind: "unavailable" }
  /** rtex could not be downloaded (offline, say); builds go on as usual. */
  | { kind: "download-failed"; message: string };

/** What the build pipeline tells the session (see LivePreviewSession). */
export type LivePreviewBuildHooks = Pick<
  LivePreviewSession, "noteSaved" | "buildStarted" | "buildFinished" | "baseLoading" | "baseShown" | "basePageCount" | "getSnapshot"
>;

const OFF: LivePreviewState = { kind: "off" };
const STARTING: LivePreviewState = { kind: "starting" };

export function useLivePreview({ project, activeFile, source, savedSource }: {
  project: ProjectSnapshot | null;
  activeFile: string;
  source: string;
  savedSource: string;
}) {
  const root = project?.root ?? null;
  const rootDocuments = project?.manifest.rootDocuments;
  const mainFile = (rootDocuments?.find((document) => document.isDefault) ?? rootDocuments?.[0])?.path ?? null;
  const engine = useMainDocumentEngine(root, mainFile, project?.manifest.engine);
  const available = engine === "lualatex";
  const [enabledFor, setEnabledFor] = useState<{ root: string | null; enabled: boolean }>({ root: null, enabled: false });
  const enabled = enabledFor.root === root ? enabledFor.enabled : Boolean(root && loadLivePreviewEnabled(root));
  if (enabledFor.root !== root) setEnabledFor({ root, enabled });
  const [attempt, setAttempt] = useState(0);
  /** When rtex was last started again on its own for `root`, newest last. */
  const restarts = useRef<{ root: string | null; at: number[] }>({ root: null, at: [] });
  /** Each run's state under the key of the run it belongs to: another run's is not shown. */
  const [run, setRun] = useState<{ key: string; state: LivePreviewState }>({ key: "", state: OFF });
  /** The running session, for the build pipeline's calls; null otherwise. */
  const buildHooks = useRef<LivePreviewBuildHooks | null>(null);
  const projectRef = useLatestRef(project);
  // The FlashTeX spike for pdfLaTeX projects, behind a developer flag (flashtex-preview.ts).
  useFlashtexPreview({ project, activeFile, source, engine });

  const active = Boolean(root && available && enabled && mainFile);
  const runKey = active ? `${root}\n${mainFile}\n${attempt}` : "";
  const runKeyRef = useLatestRef(runKey);
  const state = useMemo<LivePreviewState>(
    () => (!active ? OFF : run.key === runKey ? run.state : STARTING),
    [active, run, runKey],
  );
  useEffect(() => {
    if (!runKey || !root || !mainFile) return;
    const setState = (next: LivePreviewState) => setRun({ key: runKey, state: next });
    let cancelled = false;
    let cancelIdle = () => {};
    let session: LivePreviewSession | null = null;
    void (async () => {
      const install = await invoke<LivePreviewInstall>("live_preview_status");
      if (cancelled) return;
      if (!install.supported || !install.lualatex) {
        setState({ kind: "unavailable" });
        return;
      }
      if (!install.installed) {
        // Not while the project is still opening: its first build, the file
        // tree and the agent come first.
        await new Promise<void>((resolve) => { cancelIdle = whenIdle(resolve, 5_000, 2_000); });
        if (cancelled) return;
        setState({ kind: "downloading", progress: 0 });
        const onProgress = new Channel<InstallProgress>();
        onProgress.onmessage = (progress) => {
          if (!cancelled && progress.stage === "downloading") setState({ kind: "downloading", progress: progress.progress });
        };
        try {
          await invoke("live_preview_install", { onProgress });
        } catch (reason) {
          if (!cancelled) setState({ kind: "download-failed", message: hostErrorMessage(reason) });
          return;
        }
      }
      if (cancelled) return;
      setState({ kind: "starting" });
      const { LivePreviewSession, watchRestarts } = await loadLivePreviewModule();
      if (cancelled) return;
      const running = new LivePreviewSession(root, mainFile);
      session = running;
      if (restarts.current.root !== root) restarts.current = { root, at: [] };
      watchRestarts(running, restarts.current.at, () => setAttempt((count) => count + 1), (stopped) => {
        // Stop rtex's leftover engines, and the build pipeline's reports to it.
        running.dispose();
        buildHooks.current = null;
        setState(stopped);
      });
      buildHooks.current = session;
      setState({ kind: "running", session });
      await session.start(flattenProjectPaths(projectRef.current?.files ?? []));
    })().catch((reason: unknown) => {
      session?.dispose();
      buildHooks.current = null;
      if (!cancelled) setState({ kind: "failed", message: hostErrorMessage(reason) });
    });
    return () => {
      cancelled = true;
      cancelIdle();
      buildHooks.current = null;
      session?.dispose();
    };
  }, [mainFile, projectRef, root, runKey]);

  const session = state.kind === "running" ? state.session : null;
  // The open file as it is typed, and as it is on disk.
  useEffect(() => {
    session?.noteText(activeFile, source, savedSource);
  }, [activeFile, savedSource, session, source]);
  // The rest of the project as the watcher sees it change: an Overleaf pull,
  // the agent, another editor.
  useEffect(() => {
    if (!session || !root) return;
    return onProjectFilesChanged(root, (paths) => (
      session.noteFilesChanged(paths, flattenProjectPaths(projectRef.current?.files ?? []))
    ));
  }, [projectRef, root, session]);

  const setEnabled = useCallback((next: boolean) => {
    if (!root) return;
    persistLivePreviewEnabled(root, next);
    setEnabledFor({ root, enabled: next });
  }, [root]);
  const retry = useCallback(() => {
    restarts.current.at.length = 0;
    setAttempt((count) => count + 1);
  }, []);
  /**
   * Delete rtex and its build folders and start again, which downloads it
   * afresh: what a first layout that never comes offers. Live preview stays
   * on.
   */
  const reinstall = useCallback(async () => {
    try {
      // The host stops every rtex first and waits for it to be gone.
      await invoke<LivePreviewInstall>("live_preview_remove");
    } catch (reason) {
      // A download still under way, or files macOS would not delete: say
      // so, rather than start the same rtex again.
      const error = hostErrorMessage(reason);
      setRun({ key: runKeyRef.current, state: { kind: "failed", message: t`Could not reinstall live preview: ${error}` } });
      return;
    }
    restarts.current.at.length = 0;
    setAttempt((count) => count + 1);
  }, [runKeyRef]);
  /** Turn live preview off everywhere and delete rtex and its build folders. */
  const remove = useCallback(async () => {
    disableLivePreviewEverywhere();
    setEnabledFor({ root, enabled: false });
    return invoke<LivePreviewInstall>("live_preview_remove");
  }, [root]);

  // One identity while nothing here changes: the PDF panel and Settings take
  // it, and typing re-renders App on every keystroke.
  return useMemo(
    () => ({ available, enabled, state, setEnabled, retry, reinstall, remove, buildHooks }),
    [available, enabled, reinstall, remove, retry, setEnabled, state],
  );
}

export type LivePreview = ReturnType<typeof useLivePreview>;
