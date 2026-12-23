/**
 * The LaTeX engine a main document keeps for itself on this computer
 * (lattice-core `project/document_engine.rs`): what its menu and the
 * diagnostics panel's buttons read and write.
 */
import { invoke } from "@tauri-apps/api/core";
import { msg } from "@lingui/core/macro";
import { create } from "zustand";
import { i18n } from "../i18n";
import { showNotice, showingErrors } from "../app/notify";

export type DocumentEngineEntry = { document: string; choice: string | null };
export type DocumentEngineState = {
  target: DocumentEngineEntry;
  current: DocumentEngineEntry | null;
  projectEngine: string;
  latexmkrc: boolean;
  unmatched: { document: string; engine: string }[];
};

export const DOCUMENT_ENGINES = ["pdf", "xelatex", "lualatex"] as const;

export function engineName(engine: string): string {
  return engine === "xelatex" ? "XeLaTeX" : engine === "lualatex" ? "LuaLaTeX" : "pdfLaTeX";
}

/** Counts the choices made, so whatever shows or depends on one reads again. */
export const useEngineChoices = create<{ revision: number }>(() => ({ revision: 0 }));
export const engineChoicesChanged = () => useEngineChoices.setState((state) => ({ revision: state.revision + 1 }));

async function write(projectRoot: string, document: string, engine: string | null): Promise<string | null> {
  const previous = await invoke<string | null>("set_document_engine", { projectRoot, document, engine });
  engineChoicesChanged();
  return previous;
}

/**
 * Keep `engine` for `document` (`null` follows the project again), with an
 * Undo, and run `then` after the choice and after its undo.
 */
export function chooseDocumentEngine(
  projectRoot: string, document: string, engine: string | null, then?: () => Promise<unknown>,
) {
  return showingErrors(async () => {
    const previous = await write(projectRoot, document, engine);
    const name = engine ? engineName(engine) : null;
    showNotice(
      name ? i18n._(msg`${document} now builds with ${name}.`) : i18n._(msg`${document} now follows the project's engine.`),
      i18n._(msg`Build`),
      {
        label: i18n._(msg`Undo`),
        onClick: () => void showingErrors(async () => {
          await write(projectRoot, document, previous);
          await then?.();
        }),
      },
    );
    await then?.();
  });
}
