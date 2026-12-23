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

/** Counts the choices made, so whatever shows or depends on one reads again; `changed` names the last one of each document. */
export const useEngineChoices = create<{ revision: number; changed: Record<string, number> }>(() => ({ revision: 0, changed: {} }));
export const engineKey = (projectRoot: string, document: string) => `${projectRoot}\n${document}`;
export const engineChoicesChanged = (projectRoot?: string, document?: string) => useEngineChoices.setState(({ revision, changed }) => ({
  revision: revision + 1,
  changed: projectRoot && document ? { ...changed, [engineKey(projectRoot, document)]: revision + 1 } : changed,
}));

type EngineChange = { previous: string | null; latexmkrc: boolean; undo: number };

async function write(projectRoot: string, document: string, engine: string | null): Promise<EngineChange> {
  const change = await invoke<EngineChange>("set_document_engine", { projectRoot, document, engine });
  engineChoicesChanged(projectRoot, document);
  return change;
}

/**
 * Keep `engine` for `document` (`null` follows the project again), with an
 * Undo, and `rebuild` after the choice and after its undo, with the change
 * that names what the rebuild is of.
 */
export function chooseDocumentEngine(
  projectRoot: string, document: string, engine: string | null, rebuild: (change: number) => Promise<unknown>,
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
          engineChoicesChanged(projectRoot, document);
          await rebuild(restored);
        }),
      },
    );
    await rebuild(undo);
  });
}
