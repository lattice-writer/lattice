import { lazy, useSyncExternalStore } from "react";
import { LazyMount } from "../components/lazy-mount";
import { runCommandEditor } from "./run-state";

const RunCommandDialog = lazy(() => import("./run-command-dialog").then((module) => ({ default: module.RunCommandDialog })));

/** The dialog (a chunk of its own) opens when `runCommandEditor` names a file. */
export function RunCommandDialogHost() {
  const editing = useSyncExternalStore(runCommandEditor.subscribe, runCommandEditor.get);
  return (
    <LazyMount when={editing !== null}>
      {editing !== null && <RunCommandDialog key={editing.path} projectRoot={editing.root} path={editing.path} onClose={() => runCommandEditor.set(null)} />}
    </LazyMount>
  );
}
