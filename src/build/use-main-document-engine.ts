import { useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useEngineChoices } from "./document-engine";

type Answer = { key: string; engine: string };

/**
 * The engine the main document builds with: its own choice, else the
 * project's, which also stands in until the backend answers.
 */
export function useMainDocumentEngine(root: string | null, mainFile: string | null, projectEngine: string | undefined) {
  const revision = useEngineChoices((state) => state.revision);
  const key = `${root}\n${mainFile}\n${projectEngine}\n${revision}`;
  const [answer, setAnswer] = useReducer((current: Answer | null, next: Answer) =>
    current?.key === next.key && current.engine === next.engine ? current : next, null);
  useEffect(() => {
    if (!root || !mainFile) return;
    let disposed = false;
    invoke<string | null>("main_document_engine")
      .then((engine) => { if (!disposed && engine) setAnswer({ key, engine }); })
      .catch(() => {});
    return () => { disposed = true; };
  }, [key, root, mainFile]);
  return answer?.key === key ? answer.engine : projectEngine;
}
