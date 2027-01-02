import { useReducer, type Dispatch, type SetStateAction } from "react";
import { useLingui } from "@lingui/react/macro";
import { AlertTriangle, Check } from "lucide-react";
import { Button } from "../components/ui/button";
import { without } from "./audit-carry-over";
import { Disclosure } from "./audit-disclosure";
import { auditIssueText, type CodedAuditIssue } from "./audit-messages";

/** An entry whose title prints as code or stops pdfLaTeX: its `.bib` value as written and as repaired. A `manual` one has no repair. */
type TitleRepair = { path: string; key: string; line: number; fault: "code" | "error" | "manual"; before: string; after: string };
export type AuditScanFindings = { issues: ({ path: string; key?: string } & CodedAuditIssue)[]; titleRepairs?: TitleRepair[] };
type Row = TitleRepair & { fixed?: boolean };
type Entry = { path: string; key: string; title: string; bibtex: string; inline?: string };

const id = (row: { path: string; key: string }) => `${row.path}\0${row.key}`;

/**
 * What the scan found in the `.bib` files themselves: titles a PDF cannot
 * print, each repaired only when asked and able to be taken back, then the
 * other things to tidy. It stays mounted while a filter hides it, so a
 * repaired row keeps its Undo.
 */
export function BibliographyTidy<S extends AuditScanFindings & { entries: Entry[] }, R>(props: {
  scan: S;
  hidden: boolean;
  disabled: boolean;
  /** Writes `after` over `before` in one entry's title and returns the entry. */
  onSetTitle?: (path: string, key: string, before: string, after: string) => Promise<string>;
  onError: (error: string) => void;
  setScan: Dispatch<SetStateAction<S | null>>;
  setResults: Dispatch<SetStateAction<Record<number, R>>>;
  setApplied: Dispatch<SetStateAction<Set<number>>>;
  setKept: Dispatch<SetStateAction<Set<number>>>;
}) {
  const { t } = useLingui();
  const [written, keep] = useReducer((rows: Map<string, Row>, row: Row) => new Map(rows).set(id(row), row), new Map<string, Row>());
  const [writing, setWriting] = useReducer((_: boolean, next: boolean) => next, false);
  const found: Row[] = props.scan.titleRepairs ?? [];
  const rows = [...found.filter(row => !written.has(id(row))), ...written.values()]
    .sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line);

  const write = (row: Row) => {
    if (!props.onSetTitle) return;
    setWriting(true);
    props.onError("");
    const [before, after] = row.fixed ? [row.after, row.before] : [row.before, row.after];
    void props.onSetTitle(row.path, row.key, before, after).then(bibtex => {
      const stale = (entry: Entry) => !entry.inline && id(entry) === id(row);
      const indexes = props.scan.entries.flatMap((entry, index) => stale(entry) ? [index] : []);
      keep({ ...row, fixed: !row.fixed });
      // A result checked against the old title would write it back.
      props.setScan(previous => previous && ({ ...previous, entries: previous.entries.map(entry => stale(entry) ? { ...entry, title: after, bibtex } : entry) }));
      props.setResults(previous => Object.fromEntries(Object.entries(previous).filter(([index]) => !indexes.includes(Number(index)))));
      props.setApplied(without(indexes));
      props.setKept(without(indexes));
    }).catch(reason => props.onError(String(reason))).finally(() => setWriting(false));
  };

  const { issues } = props.scan;
  return <div hidden={props.hidden}>
    {rows.length > 0 && <section className="bibliography-audit-titles">
      <h3><AlertTriangle size={13} aria-hidden="true" />{rows.length === 1 ? t`1 title will not print properly` : t`${rows.length} titles will not print properly`}</h3>
      <ul>{rows.map(row => <li key={id(row)}>
        <code>{row.path}, {row.key}</code>
        <p>{row.fault === "code" ? t`The PDF prints the formula as code.` : t`pdfLaTeX stops with an error on this title.`}</p>
        {row.fault === "manual" && <p>{t`It may be a formula or plain text, so edit it by hand.`}</p>}
        <dl>
          <dt>{t`Before`}</dt><dd>{row.before}</dd>
          {row.fault !== "manual" && <><dt>{t`After`}</dt><dd>{row.after}</dd></>}
        </dl>
        {row.fault !== "manual" && <div className="bibliography-audit-detail-actions">
          {row.fixed && <span className="bibliography-audit-tag" data-tone="success"><Check size={11} aria-hidden="true" />{t`Title fixed`}</span>}
          <Button size="compact" variant={row.fixed ? "ghost" : "secondary"} disabled={props.disabled || writing} onClick={() => write(row)}>{row.fixed ? t`Undo` : t`Fix title`}</Button>
        </div>}
      </li>)}</ul>
    </section>}
    {issues.length > 0 && <Disclosure className="bibliography-audit-local"
      summary={<><AlertTriangle size={13} aria-hidden="true" /><span>{issues.length === 1 ? t`1 thing to tidy in the bibliography` : t`${issues.length} things to tidy in the bibliography`}</span></>}>
      <ul>{issues.map((issue, index) => <li key={index}><code>{issue.path}{issue.key ? `, ${issue.key}` : ""}</code><p>{auditIssueText(issue)}</p></li>)}</ul>
    </Disclosure>}
  </div>;
}
