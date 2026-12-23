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
  type Answer = { key: string; state: DocumentEngineState | null };
  const [answer, setAnswer] = useReducer((_: Answer | null, next: Answer) => next, null);
  const key = `${projectRoot}\n${documentKey}`;
  useEffect(() => {
    let disposed = false;
    invoke<DocumentEngineState>("document_engine_state", { projectRoot, openDocument: documentKey })
      .then((state) => { if (!disposed) setAnswer({ key, state }); })
      .catch(() => { if (!disposed) setAnswer({ key, state: null }); });
    return () => { disposed = true; };
  }, [key, projectRoot, documentKey, refresh, revision, opened]);
  // Another project's or file's answer offers nothing here.
  const state = answer?.key === key ? answer.state : null;

  const chosen = state?.target.choice ? engineName(state.target.choice) : null;
  const title = chosen ? t`Engine for this main file: ${chosen}` : t`Engine for this main file`;
  const projectEngine = engineName(state?.projectEngine ?? "pdf");
  const section = (entry: DocumentEngineEntry) => {
    const name = entry.document;
    const source = entry.choice ? t`Chosen for this file` : t`Follows the project default`;
    return (
      <>
        <DropdownMenuLabel>
          <span className="block">{t`Engine for this main file`}</span>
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
          {section(state.target)}
          {state.current && (
            <>
              <DropdownMenuSeparator />
              {section(state.current)}
            </>
          )}
          {state.latexmkrc && <DropdownMenuLabel>{t`The project's latexmkrc may override this choice.`}</DropdownMenuLabel>}
          {state.unmatched.map(({ document: from, engine }) => {
            const name = engineName(engine);
            return (
              <div key={`${from}\n${engine}`}>
                <DropdownMenuSeparator />
                <DropdownMenuLabel>{t`${name} was chosen for the file that was at ${from}.`}</DropdownMenuLabel>
                {[state.target, state.current].flatMap((entry) => (entry ? [entry.document] : [])).map((to) => (
                  <DropdownMenuItem key={to} onSelect={() => void showingErrors(async () => {
                    await invoke("relink_document_engine", { projectRoot, from, to });
                    engineChoicesChanged();
                  })}>{t`Use it for ${to}`}</DropdownMenuItem>
                ))}
                <DropdownMenuItem onSelect={() => void showingErrors(async () => {
                  await invoke("forget_document_engine", { projectRoot, document: from });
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
