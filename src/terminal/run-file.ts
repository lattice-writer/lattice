/**
 * Which files the Build button runs instead of building, and the commands
 * the writer chose for them. The kinds are lattice-core's `run_file::kind_of`
 * (src-tauri/lattice-core/src/run_file.rs), which also owns the default
 * command and the quoting; the page needs only the yes or no, in time to
 * draw the button. A `.tex` or `.typ` file is a document and always builds.
 *
 * A chosen command is kept in this app's own storage, by project folder and
 * then path in it, never read from the project: opening a project must not
 * be able to choose what Run types into a shell.
 */
import { sharedSetting, useSharedSetting } from "../settings/shared-setting";

/* eslint-disable lingui/no-unlocalized-strings -- file extensions and storage keys */
const EXTENSIONS = new Set([
  "py", "sh", "bash", "zsh", "r", "jl", "js", "mjs", "cjs", "ts", "mts", "go", "java", "lua", "rb", "pl", "gp", "gnuplot", "plt",
]);

/** A file the Run button knows a default command for. */
export function isRunnableKind(path: string): boolean {
  const name = path.split("/").pop() ?? path;
  const lower = name.toLowerCase();
  if (lower === "makefile" || lower === "gnumakefile") return true;
  const dot = name.lastIndexOf(".");
  return dot > 0 && EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

/** A LaTeX or Typst file: it builds, and no run command is kept for it. */
export function isDocumentPath(path: string): boolean {
  const lower = path.toLowerCase();
  return lower.endsWith(".tex") || lower.endsWith(".typ");
}

/** Project folder, then path in it, then the command as typed (`{file}` stands for the quoted path). */
export type RunCommands = Record<string, Record<string, string>>;

export const RUN_COMMANDS_KEY = "lattice.run-commands.v1";

/** Strings only, and only non-empty ones. */
export function normalizeRunCommands(value: unknown): RunCommands {
  const out: RunCommands = {};
  if (typeof value !== "object" || value === null) return out;
  for (const [root, files] of Object.entries(value)) {
    if (typeof files !== "object" || files === null) continue;
    const kept: Record<string, string> = {};
    for (const [path, command] of Object.entries(files)) {
      const trimmed = typeof command === "string" ? command.trim() : "";
      if (trimmed) kept[path] = trimmed;
    }
    if (Object.keys(kept).length) out[root] = kept;
  }
  return out;
}

export const runCommandsStore = sharedSetting<RunCommands>(RUN_COMMANDS_KEY, () => {
  try {
    const stored = localStorage.getItem(RUN_COMMANDS_KEY);
    return normalizeRunCommands(stored ? JSON.parse(stored) : null);
  } catch {
    return {};
  }
});

export const useRunCommands = () => useSharedSetting(runCommandsStore);

export function storedRunCommand(root: string, path: string, commands: RunCommands = runCommandsStore.get()): string | null {
  return commands[root]?.[path] ?? null;
}

/** Whether the Run button runs `path`: a code file, or any file its writer gave a command. Documents always build. */
export function isRunnable(root: string, path: string, commands: RunCommands = runCommandsStore.get()): boolean {
  return !isDocumentPath(path) && (isRunnableKind(path) || storedRunCommand(root, path, commands) !== null);
}

/** Choose `command` for `path`, or with null go back to the default; a project with no choice left keeps no entry. */
export function setRunCommand(root: string, path: string, command: string | null) {
  runCommandsStore.set((current) => {
    const next = normalizeRunCommands({ ...current, [root]: { ...current[root], ...(command?.trim() ? { [path]: command.trim() } : {}) } });
    if (!command?.trim()) {
      const files = { ...current[root] };
      delete files[path];
      return normalizeRunCommands({ ...current, [root]: files });
    }
    return next;
  });
}
