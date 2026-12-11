/**
 * The Agent ran without the sandbox that keeps it from writing .bib files,
 * and changed some of them on its own. Lattice put each back as it was when
 * the turn began (bib-turn-guard.ts); this sheet lays out what the Agent
 * wrote, entry by entry, as the linked library's does (papers/linked-library.ts:
 * the bibliography as it was is the base, the Agent's text is the library),
 * and checks each added or changed reference against the literature sources.
 * Nothing the Agent wrote reaches a .bib until the writer ticks it.
 */
import { useEffect, useMemo, useReducer, useRef } from "react";
import { useLingui } from "@lingui/react/macro";
import { invoke } from "@tauri-apps/api/core";
import { Check, ShieldCheck } from "lucide-react";
import { toMessage } from "../app-utils";
import { useLatestRef } from "../hooks/use-latest-ref";
import { showError, showNotice } from "../app/notify";
import { Button } from "../components/ui/button";
import { Checkbox } from "../components/ui/checkbox";
import { InfinityLoader } from "../components/ui/activity-icons";
import { PanelHeader } from "../components/ui/panel-header";
import { SheetDialog } from "../components/ui/sheet-dialog";
import { parseBibDocument } from "../papers/bib-document";
import type { AuditResult } from "../papers/bibliography-audit";
import { auditResultMessage, auditStatusLabel } from "../papers/audit-messages";
import {
  applyLibraryChanges, compareLibrary, ENTRY_TYPE_FIELD, type LibraryChange, type LibraryChangeKind,
} from "../papers/linked-library";
import type { SymbolOccurrence } from "../project/references-panel";
import { resolveHeldBibliographies, type HeldBibliography } from "./bib-turn-guard";
import "../papers/add-papers-sheet.css";
import "../papers/linked-library-sheet.css";
import "./agent-bib-review-sheet.css";

type FileReview = {
  held: HeldBibliography;
  /** The file now (what the turn began with, plus what Lattice wrote since); "" when it does not exist. */
  local: string;
  exists: boolean;
  /** What the Agent left, "" when it removed the file. */
  agent: string;
  /** Null when either text is not a bibliography Lattice can read: the file is then kept or discarded whole. */
  changes: LibraryChange[] | null;
};

type Row = { id: string; file: FileReview; change: LibraryChange | null };

type State = {
  files: FileReview[] | null;
  selected: ReadonlySet<string>;
  checks: Readonly<Record<string, Check>>;
  busy: boolean;
};

type Action =
  | { type: "read"; files: FileReview[] }
  | { type: "tick"; id: string; on: boolean }
  | { type: "checks"; checks: Record<string, Check> }
  | { type: "busy"; busy: boolean };

function reduce(state: State, action: Action): State {
  switch (action.type) {
    // A later turn's changes join the list; nothing already shown moves or leaves.
    case "read": {
      const files = state.files ?? [];
      const known = new Set(files.map((file) => file.held.id));
      return { ...state, files: [...files, ...action.files.filter((file) => !known.has(file.held.id))] };
    }
    case "tick": {
      const selected = new Set(state.selected);
      if (action.on) selected.add(action.id);
      else selected.delete(action.id);
      return { ...state, selected };
    }
    case "checks": return { ...state, checks: { ...state.checks, ...action.checks } };
    case "busy": return { ...state, busy: action.busy };
  }
}

type Check = { state: "checking" } | { state: "done"; result: AuditResult } | { state: "failed"; message: string };

const fileName = (path: string) => path.split("/").pop() || path;
const rowId = (held: HeldBibliography, change: LibraryChange) => `${held.id}\u0000${change.id}`;
const checked = (change: LibraryChange) => change.kind !== "removed";

