/**
 * What the Run button needs before any terminal code loads: which files are
 * running now (the terminals themselves, with xterm.js, are a chunk of their
 * own: terminal-load.ts), and which file's command is being edited.
 */
import { useSyncExternalStore } from "react";

type Listener = () => void;

function store<T>(initial: T) {
  let value = initial;
  const listeners = new Set<Listener>();
  return {
    get: () => value,
    set(next: T) {
      if (Object.is(next, value)) return;
      value = next;
      for (const listener of [...listeners]) listener();
    },
    subscribe: (listener: Listener) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
}

const NONE: readonly string[] = [];

/** The project files whose runs are going now, by project-relative path. */
export const runningFiles = store<readonly string[]>(NONE);

export const useRunningFiles = () => useSyncExternalStore(runningFiles.subscribe, runningFiles.get);

/** Replace the running set, keeping the old array when nothing changed so listeners stay quiet. */
export function setRunningFiles(files: readonly string[]) {
  const current = runningFiles.get();
  if (current.length === files.length && current.every((file, index) => file === files[index])) return;
  runningFiles.set(files.length ? files : NONE);
}

/** The file (in the project at `root`) whose run command the dialog is editing, or null. */
export const runCommandEditor = store<{ root: string; path: string } | null>(null);
