import type { ProjectManifest, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { showError } from "./notify";

export const SHELL_ESCAPE_QUESTION = "shell-escape-question";

/**
 * As a project opens: take down the previous project's question and, when
 * this one asks for shell escape, load and show its own. The question stays
 * out of the startup bundle, which is at its size budget.
 */
export function offerShellEscape(
  snapshot: ProjectSnapshot,
  ownsProject: () => boolean,
  allowed: (manifest: ProjectManifest) => void,
) {
  dismissAppToastByDedupeKey(SHELL_ESCAPE_QUESTION);
  if (!snapshot.asksShellEscape) return;
  void import("./shell-escape-question")
    .then(({ askShellEscape }) => {
      if (!ownsProject()) return;
      askShellEscape(snapshot, (manifest) => {
        if (ownsProject()) allowed(manifest);
      });
    })
    .catch((reason: unknown) => showError(toMessage(reason)));
}