// A file the Agent created is not there once put back. Only these two refusals
// (project/tree.rs, project/paths.rs) mean no file: a file refused for its size
// or encoding still holds text that a write of the kept entries would replace.
const readCurrent = (path: string, projectRoot: string) =>
  invoke<string>("read_project_file", { path, projectRoot }).catch((reason: unknown) => {
    const message = toMessage(reason);
    if (message === `${path} is not in the project folder.` || message === "That file or folder no longer exists.") return null;
    throw reason;
  });

async function review(projectRoot: string, held: HeldBibliography, cited: ReadonlySet<string> | null): Promise<FileReview> {
  // A file that cannot be read is listed against what the turn began with, and keeping from it fails.
  const current = await readCurrent(held.path, projectRoot).catch(() => held.baseline);
  const local = current ?? "";
  const exists = current !== null;
  const agent = held.agent ?? "";
  try {
    const changes = compareLibrary({
      base: held.baseline ?? "", library: agent, local, libraryName: fileName(held.path), localName: fileName(held.path), cited,
    });
    return { held, local, exists, agent, changes };
  } catch {
    return { held, local, exists, agent, changes: null };
  }
}

/** The Agent's entry for `change`, as the check reads it. */
function agentEntry(file: FileReview, change: LibraryChange) {
  const document = parseBibDocument(file.agent).document;
  const entry = document?.entries.find((candidate) => candidate.key.toLowerCase() === change.libraryKey?.toLowerCase());
  return entry ? { path: file.held.path, key: entry.key, title: change.title, bibtex: file.agent.slice(entry.from, entry.to), issues: [] } : null;
}

/**
 * Checks each queued entry against the literature sources, two at a time,
 * handing each outcome to `settle` while `live()` holds. Outside the sheet
 * because React Compiler skips a whole component whose closures increment a
 * captured variable, as the shared cursor here does
 * (src/platform/react-compiler-guard.test.ts).
 */
async function checkEntries(
  projectRoot: string,
  queue: readonly { id: string; entry: NonNullable<ReturnType<typeof agentEntry>> }[],
  live: () => boolean,
  settle: (id: string, outcome: Check) => void,
) {
  let next = 0;
  const worker = async () => {
    while (live() && next < queue.length) {
      const { id, entry } = queue[next++];
      const outcome: Check = await invoke<AuditResult>("bibliography_audit_entry", { projectRoot, entry }).then(
        (result): Check => ({ state: "done", result }),
        (reason: unknown): Check => ({ state: "failed", message: toMessage(reason) }),
      );
      if (live()) settle(id, outcome);
    }
  };
  await Promise.all([worker(), worker()]);
}

/**
 * Writes the ticked `rows` of `file` and releases its hold. False when the
 * write did not land or failed (the failure shown), and the file stays held.
 * Outside the sheet because React Compiler skips a whole component whose
 * try/catch holds a conditional expression.
 */
async function settleFile(
  projectRoot: string,
  file: FileReview,
  rows: readonly Row[],
  onRewrite: (path: string, change: (current: string) => string) => Promise<boolean>,
): Promise<boolean> {
  const { path } = file.held;
  try {
    if (rows.length) {
      const whole = rows.some((row) => row.change === null);
      const changes = rows.flatMap((row) => row.change ? [row.change] : []);
      const change = (current: string) => whole ? file.agent : applyLibraryChanges(current, file.agent, changes);
      // Asked now: the file may have come or gone since the sheet read it.
      if (await readCurrent(path, projectRoot) === null) {
        await invoke("write_project_file", { path, content: change(""), projectRoot });
      } else if (!await onRewrite(path, change)) {
        // Nothing written is right only when the file already reads so.
        const current = await readCurrent(path, projectRoot);
        if (current === null || change(current) !== current) return false;
      }
    }
    await resolveHeldBibliographies(projectRoot, [file.held.id]);
    return true;
  } catch (reason) {
    showError(toMessage(reason));
    return false;
  }
}

