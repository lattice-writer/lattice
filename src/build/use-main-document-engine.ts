import { useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useEngineChoices } from "./document-engine";

type Answer = { key: string; engine: string | null };

/**
 * The engine the main document builds with: its own choice, else the
 * project's. `undefined` until the backend answers, and while only a build can
 * say (an rc file picks), so nothing that needs one engine starts on a guess.
 * A project with no main document has the project's.
 */
export function useMainDocumentEngine(root: string | null, mainFile: string | null, projectEngine: string | undefined) {
  const revision = useEngineChoices((state) => state.revision);
  // Asked again after a build, but not part of the key: the answer stands meanwhile.
  const built = useEngineChoices((state) => state.built);
  const key = `${root}\n${mainFile}\n${projectEngine}\n${revision}`;
  const [answer, setAnswer] = useReducer((current: Answer | null, next: Answer) =>
    current?.key === next.key && current.engine === next.engine ? current : next, null);
  useEffect(() => {
    if (!root || !mainFile) return;
    let disposed = false;
    invoke<string | null>("main_document_engine", { projectRoot: root })
      .then((engine) => { if (!disposed) setAnswer({ key, engine }); })
      .catch(() => {});
    return () => { disposed = true; };
  }, [key, root, mainFile, built]);
  if (!root || !mainFile) return projectEngine;
  return (answer?.key === key && answer.engine) || undefined;
}
