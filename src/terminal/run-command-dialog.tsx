/**
 * Choosing the command a file runs with (Run's "Edit run command…"). The
 * command is typed into the writer's shell as written, with `{file}` standing
 * for the file's quoted path; it is kept in this app's storage, by project and
 * path, and a project cannot choose one.
 */
import { useEffect, useReducer } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "../components/ui/button";
import { Input } from "../components/ui/input";
import { ModalDialog } from "../components/ui/modal-dialog";
import { setRunCommand, storedRunCommand } from "./run-file";

/* eslint-disable lingui/no-unlocalized-strings -- the command's own placeholders */
const FILE = "{file}";
const PATH = "{path}";
const DIR = "{dir}";
/* eslint-enable lingui/no-unlocalized-strings */

/** `fallback`: what the file runs with when no command is chosen, for the placeholder and Restore default. */
type DialogState = { command: string; fallback: string | null };
type DialogAction = { kind: "typed"; command: string } | { kind: "default-read"; fallback: string | null };

function reduce(state: DialogState, action: DialogAction): DialogState {
  switch (action.kind) {
    case "typed": return { ...state, command: action.command };
    case "default-read": return { ...state, fallback: action.fallback };
  }
}

export function RunCommandDialog({ projectRoot, path, onClose }: { projectRoot: string; path: string; onClose: () => void }) {
  const { t } = useLingui();
  const stored = storedRunCommand(projectRoot, path);
  const [{ command, fallback }, dispatch] = useReducer(reduce, { command: stored ?? "", fallback: null });
  useEffect(() => {
    let current = true;
    void invoke<string | null>("run_file_default_command", { projectRoot, relative: path })
      .then((template) => {
        if (current) dispatch({ kind: "default-read", fallback: template });
      })
      .catch(() => {});
    return () => { current = false; };
  }, [projectRoot, path]);
  const save = () => {
    const trimmed = command.trim();
    // Empty, or what the default already is: nothing is kept, so a later default (a new uv.lock) still applies.
    setRunCommand(projectRoot, path, trimmed && trimmed !== fallback ? trimmed : null);
    onClose();
  };
  return (
    <ModalDialog label={t`Edit run command`} onClose={onClose}>
      <div className="modal rename-modal">
        <h2>{t`Edit run command`}</h2>
        <p>{t`Typed into your shell when you run ${path}. ${FILE} is the file’s quoted path, ${PATH} is ./path and ${DIR} is its folder.`}</p>
        <label>
          {t`Command`}
          <Input
            autoFocus
            aria-label={t`Command`}
            value={command}
            placeholder={fallback ?? undefined}
            onChange={(event) => dispatch({ kind: "typed", command: event.target.value })}
            onKeyDown={(event) => {
              if (event.key === "Enter") save();
            }}
          />
        </label>
        <div className="modal-actions">
          {stored !== null && (
            <Button variant="ghost" onClick={() => { setRunCommand(projectRoot, path, null); onClose(); }}>{t`Restore default`}</Button>
          )}
          <Button variant="ghost" onClick={onClose}>{t`Cancel`}</Button>
          <Button variant="primary" disabled={!command.trim() && !fallback && stored === null} onClick={save}>{t`Save`}</Button>
        </div>
      </div>
    </ModalDialog>
  );
}