export function AgentBibReviewSheet(props: {
  projectRoot: string;
  held: readonly HeldBibliography[];
  /** Write a project .bib from its text on disk now, as one undoable edit (references.rewriteBibliography). */
  onRewrite: (path: string, change: (current: string) => string) => Promise<boolean>;
  onClose: () => void;
}) {
  const { t } = useLingui();
  const { projectRoot, onRewrite, onClose } = props;
  const { held } = props;
  const heldRef = useLatestRef(held);
  const [{ files, selected, checks, busy }, dispatch] = useReducer(
    reduce, { files: null, selected: new Set<string>(), checks: {}, busy: false } as State,
  );

  useEffect(() => {
    let live = true;
    void (async () => {
      const usages = await invoke<SymbolOccurrence[]>("list_citation_usages").catch(() => null);
      const cited = usages && new Set(usages.map((usage) => usage.symbol));
      const next = await Promise.all(held.map((item) => review(projectRoot, item, cited)));
      if (live) dispatch({ type: "read", files: next });
    })();
    return () => { live = false; };
  }, [held, projectRoot]);

  // Each added or changed reference is looked up once, two at a time, while the writer reads.
  const looked = useRef(new Set<string>());
  useEffect(() => {
    if (!files) return;
    let live = true;
    const queue = files.flatMap((file) => (file.changes ?? []).filter(checked).flatMap((change) => {
      const id = rowId(file.held, change);
      const entry = looked.current.has(id) ? null : agentEntry(file, change);
      return entry ? [{ id, entry }] : [];
    }));
    for (const { id } of queue) looked.current.add(id);
    dispatch({ type: "checks", checks: Object.fromEntries(queue.map(({ id }) => [id, { state: "checking" } as Check])) });
    void checkEntries(projectRoot, queue, () => live, (id, outcome) => dispatch({ type: "checks", checks: { [id]: outcome } }));
    return () => { live = false; };
  }, [files, projectRoot]);

  const rows = useMemo(() => (files ?? []).flatMap((file): Row[] => file.changes === null
    ? [{ id: file.held.id, file, change: null }]
    : file.changes.map((change) => ({ id: rowId(file.held, change), file, change }))), [files]);
  const chosen = rows.filter((row) => selected.has(row.id) && !(row.change?.kind === "removed" && row.change.cited));
  const toggle = (id: string, on: boolean) => dispatch({ type: "tick", id, on });

  const kindLabels: Record<LibraryChangeKind, string> = {
    new: t`Added`, updated: t`Changed`, conflict: t`Changed here too`, removed: t`Removed`,
  };
  const fieldLabel = (name: string) => name === ENTRY_TYPE_FIELD ? t`entry type` : name;
  const none = t`none`;

  const apply = async () => {
    if (!files || busy) return;
    dispatch({ type: "busy", busy: true });
    let failed = false;
    for (const file of files) {
      if (!await settleFile(projectRoot, file, chosen.filter((row) => row.file === file), onRewrite)) failed = true;
    }
    dispatch({ type: "busy", busy: false });
    if (failed) return;
    showNotice(chosen.length ? t`Kept the ticked bibliography changes. Undo them from History.` : t`Discarded the agent's bibliography changes.`);
    // A turn that ended meanwhile added changes the writer has not seen.
    if (heldRef.current.every((item) => files.some((file) => file.held.id === item.id))) onClose();
  };

  const action = chosen.length === 0 ? t`Discard all` : chosen.length === 1 ? t`Keep 1 change` : t`Keep ${chosen.length} changes`;
  const summary = files === null ? "" : t`${chosen.length} of ${rows.length} selected`;

  return (
    <SheetDialog className="add-papers-sheet linked-library-sheet agent-bib-review" label={t`Bibliography changes by the agent`} dirty onClose={onClose}>
      <PanelHeader className="drawer-header" icon={<ShieldCheck size={16} />} title={t`Bibliography changes by the agent`} onClose={onClose} />
      <div className="add-papers-body linked-library-body">
        <p className="linked-library-hint">
          {t`The agent edited bibliography files directly, which Lattice keeps it from doing where it can. They are back as they were. Each change was checked against the literature sources; tick the ones to keep.`}
        </p>
        {files === null && (
          <div className="linked-library-loading" role="status"><InfinityLoader size={14} />{t`Reading the changes…`}</div>
        )}
        {files !== null && rows.length === 0 && (
          <div className="linked-library-loading" data-settled=""><Check size={14} aria-hidden="true" />{t`Nothing left to review`}</div>
        )}
        <ol className="add-papers-rows linked-library-rows">
          {rows.map(({ id, file, change }) => {
            const locked = change?.kind === "removed" && change.cited;
            const check = checks[id];
            return (
              <li key={id} data-kind={change?.kind ?? "changed"}>
                <label className="linked-library-row">
                  <Checkbox checked={selected.has(id) && !locked} disabled={locked || busy} onChange={(event) => toggle(id, event.target.checked)} />
                  <span className="add-papers-main">
                    <strong title={change?.title ?? file.held.path}>{change?.title ?? fileName(file.held.path)}</strong>
                    <span>
                      <code>{change?.key ?? file.held.path}</code>
                      {change && <span className="linked-library-note">{file.held.path}</span>}
                      {locked && <span className="linked-library-note">{t`Cited in the paper, so it stays`}</span>}
                      {!change && <span className="linked-library-note">{t`Could not be read entry by entry; kept or discarded whole`}</span>}
                    </span>
                  </span>
                  <span className="linked-library-kind" data-kind={change?.kind ?? "conflict"}>{change ? kindLabels[change.kind] : t`Changed`}</span>
                </label>
                {change && change.fields.length > 0 && (
                  <dl className="linked-library-fields">
                    {change.fields.map((field) => (
                      <div key={field.name} data-conflict={field.conflict || undefined}>
                        <dt>{fieldLabel(field.name)}</dt>
                        <dd>
                          <span className="linked-library-value" data-side="here" title={field.local ?? undefined}>{field.local ?? none}</span>
                          <span aria-hidden="true">→</span>
                          <span className="linked-library-value" data-side="library" title={field.library ?? undefined}>{field.library ?? none}</span>
                        </dd>
                      </div>
                    ))}
                  </dl>
                )}
                {change && checked(change) && (
                  <p className="agent-bib-check" data-state={check?.state === "done" ? check.result.status : check?.state ?? "checking"} role="status">
                    {check === undefined || check.state === "checking"
                      ? <><InfinityLoader size={12} />{t`Checking this reference…`}</>
                      : check.state === "failed"
                        ? t`Could not be checked: ${check.message}`
                        : <><strong>{auditStatusLabel(check.result, false)}</strong>{" "}{auditResultMessage(check.result.message)}</>}
                  </p>
                )}
                {check?.state === "done" && check.result.changes.length > 0 && (
                  <dl className="linked-library-fields">
                    {check.result.changes.map((item) => (
                      <div key={item.field}>
                        <dt>{item.field}</dt>
                        <dd>
                          <span className="linked-library-value" data-side="here" title={item.before}>{item.before || none}</span>
                          <span aria-hidden="true">→</span>
                          <span className="linked-library-value" data-side="library" title={item.after}>{item.after || none}</span>
                        </dd>
                      </div>
                    ))}
                  </dl>
                )}
              </li>
            );
          })}
        </ol>
      </div>
      <div className="table-generator-actions add-papers-footer">
        <span className="add-papers-summary" role="status">{summary}</span>
        <Button variant="ghost" disabled={busy} onClick={onClose}>{t`Decide later`}</Button>
        <Button variant="primary" disabled={busy || files === null} onClick={() => void apply()}>
          {busy && <InfinityLoader size={14} />}
          {action}
        </Button>
      </div>
    </SheetDialog>
  );
}

