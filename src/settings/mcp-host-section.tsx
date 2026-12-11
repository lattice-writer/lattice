import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check } from "lucide-react";
import { useLingui } from "@lingui/react/macro";
import { Button } from "../components/ui/button";
import { InlineMessage } from "../components/ui/inline-message";
import { SettingsGroup, SettingsRow } from "../components/ui/settings-row";
import { SwitchField } from "../components/ui/switch-field";
import { prefersReducedMotion } from "../lib/reduced-motion";
import "./mcp-host-section.css";

/** The MCP host as the GPUI app reports it (`agent:mcp-host`). */
export type McpHostState = {
  /** The build can open a Unix socket (macOS and Linux). */
  supported: boolean;
  on: boolean;
  /** This session's socket and the command that registers it, while the host listens. */
  socket: string | null;
  command: string | null;
};

export type McpHostAction =
  | { kind: "switch"; on: boolean }
  | { kind: "copy"; what: "socket" | "command" }
  | { kind: "open-log" };

/** As `CopyButton`: the check shows this long. */
const COPIED_MS = 1600;

/**
 * A Copy button whose clipboard write is the app's (it owns the socket and
 * the command), so it only shows the answer: a green check and "Copied" for
 * a moment. Both labels size the button, so it does not change width.
 */
function CopyAction(props: { onCopy: () => void }) {
  const { t } = useLingui();
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | null>(null);
  useEffect(() => () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
  }, []);
  return (
    <Button
      size="compact"
      data-copy-state={copied ? "copied" : "idle"}
      onClick={() => {
        props.onCopy();
        setCopied(true);
        if (timer.current !== null) window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => {
          setCopied(false);
          timer.current = null;
        }, COPIED_MS);
      }}
    >
      <span className="mcp-host-copy">
        <span className="mcp-host-copy-mark" aria-hidden="true">
          {copied ? <Check size={13} /> : null}
        </span>
        <span className="mcp-host-copy-labels">
          <span className="mcp-host-copy-size">{t`Copy`}</span>
          <span className="mcp-host-copy-size">{t`Copied`}</span>
          <span className="mcp-host-copy-shown">{copied ? t`Copied` : t`Copy`}</span>
        </span>
      </span>
    </Button>
  );
}

/**
 * Settings › Agent › MCP's "Lattice tools in the terminal" section, under
 * Synara's connections. It is drawn in the same page as the connections so
 * the two scroll as one: drawn natively beside the page, it could only sit
 * pinned under it. The app owns everything it shows and does (the setting,
 * the socket, the confirm before the host turns on), so the section only
 * reports what was pressed.
 */
export function McpHostSection(props: {
  state: McpHostState;
  onAction: (action: McpHostAction) => void;
  /** Settings' compact insets, as the page above the section takes them. */
  compact?: boolean;
  /** A row Settings search opened, to bring into view and wash once. */
  reveal?: { row: string } | null;
  onRevealed?: (reveal: { row: string }) => void;
}) {
  const { t } = useLingui();
  const { state, onAction, reveal, onRevealed } = props;
  const on = state.on && state.supported;
  const sectionRef = useRef<HTMLElement>(null);
  // As the Tauri dialog reveals a search result (`settings-dialog.tsx`), but
  // without taking the keyboard: GPUI's search keeps it, as it does for the
  // app's native rows.
  useLayoutEffect(() => {
    if (!reveal) return;
    const frame = window.requestAnimationFrame(() => {
      const row = sectionRef.current?.querySelector<HTMLElement>(`[data-setting="${CSS.escape(reveal.row)}"]`);
      if (!row) return;
      row.scrollIntoView({ block: "center", behavior: prefersReducedMotion() ? "auto" : "smooth" });
      // Restarted on every reveal, even of the same row twice.
      row.removeAttribute("data-setting-revealed");
      void row.offsetWidth;
      row.setAttribute("data-setting-revealed", "");
      onRevealed?.(reveal);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [reveal, onRevealed]);
  return (
    <section
      ref={sectionRef}
      className="settings-section mcp-host-section"
      data-compact={props.compact ?? false}
      aria-labelledby="mcp-host-title"
    >
      <h3 id="mcp-host-title" className="ui-settings-group-title">{t`Lattice tools in the terminal`}</h3>
      <p className="mcp-host-summary">{t`Lets claude or codex in Lattice’s terminal use Lattice’s own tools.`}</p>
      <SettingsGroup>
        <SwitchField
          data-setting="mcp-host"
          label={t`MCP host`}
          description={on
            ? t`On. A program that registered the bridge reaches the projects open in Lattice while Lattice runs; turn the host off to close it now.`
            : t`Off. Turn it on to let a program you run on this computer reach Lattice’s own tools in the projects open in Lattice: their files and documents, the selection, annotations, the build’s diagnostics and the bibliography, and to write files in them and add notes, replies, questions and proposals to their annotations under its own name.`}
          checked={on}
          disabled={!state.supported}
          onChange={(next) => onAction({ kind: "switch", on: next })}
        />
        {!state.supported && (
          <InlineMessage className="mcp-host-joined">
            {t`The MCP host runs where Lattice has Unix sockets: macOS and Linux. This build has no way to open one.`}
          </InlineMessage>
        )}
        {state.socket && (
          <SettingsRow
            data-setting="mcp-socket"
            label={t`Socket`}
            description={t`This session’s socket, with the token in its name. A client presents the token before Lattice hears anything it asks.`}
          >
            <CopyAction onCopy={() => onAction({ kind: "copy", what: "socket" })} />
          </SettingsRow>
        )}
        {state.command && (
          <SettingsRow
            data-setting="mcp-command"
            label={t`Setup command`}
            description={<span className="mcp-host-command">{state.command}</span>}
          >
            <CopyAction onCopy={() => onAction({ kind: "copy", what: "command" })} />
          </SettingsRow>
        )}
        {state.command && (
          <InlineMessage className="mcp-host-joined">
            {t`Registers Lattice with Claude Code once: the bridge finds the running Lattice itself, so it keeps working after Lattice restarts. Another MCP client takes the bridge alone as its command.`}
          </InlineMessage>
        )}
        {state.socket && (
          <SettingsRow
            data-setting="mcp-log"
            label={t`Log`}
            description={t`Every call is logged with its tool and the path it touched.`}
          >
            <Button size="compact" onClick={() => onAction({ kind: "open-log" })}>{t`Open log`}</Button>
          </SettingsRow>
        )}
        <InlineMessage>
          {t`A client gains Lattice’s own tools: the open projects’ files and documents, the caret and selection, the annotations, the build’s diagnostics, the compiled PDF’s page, and the bibliography Lattice verifies. It can write text files in an open project, add notes, replies, questions and proposals to its annotations under its own name, and open a file at a line; it cannot reach a project that is not open, the bibliography’s file, a figure, a slide or Overleaf.`}
        </InlineMessage>
      </SettingsGroup>
    </section>
  );
}
