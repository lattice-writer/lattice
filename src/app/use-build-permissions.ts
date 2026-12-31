/**
 * What a build asks the writer's permission for: the project's latexmkrc,
 * which it did not run, asked about as soon as a build says so, and shell
 * escape, offered beside the error that needs it.
 */
import { useEffect, type Dispatch, type SetStateAction } from "react";
import type { ProjectSnapshot } from "../app-types";
import type { CompileDiagnostic } from "../build/compile-diagnostics";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { showingErrors } from "./notify";
import type { useBuildPipeline } from "./use-build-pipeline";

export const LATEXMKRC_QUESTION = "latexmkrc-question";

// The question and what an Allow does stay out of the startup bundle, as shell
// escape's do. Outside the hook: the React Compiler cannot lower `import()`.
const loadQuestion = () => import("./latexmkrc-question");
const loadManifestWriter = () => import("./update-project-manifest");

export function useBuildPermissions(
  project: ProjectSnapshot | null,
  setProject: Dispatch<SetStateAction<ProjectSnapshot | null>>,
  { build: lastBuild, runBuild }: Pick<ReturnType<typeof useBuildPipeline>, "build" | "runBuild">,
) {
  const root = project?.root;
  const projectId = project?.manifest.projectId;
  const name = project?.manifest.name;
  useEffect(() => {
    const refused = lastBuild?.diagnostics.find((item) => item.code === "latexmkrc-not-run" && item.params?.ask === "true");
    if (!refused || !root || !projectId || name === undefined) {
      dismissAppToastByDedupeKey(LATEXMKRC_QUESTION);
      return;
    }
    let current = true;
    void showingErrors(async () => {
      const { askLatexmkrc } = await loadQuestion();
      if (current) askLatexmkrc({ root, projectId, name }, refused, () => void runBuild(true, { requested: true }));
    });
    return () => { current = false; };
  }, [lastBuild, root, projectId, name, runBuild]);

  /** Allow what `diagnostic` needs, and build again. */
  return (diagnostic: CompileDiagnostic) => void showingErrors(async () => {
    if (!root || !projectId) return;
    if (diagnostic.code === "latexmkrc-not-run") {
      const { answerLatexmkrc } = await loadQuestion();
      if (!await answerLatexmkrc({ root, projectId }, diagnostic, true)) return;
    } else {
      const { updateProjectManifest } = await loadManifestWriter();
      await updateProjectManifest({ trusted: true, shownProject: projectId }, setProject);
    }
    await runBuild(true, { requested: true, sound: true });
  });
}
