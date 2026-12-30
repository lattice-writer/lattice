/**
 * The question a project asks as it opens when its file says shell escape is
 * on and this computer has no answer: a notice that leaves the editor free.
 * Closing it keeps shell escape off.
 */
import { invoke } from "@tauri-apps/api/core";
import { msg } from "@lingui/core/macro";
import type { ProjectManifest, ProjectSnapshot } from "../app-types";
import { toMessage } from "../app-utils";
import { i18n } from "../i18n";
import { notifyError, notifyWarning } from "../telemetry/app-notify";
import { SHELL_ESCAPE_QUESTION } from "./shell-escape-offer";

export function askShellEscape(snapshot: ProjectSnapshot, allowed: (manifest: ProjectManifest) => void) {
  const source = i18n._(msg`Builds`);
  const { name } = snapshot.manifest;
  const answer = (allow: boolean) => invoke<ProjectManifest>("answer_shell_escape", { projectRoot: snapshot.root, projectId: snapshot.manifest.projectId, allow })
    .then((manifest) => {
      if (allow) allowed(manifest);
    })
    .catch((reason: unknown) => {
      notifyError(source, i18n._(msg`Could not save the setting`), { detail: toMessage(reason) });
    });
  notifyWarning(source, i18n._(msg`${name} asks to allow shell escape`), {
    detail: i18n._(msg`Its builds could then run any program on this computer. Allow it only if you trust where the project came from.`),
    dedupeKey: SHELL_ESCAPE_QUESTION,
    timeoutMs: 0,
    // The safe answer leads, in the notice's one filled button.
    primaryAction: { label: i18n._(msg`Keep off`), onClick: () => answer(false) },
    secondaryAction: { label: i18n._(msg`Allow on this computer`), onClick: () => answer(true) },
    onDismiss: () => void answer(false),
  });
}
