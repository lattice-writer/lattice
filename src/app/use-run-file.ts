import type { ProjectSnapshot } from "../app-types";
import { loadTerminalPanel } from "../terminal/terminal-load";
import { runCommandEditor } from "../terminal/run-state";
import { isRunnable, storedRunCommand, useRunCommands } from "../terminal/run-file";
import type { TrellisController } from "../trellis/trellis-controller";
import type { OpenDocuments } from "./use-open-documents";

type RunFileInputs = {
  project: ProjectSnapshot | null;
  documents: Pick<OpenDocuments, "file" | "paper" | "asset" | "save">;
  trellis: TrellisController;
  /** What Build did before it followed the file in front. */
  compileAndShowPdf: (force?: boolean, sound?: boolean) => Promise<void>;
};

/**
 * Running a code file instead of building: the files the Build button runs
 * (a code file, or any file with a command its writer chose; `.tex` and
 * `.typ` always build), saved first and then typed into a terminal tab of its
 * own. The command and its quoting are lattice-core's `run_file`, called
 * through the terminal's host commands.
 */
export function useRunFile({ project, documents, trellis, compileAndShowPdf }: RunFileInputs) {
  const root = project?.root ?? "";
  const [commands] = useRunCommands();
  // Read out, not called as `documents.save()`: a method call keys the React
  // Compiler's memo on the whole `documents` object, which is new on every
  // keystroke, so `buildOrRun` changed with it and re-rendered the PDF viewer
  // that takes it as Build.
  const { file, save } = documents;
  const front = documents.paper || documents.asset ? "" : file;

  const runFile = async (path: string) => {
    if (!root || !isRunnable(root, path)) return;
    // The file runs as saved, so what is in the editor goes to disk first.
    if (path === file && !(await save())) return;
    const command = storedRunCommand(root, path);
    const terminals = await loadTerminalPanel();
    await terminals.runFileInTerminal(trellis, path, command);
  };
  const stopRun = (path: string) => {
    loadTerminalPanel.loaded()?.stopFileRun(path);
  };
  const editCommand = (path: string) => {
    runCommandEditor.set({ root, path });
  };
  const runnable = Boolean(front) && isRunnable(root, front, commands);
  return {
    runFile,
    stopRun,
    editCommand,
    /** The file in front, when the Build button runs it. */
    runnableFile: runnable ? front : null,
    /** Build follows the file in front: a code file runs, anything else builds. */
    buildOrRun: (force?: boolean, sound?: boolean) => (runnable ? runFile(front) : compileAndShowPdf(force, sound)),
  };
}
