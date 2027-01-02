import { useCallback, type Dispatch, type RefObject, type SetStateAction } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { toMessage } from "../app-utils";
import { joinList } from "../i18n";
import { logAction } from "../telemetry/app-notify";
import { showError } from "./notify";
import { recordedDocument, type ImportConflictRequest, type NameConflict, type ProjectImport } from "./project-import";
import { IMPORT_TOAST, withImportProgress } from "./project-import-progress";
import type { ProjectTreeDeps } from "./use-project-tree";

type ProjectImportsDeps = {
  depsRef: RefObject<ProjectTreeDeps>;
  projectRoot: string | undefined;
  allowViewState: ProjectTreeDeps["documents"]["viewStates"]["allow"];
  reconcileProjectTree: ProjectTreeDeps["projectState"]["reconcileProjectTree"];
  revealInTree: (paths: string[]) => void;
  /** The tree's busy flag, highlighted drop folder and question about names already taken. */
  assetImportingRef: RefObject<boolean>;
  setAssetImporting: Dispatch<SetStateAction<boolean>>;
  setAssetDropTarget: Dispatch<SetStateAction<string | null>>;
  setImportConflict: Dispatch<SetStateAction<ImportConflictRequest | null>>;
};

/** The project tree's imports from outside the project: figures, sources, and any files or folders. */
export function useProjectImports({
  depsRef, projectRoot, allowViewState, reconcileProjectTree, revealInTree,
  assetImportingRef, setAssetImporting, setAssetDropTarget, setImportConflict,
}: ProjectImportsDeps) {
  const { t } = useLingui();
  /** Copy figures into `targetDirectory`; resolves the paths they landed at (none on failure). */
  const importAssets = useCallback(async (
    paths: string[], targetDirectory = "figures", recordFor = "",
  ): Promise<string[]> => {
    if (!paths.length || assetImportingRef.current) return [];
    setAssetImporting(true);
    const trace = logAction(t`Figures`, t`Import figures`, joinList(paths));
    const run = async () => {
      const imported = await invoke<string[]>("import_project_assets", {
        paths, targetDirectory, projectRoot, ...recordedDocument(recordFor),
      });
      for (const importedPath of imported) allowViewState(importedPath);
      await depsRef.current.library.refreshProject();
      const count = imported.length;
      trace.ok(targetDirectory
        ? count === 1 ? t`Imported ${count} figure into ${targetDirectory}.` : t`Imported ${count} figures into ${targetDirectory}.`
        : count === 1 ? t`Imported ${count} figure into the project root.` : t`Imported ${count} figures into the project root.`);
      return imported;
    };
    return run().catch((reason: unknown) => {
      trace.fail(reason);
      return [];
    }).finally(() => {
      setAssetImporting(false);
      setAssetDropTarget(null);
    });
  }, [allowViewState, assetImportingRef, depsRef, projectRoot, setAssetDropTarget, setAssetImporting, t]);

  /**
   * Run an import into the project tree and settle what it added: re-admit
   * the paths to view-state memory, then refresh the tree and history. A
   * failure goes to `fail`, or an error toast.
   */
  const importIntoProject = useCallback(async (
    run: () => Promise<string[]>,
    fail?: (reason: unknown) => void,
  ): Promise<string[]> => {
    if (assetImportingRef.current) return [];
    setAssetImporting(true);
    const settle = async () => {
      const imported = await run();
      for (const path of imported) allowViewState(path);
      await reconcileProjectTree();
      await depsRef.current.library.refreshHistory();
      return imported;
    };
    return settle().catch((reason: unknown) => {
      if (fail) fail(reason);
      else showError(toMessage(reason));
      return [];
    }).finally(() => {
      setAssetImporting(false);
      setAssetDropTarget(null);
    });
  }, [allowViewState, assetImportingRef, depsRef, reconcileProjectTree, setAssetDropTarget, setAssetImporting]);

  const importSources = useCallback(async (paths: string[], targetDirectory = "") => (
    paths.length ? importIntoProject(() => (
      invoke<string[]>("import_project_sources", { paths, targetDirectory, projectRoot })
    )) : []
  ), [importIntoProject, projectRoot]);

  /**
   * Bring files and folders from the Mac into `targetDirectory` ("" is the
   * project root): Finder drops onto the tree and Import files… alike. The
   * backend routes each file on content (UTF-8 text through the transaction
   * log, the rest copied). Names the target already has are asked about once
   * for the whole batch; a long copy shows its progress; what landed is
   * summarized and selected in the tree. Nothing opens.
   */
  const importEntries = useCallback(async (paths: string[], targetDirectory: string) => {
    if (!paths.length) return;
    const trace = logAction(t`Project`, t`Import files`, joinList(paths), "import-files");
    const request = (conflict?: NameConflict) => withImportProgress(t`Project`, t`Importing files…`, () => (
      invoke<ProjectImport>("import_project_files", {
        paths, targetDirectory, projectRoot, ...(conflict ? { conflict } : {}),
      })
    ));
    const landed: { result?: ProjectImport } = {};
    await importIntoProject(async () => {
      let result = await request();
      if (result.conflicts.length) {
        const choice = await new Promise<NameConflict | null>((resolve) => setImportConflict({
          names: result.conflicts,
          targetDirectory,
          answer: (answer) => {
            setImportConflict(null);
            resolve(answer);
          },
        }));
        if (!choice) return [];
        result = await request(choice);
      }
      landed.result = result;
      return result.files.map((file) => file.path);
    }, (reason) => trace.fail(reason, { dedupeKey: IMPORT_TOAST }));
    const { result } = landed;
    if (!result) {
      trace.finish("cancelled");
      return;
    }
    const { entries, skipped } = result;
    trace.enrich({ entries: entries.length, files: result.files.length, skipped: skipped.length });
    const [entry] = entries;
    const name = entry?.split("/").at(-1) ?? "";
    const count = entries.length;
    const title = !count ? t`Nothing imported`
      : targetDirectory
        ? count === 1 ? t`Imported “${name}” into ${targetDirectory}` : t`Imported ${count} items into ${targetDirectory}`
        : count === 1 ? t`Imported “${name}” into the project root` : t`Imported ${count} items into the project root`;
    const skippedCount = skipped.length;
    const detail = skippedCount === 1 ? t`Skipped “${skipped[0]}”, which is already there.`
      : skippedCount ? t`Skipped ${skippedCount} items that are already there.` : undefined;
    trace.ok(title, { detail, dedupeKey: IMPORT_TOAST });
    if (!count) return;
    revealInTree(entries);
    // As with a new file, a live-synced Overleaf project gets the imports now
    // rather than at the next save or poll; other modes sync them as usual.
    const { overleaf } = depsRef.current;
    if (overleaf.link && overleaf.syncMode === "live") void overleaf.syncRef.current({ auto: true });
  }, [depsRef, importIntoProject, projectRoot, revealInTree, setImportConflict, t]);

  return { importAssets, importIntoProject, importSources, importEntries };
}
