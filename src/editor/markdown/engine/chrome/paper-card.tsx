/**
 * A library paper's citation, hovered: what the LaTeX editor's `\cite` card
 * shows and offers (latex-hover-cards.ts), in the same classes. Why cited and
 * the uses in the paper are left out: both read a TeX document.
 */
import { useReducer, type ComponentProps, type ReactNode } from "react";
import { useLingui } from "@lingui/react/macro";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Check, TriangleAlert } from "lucide-react";
import type { PaperSummary } from "../../../../app-types";
import { Button } from "../../../../components/ui/button";
import { paperBylineAuthors, paperSourceLabel } from "../../../../papers/paper-identity";
import { citationHealthParts, citationHealthTitle } from "../../../../project/citation-health";

function Fact({ text, title = text, tone = "neutral", children }: { text: string; title?: string; tone?: "neutral" | "success" | "warning"; children?: ReactNode }) {
  return (
    <span className="citation-card-fact ui-badge" data-slot="badge" data-tone={tone} title={title}>
      {children}
      <span>{text}</span>
    </span>
  );
}

export function PaperCard({ paper, onOpen, onGotoEntry, edit, ...card }: ComponentProps<"div"> & {
  paper: PaperSummary;
  onOpen: () => void;
  onGotoEntry?: () => void;
  edit: ReactNode;
}) {
  const { t } = useLingui();
  const [copied, dispatch] = useReducer((_: boolean, action: "copied" | "expired") => action === "copied", false);
  const key = paper.citationKey;
  const authors = paperBylineAuthors(paper);
  // No-break spaces keep the year with the venue's last word when the line wraps.
  const publication = [paper.venue, paper.year].filter(Boolean).join(",\u00a0");
  const health = paper.citationHealth;
  const warning = citationHealthParts(health);
  const source = paperSourceLabel(paper);
  const copy = async () => {
    if (!key || !await writeText(key).then(() => true, () => false)) return;
    dispatch("copied");
    setTimeout(() => dispatch("expired"), 1600);
  };
  return (
    <div {...card} role="group" aria-label={paper.title}>
      {key && <span className="citation-card-key">{key}</span>}
      <button type="button" className="citation-card-title" title={paper.title} onClick={onOpen}>{paper.title}</button>
      {authors && <span className="citation-card-authors">{authors}</span>}
      {publication && <em className="citation-card-venue" title={publication}>{publication}</em>}
      <div className="citation-card-facts">
        {warning && <Fact tone="warning" text={warning.kind} title={citationHealthTitle(health)}><TriangleAlert aria-hidden="true" /></Fact>}
        {health?.kind === "unknown" && <Fact tone="success" text={t`Verified by Crossref`} title={citationHealthTitle(health)}><Check aria-hidden="true" /></Fact>}
        {source && <Fact text={source} />}
      </div>
      <div className="citation-card-actions">
        <Button variant="tinted" size="compact" onClick={onOpen}>{t`Open paper`}</Button>
        {onGotoEntry && <Button variant="ghost" size="compact" onClick={onGotoEntry}>{t`Go to entry`}</Button>}
        {key && <Button variant="ghost" size="compact" onClick={() => void copy()}>{copied ? t`Copied` : t`Copy key`}</Button>}
        {edit}
      </div>
    </div>
  );
}
