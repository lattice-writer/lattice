/**
 * "Engine for this main file", beside Build: which document Build compiles,
 * where its engine comes from, and the choice kept for it on this computer.
 */
import { useEffect, useReducer, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "@lingui/core";
import { msg } from "@lingui/core/macro";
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
 *
 * The header renders at startup, where each state or store hook counts against
 * a budget (scripts/perf-bench/budgets.json): the button keeps one state, what
 * reads the store mounts with the menu, and the language arrives as `i18n`, the
 * header's own `useLingui` one. Its identity changes with the language, which
 * the global instance's never does, so the button's name follows.
 */
export function DocumentEngineMenu({ projectRoot, documentKey, refresh, onChoose, i18n }: {
  projectRoot: string; documentKey: string; refresh: unknown; i18n: I18n;
  /** Keep `engine` for `document` and build it again. */
  onChoose: (document: string, engine: string | null) => void;
}) {
  type Answer = { root: string; state: DocumentEngineState | null };
  // `open` is `null` until the menu is first opened, and unmounted until then.
  const [{ open, answer }, set] = useReducer(
    (now: { open: boolean | null; answer: Answer | null }, next: Partial<{ open: boolean; answer: Answer }>) => ({ ...now, ...next }),
    { open: null, answer: null },
  );
  const shown = useRef("");
  useEffect(() => {
    let disposed = false;
    let asked = 0;
    const take = (state: DocumentEngineState | null) => {
      // Closed, only the dot shows the answer: a file switch that leaves it
      // alone renders nothing.
      const chosen = state?.target.choice;
      const seen = open ? JSON.stringify(state) : chosen ?? "";
      const next = seen && `${projectRoot}\n${seen}`;
      if (next === shown.current) return;
      shown.current = next;
      set({ answer: { root: projectRoot, state } });
    };
    const ask = () => {
      asked += 1;
      const mine = asked;
      const latest = (state: DocumentEngineState | null) => { if (!disposed && mine === asked) take(state); };
      invoke<DocumentEngineState>("document_engine_state", { projectRoot, openDocument: documentKey })
        .then(latest)
        .catch(() => latest(null));
    };
    ask();
    const unsubscribe = useEngineChoices.subscribe(ask);
    return () => { disposed = true; unsubscribe(); };
  }, [projectRoot, documentKey, refresh, open]);
  // Another project's answer offers nothing here.
  const state = answer?.root === projectRoot ? answer.state : null;

  const chosen = state?.target.choice ? engineName(state.target.choice) : null;
  const title = chosen ? i18n._(msg`Engine for this main file: ${chosen}`) : i18n._(msg`Engine for this main file`);
  const button = (
    <button
      type="button" className="trellis-engine-button" data-chosen={chosen ? true : undefined} aria-label={title} title={title}
      aria-haspopup="menu" onClick={open === null ? () => set({ open: true }) : undefined}
    >
      <ChevronDown size={12} />
    </button>
  );
  if (open === null) return button;
  return (
    <DropdownMenu open={open} onOpenChange={(next) => set({ open: next })}>
      <DropdownMenuTrigger asChild>{button}</DropdownMenuTrigger>
      {state && (
        <DropdownMenuContent align="end">
          <EngineChoices projectRoot={projectRoot} state={state} onChoose={onChoose} />
        </DropdownMenuContent>
      )}
    </DropdownMenu>
  );
}

function EngineChoices({ projectRoot, state, onChoose }: {
  projectRoot: string; state: DocumentEngineState; onChoose: (document: string, engine: string | null) => void;
}) {
  const { t } = useLingui();
  const projectEngine = engineName(state.projectEngine);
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
  return (
    <>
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
              engineChoicesChanged(from);
            })}>{t`Forget this choice`}</DropdownMenuItem>
          </div>
        );
      })}
    </>
  );
}
