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

/**
 * Counts the choices made, so whatever shows or depends on one reads again;
 * and the builds finished, since a build is what says which engine an rc file
 * picked.
 */
export const useEngineChoices = create<{ revision: number; built: number }>(() => ({ revision: 0, built: 0 }));
export const engineChoicesChanged = () => useEngineChoices.setState((state) => ({ revision: state.revision + 1 }));
export const engineBuilt = () => useEngineChoices.setState((state) => ({ built: state.built + 1 }));

type EngineChange = { previous: string | null; latexmkrc: boolean; undo: number };

async function write(projectRoot: string, document: string, engine: string | null): Promise<EngineChange> {
  const change = await invoke<EngineChange>("set_document_engine", { projectRoot, document, engine });
  engineChoicesChanged();
  return change;
}

/**
 * Keep `engine` for `document` (`null` follows the project again), with an
 * Undo, and run `then` after the choice and after its undo, with the change
 * that names what a rebuild is of.
 */
export function chooseDocumentEngine(
  projectRoot: string, document: string, engine: string | null, then?: (change: number) => Promise<unknown>,
) {
  return showingErrors(async () => {
    const { latexmkrc, undo } = await write(projectRoot, document, engine);
    const name = engine ? engineName(engine) : null;
    // With an rc file the choice is kept, and what it builds with is the file's say.
    const kept = latexmkrc
      ? i18n._(msg`Saved for ${document}. The project's latexmkrc may override it.`)
      : name ? i18n._(msg`${document} now builds with ${name}.`) : i18n._(msg`${document} now follows the project's engine.`);
    showNotice(
      kept,
      i18n._(msg`Build`),
      {
        label: i18n._(msg`Undo`),
        onClick: () => void showingErrors(async () => {
          // Refused once the document was chosen for again, renamed or deleted.
          const restored = await invoke<number>("undo_document_engine", { projectRoot, document, change: undo });
          engineChoicesChanged();
          await then?.(restored);
        }),
      },
    );
    await then?.(undo);
  });
}
