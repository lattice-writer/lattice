/**
 * The agent panel's content under Trellis: the Synara frame, under a line
 * saying so where the agent runs without its sandbox. Trellis never
 * reparents view content, so the iframe (and its running session) survives
 * docking, floating, hiding and zooming. It is never hibernated.
 */
import { useLayoutEffect, useMemo } from "react";
import { useLingui } from "@lingui/react/macro";
import { ShieldOff } from "lucide-react";
import { AgentVisualDialog } from "../agent/agent-visual-dialog";
import { SynaraLoadingSurface } from "../agent/synara-loading-surface";
import { synaraEmbedUrl } from "../app/app-synara-embed";
import { hostErrorText } from "../platform/host-error-text";
import type { SynaraHost } from "../app/use-synara-host";
import type { AppLocale, Theme } from "../settings/app-settings";

function TrellisAgentSurface({ synara, projectRoot, theme, appLocale, dropActive, browserPanel = false }: {
  synara: SynaraHost;
  projectRoot: string;
  theme: Theme;
  appLocale: AppLocale;
  dropActive: boolean;
  /** The host can open a chat link in a Browser panel of its own (`synaraEmbedUrl`). */
  browserPanel?: boolean;
}) {
  const { t } = useLingui();
  const {
    origin, runtime, frameMounted, frameAttempt, frameReady, frameLoading, frameRef, retryAgent, expandedVisual, closeExpandedVisual,
  } = synara;
  // Recording navigation must not change src and reload an in-progress turn.
  const src = useMemo(() => origin
    ? synaraEmbedUrl({ origin, authToken: runtime.authToken, projectRoot, theme, locale: appLocale }, { browserPanel })
    : undefined,
  [origin, runtime.authToken, projectRoot, theme, appLocale, browserPanel]);
  // A new src (or a new or removed iframe) is a document still loading; the
  // host holds what it sends until that document says embed-ready.
  const loading = frameMounted && src !== undefined;
  const unsandboxed = frameReady && runtime.guard === "review";
  useLayoutEffect(() => {
    if (!loading) return;
    frameLoading();
    return frameLoading;
  }, [frameAttempt, frameLoading, loading, src]);
  return (
    <div className={`synara-frame-shell ${dropActive ? "agent-drop-active" : ""}`} data-tour="agent-panel" data-ready={frameReady || undefined} data-unsandboxed={unsandboxed || undefined}>
      {unsandboxed && <details className="agent-guard-notice">
        <summary><ShieldOff size={13} aria-hidden="true" /><span>{t`Running without the sandbox: .bib changes are reviewed after each turn`}</span></summary>
        {runtime.guardReason && <p>{hostErrorText(runtime.guardReason)}</p>}
      </details>}
      {frameMounted && origin && <iframe
        key={`${projectRoot}\0${frameAttempt}`}
        ref={frameRef}
        className="synara-poc-frame"
        src={src}
        title={t`Agent`}
        allow="clipboard-read; clipboard-write; microphone"
        sandbox="allow-scripts allow-same-origin allow-forms allow-downloads"
      />}
      {!frameReady && <SynaraLoadingSurface thread waiting={frameMounted} runtime={runtime} preparingWorkspace={Boolean(origin)} onRetry={retryAgent} />}
      {expandedVisual && <AgentVisualDialog visual={expandedVisual} theme={theme} onClose={closeExpandedVisual} />}
    </div>
  );
}

export default TrellisAgentSurface;
