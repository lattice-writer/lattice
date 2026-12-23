import { useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useEngineChoices } from "./document-engine";
import { flashtexPreviewWanted } from "../live-preview/flashtex-preview";

type Answer = { key: string; engine: string };

/**
 * The engine the main document builds with: its own choice, else the
 * project's. `undefined` until the backend answers, so nothing that needs one
 * engine starts on a guess.
 * A project with no main document has the project's.
 */
export function useMainDocumentEngine(root: string | null, mainFile: string | null, projectEngine: string | undefined) {
  const revision = useEngineChoices((state) => state.revision);
  const key = `${root}\n${mainFile}\n${projectEngine}\n${revision}`;
  const [answer, setAnswer] = useReducer((_: Answer | null, next: Answer) => next, null);
  useEffect(() => {
    if (!root || !mainFile) return;
    let disposed = false;
    invoke<string>("main_document_engine", { projectRoot: root })
      .then((engine) => {
        // Only LuaLaTeX's live preview and the flagged FlashTeX one act on the
        // answer; for anyone else it would be one more render of the app at startup.
        const acted = engine === "lualatex" || flashtexPreviewWanted();
        if (!disposed && acted) setAnswer({ key, engine });
      })
      .catch(() => {});
    return () => { disposed = true; };
  }, [key, root, mainFile]);
  if (!root || !mainFile) return projectEngine;
  return answer?.key === key ? answer.engine : undefined;
}
