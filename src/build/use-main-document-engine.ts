import { useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useEngineChoices } from "./document-engine";

type Answer = { key: string; engine: string };

const askers = new Set<() => void>();

/**
 * A build ran, which can follow a change to whether the project's latexmkrc
 * may run, and with it whether that file or the document's choice picks the
 * engine.
 */
export function recheckMainDocumentEngine() {
  askers.forEach((ask) => ask());
}

/**
 * The engine the main document builds with: its own choice, else the
 * project's. `undefined` until the backend answers, so nothing that needs one
 * engine starts on a guess.
 * A project with no main document has the project's.
 *
 * It runs on every App render, so it hears of a new choice through a
 * subscription rather than a store hook, which the startup budget would count
 * each time (scripts/perf-bench/budgets.json).
 */
export function useMainDocumentEngine(root: string | null, mainFile: string | null, projectEngine: string | undefined) {
  const key = `${root}\n${mainFile}\n${projectEngine}`;
  const [answer, setAnswer] = useReducer((_: Answer | null, next: Answer | null) => next, null);
  useEffect(() => {
    if (!root || !mainFile) return;
    let disposed = false;
    let asked = 0;
    const ask = () => {
      asked += 1;
      const mine = asked;
      invoke<string>("main_document_engine", { projectRoot: root })
        .then((engine) => { if (!disposed && mine === asked) setAnswer({ key, engine }); })
        .catch(() => {});
    };
    ask();
    askers.add(ask);
    const unsubscribe = useEngineChoices.subscribe(() => {
      setAnswer(null);
      ask();
    });
    return () => { disposed = true; askers.delete(ask); unsubscribe(); };
  }, [key, root, mainFile]);
  if (!root || !mainFile) return projectEngine;
  return answer?.key === key ? answer.engine : undefined;
}
