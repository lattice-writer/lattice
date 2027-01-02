/**
 * The review bar across the top of a source editor in review mode, Word's
 * Review ribbon cut down to what reviewing one's own edits needs: how many
 * changes there are, the previous and next one, accept or reject the one at
 * the caret, accept or reject them all, the PDF with the changes marked, and
 * turning review mode off.
 *
 * CodeMirror owns the bar's element (a top panel, review-mode-extension.ts);
 * this draws into each one on screen, so the bar is the design system's
 * buttons rather than hand-built DOM.
 */
import { useReducer, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, ChevronUp, Cloud, FileDiff, ListChecks, ListX, PenOff, RotateCw, X } from "lucide-react";
import { useLingui } from "@lingui/react/macro";
import { relativeTime } from "../app-utils";
import { Tip } from "../components/icon-tip";
import { IconButton } from "../components/ui/icon-button";
import { formatCount } from "../i18n";
import {
  acceptAll, decideAtCaret, moveToChange, rejectAll, reviewPanels, type ReviewPanel,
} from "./review-mode-extension";
import { reviewMode } from "./review-mode-store";
import {
  getReviewBarOverleafControls, subscribeReviewBarOverleafControls,
} from "./review-mode-bar-controls";
import "./review-mode.css";

/** Every review bar on screen, each drawn into its editor's panel (the canvas toolbar reads review mode for the project). */
export function ReviewModeBars() {
  const panels = useSyncExternalStore(reviewPanels.subscribe, reviewPanels.get);
  return <>{panels.map((panel) => createPortal(<ReviewBar panel={panel} />, panel.dom, panel.path))}</>;
}

