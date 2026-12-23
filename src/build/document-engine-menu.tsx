/**
 * "Engine for this main file", beside Build: which document Build compiles,
 * where its engine comes from, and the choice kept for it on this computer.
 */
import { useEffect, useReducer } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useLingui } from "@lingui/react/macro";
import { Check, ChevronDown } from "lucide-react";
import { showingErrors } from "../app/notify";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "../components/ui/dropdown-menu";
import {
  chooseDocumentEngine, DOCUMENT_ENGINES, engineChoicesChanged, engineName, useEngineChoices,
  type DocumentEngineEntry, type DocumentEngineState,
} from "./document-engine";

/**
 * `documentKey`: the panel's file. `refresh`: anything whose change may have
 * changed the answer, such as a finished build.
 */
export function DocumentEngineMenu({ projectRoot, documentKey, refresh }: {
  projectRoot: string; documentKey: string; refresh: unknown;
}) {
  const { t } = useLingui();
  const revision = useEngineChoices((state) => state.revision);
  const [opened, reopen] = useReducer((count: number) => count + 1, 0);
  const [state, setState] = useReducer((_: DocumentEngineState | null, next: DocumentEngineState | null) => next, null);
  useEffect(() => {
    let disposed = false;
    invoke<DocumentEngineState>("document_engine_state", { openDocument: documentKey })
      .then((next) => { if (!disposed) setState(next); })
      .catch(() => { if (!disposed) setState(null); });
    return () => { disposed = true; };
  }, [projectRoot, documentKey, refresh, revision, opened]);

  const chosen = state?.target.choice ? engineName(state.target.choice) : null;
  const title = chosen ? t`Engine for this main file: ${chosen}` : t`Engine for this main file`;
  const projectEngine = engineName(state?.projectEngine ?? "pdf");
  const section = (entry: DocumentEngineEntry, heading: string) => {
    const name = entry.document;
    const source = entry.choice ? t`Chosen for this file` : t`Follows the project default`;
    return (
      <>
        <DropdownMenuLabel>
          <span className="block">{heading}</span>
          <span className="block">{t`${name} · ${source}`}</span>
        </DropdownMenuLabel>
        {[null, ...DOCUMENT_ENGINES].map((engine) => (
          <DropdownMenuItem
            key={engine ?? "project"}
            role="menuitemradio"
            aria-checked={entry.choice === engine}
            onSelect={() => void chooseDocumentEngine(projectRoot, name, engine)}
          >
            <span className="flex w-4 justify-center">{entry.choice === engine && <Check size={14} />}</span>
            {engine ? engineName(engine) : t`Follow the project default (${projectEngine})`}
          </DropdownMenuItem>
        ))}
      </>
    );
  };
  return (
    <DropdownMenu onOpenChange={(open) => { if (open) reopen(); }}>
      <DropdownMenuTrigger asChild>
        <button type="button" className="trellis-engine-button" data-chosen={chosen ? true : undefined} aria-label={title} title={title}>
          <ChevronDown size={12} />
        </button>
      </DropdownMenuTrigger>
      {state && (
        <DropdownMenuContent align="end">
          {section(state.target, t`Engine for this main file`)}
          {state.current && <><DropdownMenuSeparator />{section(state.current, t`For Build current document`)}</>}
          {state.latexmkrc && <DropdownMenuLabel>{t`The project's latexmkrc may override this choice.`}</DropdownMenuLabel>}
          {state.unmatched.map(({ document: from, engine }) => {
            const name = engineName(engine);
            const to = state.target.document;
            return (
              <div key={from}>
                <DropdownMenuSeparator />
                <DropdownMenuLabel>{t`${name} was chosen for ${from}, which is no longer there.`}</DropdownMenuLabel>
                <DropdownMenuItem onSelect={() => void showingErrors(async () => {
                  await invoke("relink_document_engine", { from, to });
                  engineChoicesChanged();
                })}>{t`Use it for ${to}`}</DropdownMenuItem>
                <DropdownMenuItem onSelect={() => void showingErrors(async () => {
                  await invoke("forget_document_engine", { document: from });
                  engineChoicesChanged();
                })}>{t`Forget this choice`}</DropdownMenuItem>
              </div>
            );
          })}
        </DropdownMenuContent>
      )}
    </DropdownMenu>
  );
}
