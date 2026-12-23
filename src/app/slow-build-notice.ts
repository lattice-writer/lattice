import { t } from "@lingui/core/macro";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { notifyWarning } from "../telemetry/app-notify";

/**
 * How long one pass runs before the writer is told it may be stuck (a macro
 * that recurses forever, a figure that never finishes) and offered Stop. Only
 * a notice: a large document can legitimately take this long, so nothing is
 * stopped for it.
 */
const SLOW_BUILD_MINUTES = 10;
const SLOW_BUILD_NOTICE = "build-still-running";

/** Watch one build pass; the returned function ends the watch and takes its notice down. */
export function watchSlowBuild(stop: () => unknown): () => void {
  const timer = setTimeout(() => {
    const minutes = SLOW_BUILD_MINUTES;
    notifyWarning(t`Build`, t`Still building after ${minutes} minutes. Something in the document may be looping; stop the build if it does not finish.`, {
      timeoutMs: 0,
      dedupeKey: SLOW_BUILD_NOTICE,
      primaryAction: { label: t`Stop`, onClick: () => void stop() },
    });
  }, SLOW_BUILD_MINUTES * 60_000);
  return () => {
    clearTimeout(timer);
    dismissAppToastByDedupeKey(SLOW_BUILD_NOTICE);
  };
}
