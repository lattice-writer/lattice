/**
 * What a build asks the writer's permission for: the project's latexmkrc,
 * which it did not run, asked about as soon as a build says so, and shell
 * escape, offered beside the error that needs it.
 */
import { useCallback, useEffect, useRef, type Dispatch, type SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectManifest, ProjectSnapshot } from "../app-types";
import type { CompileDiagnostic } from "../build/compile-diagnostics";
import { recheckMainDocumentEngine } from "../build/use-main-document-engine";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { showingErrors } from "./notify";
import { SHELL_ESCAPE_QUESTION } from "./shell-escape-offer";
import type { useBuildPipeline } from "./use-build-pipeline";

export const LATEXMKRC_QUESTION = "latexmkrc-question";

// The question stays out of the startup bundle, as shell escape's does.
// Outside the hook: the React Compiler cannot lower `import()`.
const loadQuestion = () => import("./latexmkrc-question");

const stillShows = (project: ProjectSnapshot | null, root: string, projectId: string) =>
  project?.root === root && project.manifest.projectId === projectId;

export function useBuildPermissions(
  project: ProjectSnapshot | null,
  setProject: Dispatch<SetStateAction<ProjectSnapshot | null>>,
  { build: lastBuild, runBuild }: Pick<ReturnType<typeof useBuildPipeline>, "build" | "runBuild">,
) {
  const root = project?.root;
  const projectId = project?.manifest.projectId;
  const name = project?.manifest.name;
  // Read after an await, when the window may show another project: an Allow
  // must neither change nor build that one.
  const shown = useRef(project);
  useEffect(() => { shown.current = project; }, [project]);
  useEffect(() => { if (lastBuild) recheckMainDocumentEngine(); }, [lastBuild]);
  /** Build what asked once more: the file in front may have changed since. */
  const rebuild = useCallback((projectRoot: string, path: string, sound: boolean) =>
    runBuild(true, { requested: true, sound, document: { projectRoot, path } }), [runBuild]);
  useEffect(() => {
    const asked = lastBuild?.rootDocument;
    const refused = lastBuild?.diagnostics.find((item) => item.code === "latexmkrc-not-run" && item.params?.ask === "true");
    if (!refused || !asked || !root || !projectId || name === undefined) {
      dismissAppToastByDedupeKey(LATEXMKRC_QUESTION);
      return;
    }
    let current = true;
    void showingErrors(async () => {
      const { askLatexmkrc } = await loadQuestion();
      if (!current) return;
      askLatexmkrc({ root, projectId, name }, refused, () => {
        if (stillShows(shown.current, root, projectId)) void rebuild(root, asked, false);
      });
    });
    return () => { current = false; };
  }, [lastBuild, root, projectId, name, rebuild]);

  /** Allow what `diagnostic` needs, and build again. */
  return (diagnostic: CompileDiagnostic) => void showingErrors(async () => {
    // The button is drawn from the last build's messages.
    const asked = lastBuild?.rootDocument;
    if (!root || !projectId || !asked) return;
    if (diagnostic.code === "latexmkrc-not-run") {
      const { answerLatexmkrc } = await loadQuestion();
      // Answering takes the window's question down, which may be another project's by now.
      if (!stillShows(shown.current, root, projectId)) return;
      if (!await answerLatexmkrc({ root, projectId }, diagnostic, true)) return;
    } else {
      const manifest = await invoke<ProjectManifest>("answer_shell_escape", { projectRoot: root, projectId, allow: true });
      if (!stillShows(shown.current, root, projectId)) return;
      dismissAppToastByDedupeKey(SHELL_ESCAPE_QUESTION);
      setProject((current) => current && stillShows(current, root, projectId) ? { ...current, manifest } : current);
    }
    if (!stillShows(shown.current, root, projectId)) return;
    await rebuild(root, asked, true);
  });
}
