/**
 * "Engine for this main file", beside Build: which document Build compiles,
 * where its engine comes from, and the choice kept for it on this computer.
 */
import { useEffect, useReducer, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useLingui } from "@lingui/react/macro";
import { Check, ChevronDown } from "lucide-react";
import { showingErrors } from "../app/notify";
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from "../components/ui/dropdown-menu";
import {
  DOCUMENT_ENGINES, engineChoicesChanged, engineName, useEngineChoices,
  type DocumentEngineEntry, type DocumentEngineState,
} from "./document-engine";

/**
 * `documentKey`: the panel's file. `refresh`: anything whose change may have
 * changed the answer, such as a finished build.
 */
export function DocumentEngineMenu({ projectRoot, documentKey, refresh, onChoose }: {
  projectRoot: string; documentKey: string; refresh: unknown;
  /** Keep `engine` for `document` and build it again. */
  onChoose: (document: string, engine: string | null) => void;
}) {
  const { t } = useLingui();
  const revision = useEngineChoices((state) => state.revision);
  // `null` until first opened: a menu nobody opened is not mounted, which
  // keeps its hooks out of startup.
  const [open, setOpen] = useReducer((_: boolean | null, next: boolean) => next, null);
  type Answer = { root: string; state: DocumentEngineState | null };
  const [answer, setAnswer] = useReducer((_: Answer | null, next: Answer) => next, null);
  const shown = useRef("");
  useEffect(() => {
    let disposed = false;
    const take = (state: DocumentEngineState | null) => {
      // Closed, only the dot shows the answer: a file switch that leaves it
      // alone renders nothing.
      const chosen = state?.target.choice;
      const seen = open ? JSON.stringify(state) : chosen ?? "";
      const next = seen && `${projectRoot}\n${seen}`;
      if (disposed || next === shown.current) return;
      shown.current = next;
      setAnswer({ root: projectRoot, state });
    };
    invoke<DocumentEngineState>("document_engine_state", { projectRoot, openDocument: documentKey })
      .then(take)
      .catch(() => take(null));
    return () => { disposed = true; };
  }, [projectRoot, documentKey, refresh, revision, open]);
  // Another project's answer offers nothing here.
  const state = answer?.root === projectRoot ? answer.state : null;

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
            onSelect={() => onChoose(name, engine)}
          >
            <span className="flex w-4 justify-center">{entry.choice === engine && <Check size={14} />}</span>
            {engine ? engineName(engine) : t`Follow the project default (${projectEngine})`}
          </DropdownMenuItem>
        ))}
      </>
    );
  };
  const button = (
    <button
      type="button" className="trellis-engine-button" data-chosen={chosen ? true : undefined} aria-label={title} title={title}
      aria-haspopup="menu" onClick={open === null ? () => setOpen(true) : undefined}
    >
      <ChevronDown size={12} />
    </button>
  );
  if (open === null) return button;
  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger asChild>{button}</DropdownMenuTrigger>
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