function ReviewBar({ panel }: { panel: ReviewPanel }) {
  const { t, i18n } = useLingui();
  const { count: localCount, index: localIndex, overleafSynced } = useSyncExternalStore(panel.subscribe, panel.read);
  const { active: localActive, marked, notice } = useSyncExternalStore(reviewMode.subscribe, reviewMode.get);
  const overleaf = useSyncExternalStore(subscribeReviewBarOverleafControls, getReviewBarOverleafControls);
  const [overleafOpen, setOverleafOpen] = useReducer(
    (current: boolean, next: boolean | ((prev: boolean) => boolean)) => (typeof next === "function" ? next(current) : next),
    false,
  );
  const { view } = panel;
  const useRemote = Boolean(overleaf?.active && overleafSynced);
  const count = useRemote ? (overleaf?.remoteCount ?? 0) : localCount;
  const index = useRemote ? -1 : localIndex;
  const none = count === 0;
  const atChange = !useRemote && index >= 0;
  const canActAll = useRemote ? Boolean(overleaf?.canAcceptRemote && !none) : !none;
  return (
    <div className="review-bar" role="toolbar" aria-label={t`Review`}>
      <span className="review-bar-title">
        <i aria-hidden="true" />
        <span className="review-bar-label">{t`Tracking changes`}</span>
      </span>
      <span className="review-bar-count" aria-live="polite">
        {none
          ? t`No changes`
          : atChange
            ? t({ message: `${formatCount(index + 1, i18n.locale)} of ${formatCount(count, i18n.locale)}`, context: "the tracked change at the caret, of all of them" })
            : t({ message: `${formatCount(count, i18n.locale)} changes`, context: "tracked changes waiting for review" })}
      </span>
      <span className="review-bar-group">
        <IconButton
          size="compact"
          label={t`Previous change`}
          disabled={none}
          onClick={() => (useRemote ? overleaf?.onRemoteStep?.(view, -1) : moveToChange(view, -1))}
        >
          <ChevronUp aria-hidden="true" />
        </IconButton>
        <IconButton
          size="compact"
          label={t`Next change`}
          disabled={none}
          onClick={() => (useRemote ? overleaf?.onRemoteStep?.(view, 1) : moveToChange(view, 1))}
        >
          <ChevronDown aria-hidden="true" />
        </IconButton>
      </span>
      <span className="review-bar-group">
        <IconButton size="compact" label={t`Accept`} disabled={!atChange} onClick={() => decideAtCaret(view, true)}>
          <Check aria-hidden="true" />
        </IconButton>
        <IconButton size="compact" label={t`Reject`} disabled={!atChange} onClick={() => decideAtCaret(view, false)}>
          <X aria-hidden="true" />
        </IconButton>
      </span>
      <span className="review-bar-group review-bar-all">
        {/* Named by a tooltip too: a narrow editor shows these as icons alone. */}
        <Tip label={t`Accept all`}>
          <button
            type="button"
            className="review-bar-text"
            disabled={!canActAll}
            onClick={() => (useRemote ? overleaf?.onRemoteAcceptAll?.() : acceptAll(view))}
          >
            <ListChecks aria-hidden="true" />
            <span className="review-bar-label">{t`Accept all`}</span>
          </button>
        </Tip>
        <Tip label={t`Reject all`}>
          <button
            type="button"
            className="review-bar-text"
            disabled={!canActAll}
            onClick={() => (useRemote ? overleaf?.onRemoteRejectAll?.() : rejectAll(view))}
          >
            <ListX aria-hidden="true" />
            <span className="review-bar-label">{t`Reject all`}</span>
          </button>
        </Tip>
      </span>
      {overleaf?.linked && (
        <span className="review-bar-group">
          <Tip label={overleaf.reason ?? t`Sync your tracked changes with Overleaf Review`}>
            <button
              type="button"
              className="review-bar-text"
              aria-expanded={overleafOpen}
              onClick={() => setOverleafOpen((open) => !open)}
            >
              <Cloud aria-hidden="true" />
              <span className="review-bar-label">
                {overleaf.enabled
                  ? overleaf.available ? t`Overleaf` : t`Overleaf paused`
                  : t`Overleaf off`}
              </span>
            </button>
          </Tip>
        </span>
      )}
      <span className="review-bar-end">
        {localActive && (
          <>
            <IconButton
              size="compact"
              label={marked ? t`Show the PDF without changes` : t`Show changes in the PDF`}
              className={marked ? "active" : undefined}
              aria-pressed={marked}
              onClick={() => reviewMode.setMarked(!marked)}
            >
              <FileDiff aria-hidden="true" />
            </IconButton>
            <Tip label={t`Stop tracking`}>
              <button
                type="button"
                className="review-bar-text"
                onClick={() => void ((localCount > 0 || (overleaf?.blockedCount ?? 0) > 0)
                  ? reviewMode.confirmStop(overleaf?.blockedCount ?? 0)
                  : reviewMode.stop())}
              >
                <PenOff aria-hidden="true" />
                <span className="review-bar-label">{t`Stop tracking`}</span>
              </button>
            </Tip>
          </>
        )}
      </span>
      {overleaf?.linked && overleafOpen && (
        <div className="review-bar-notice" role="region" aria-label={t`Overleaf Review`}>
          <button
            type="button"
            className="review-bar-text"
            disabled={(!overleaf.available && !overleaf.enabled) || Boolean(overleaf.toggling)}
            onClick={() => overleaf.onToggle(!overleaf.enabled)}
          >
            <Cloud aria-hidden="true" />
            <span>{overleaf.enabled ? t`Stop syncing to Overleaf` : t`Sync to Overleaf Review`}</span>
          </button>
          <button
            type="button"
            className="review-bar-text"
            disabled={overleaf.checking}
            onClick={overleaf.onRefresh}
          >
            <RotateCw aria-hidden="true" />
            <span>{overleaf.checking ? t`Checking…` : t`Refresh`}</span>
          </button>
          {overleaf.reason && overleaf.onOpenSettings && (
            <button
              type="button"
              className="review-bar-text"
              onClick={overleaf.onOpenSettings}
            >
              <span>{t`Overleaf settings`}</span>
            </button>
          )}
          {(!overleaf.autoMoveAgentEdits || (overleaf.blockedCount ?? 0) > 0) && overleaf.onMoveAllAgentEdits && (
            <button
              type="button"
              className="review-bar-text"
              disabled={!overleaf.enabled || !overleaf.available || Boolean(overleaf.toggling)}
              onClick={overleaf.onMoveAllAgentEdits}
            >
              <Cloud aria-hidden="true" />
              <span>{t`Move all Agent edits to Overleaf`}</span>
            </button>
          )}
          {overleaf.lastChecked && <span>{t`Checked ${relativeTime(overleaf.lastChecked)}`}</span>}
          {overleaf.reason && <span>{overleaf.reason}</span>}
        </div>
      )}
      {notice && (
        <span className="review-bar-notice" role="status">
          <span>{notice}</span>
          <IconButton size="compact" label={t`Dismiss`} onClick={() => reviewMode.setNotice(null)}>
            <X aria-hidden="true" />
          </IconButton>
        </span>
      )}
    </div>
  );
}
