/**
 * The question a build asks when it left the project's latexmkrc out and this
 * computer has no answer about that file: a notice that leaves the editor
 * free. Closing it keeps the file from running.
 */
import { invoke } from "@tauri-apps/api/core";
import { msg } from "@lingui/core/macro";
import { toMessage } from "../app-utils";
import type { CompileDiagnostic } from "../build/compile-diagnostics";
import { i18n } from "../i18n";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { notifyError, notifyWarning } from "../telemetry/app-notify";
import { LATEXMKRC_QUESTION } from "./use-build-permissions";

/** Whether the answer was saved. */
export async function answerLatexmkrc(
  project: { root: string; projectId: string },
  refused: CompileDiagnostic,
  allow: boolean,
): Promise<boolean> {
  dismissAppToastByDedupeKey(LATEXMKRC_QUESTION);
  try {
    await invoke("answer_latexmkrc", { projectRoot: project.root, projectId: project.projectId, version: refused.params?.version ?? "", allow });
    return true;
  } catch (reason) {
    notifyError(i18n._(msg`Builds`), i18n._(msg`Could not save the setting`), { detail: toMessage(reason) });
    return false;
  }
}

export function askLatexmkrc(
  project: { root: string; projectId: string; name: string },
  refused: CompileDiagnostic,
  allowed: () => void,
) {
  const { name } = project;
  const file = refused.params?.file ?? "latexmkrc";
  const answer = (allow: boolean) => void answerLatexmkrc(project, refused, allow).then((saved) => {
    if (saved && allow) allowed();
  });
  notifyWarning(i18n._(msg`Builds`), i18n._(msg`${name}’s ${file} was not run`), {
    detail: i18n._(msg`It can run any program on this computer. Allow it only if you trust where the project came from.`),
    dedupeKey: LATEXMKRC_QUESTION,
    timeoutMs: 0,
    // The safe answer leads, in the notice's one filled button.
    primaryAction: { label: i18n._(msg`Keep off`), onClick: () => answer(false) },
    secondaryAction: { label: i18n._(msg`Allow on this computer`), onClick: () => answer(true) },
    onDismiss: () => answer(false),
  });
}
