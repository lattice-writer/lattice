/**
 * The project history's own changes: each asks first, then runs. Loaded on the
 * first one, which keeps the questions and their answers out of the startup
 * chunk (`EAGER_JS_BUDGET_BYTES`).
 */
import { msg } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import { confirmAction, toMessage, type ConfirmActionOptions } from "../app-utils";
import { i18n } from "../i18n";
import { showError } from "./notify";

export type HistoryChange =
  | { revert: string; projectRoot: string }
  | { revertFile: string; path: string }
  | { remove: string };

function asked(change: HistoryChange): { question: ConfirmActionOptions; run: () => Promise<unknown> } {
  if ("revert" in change) {
    return {
      question: {
        message: i18n._(msg`Restore the project to the state before this change? The restore will be added as a new history entry.`),
        confirmLabel: i18n._(msg`Restore project`),
      },
      run: () => invoke("revert_transaction", { transactionId: change.revert, projectRoot: change.projectRoot }),
    };
  }
  if ("revertFile" in change) {
    const { path } = change;
    return {
      question: {
        message: i18n._(msg`Restore only “${path}” to the state before this change? The restore will be added as a new history entry.`),
        confirmLabel: i18n._(msg`Restore file`),
      },
      run: () => invoke("revert_history_file", { transactionId: change.revertFile, path }),
    };
  }
  return {
    question: {
      message: i18n._(msg`Delete this history entry? This cannot be undone.`),
      confirmLabel: i18n._(msg`Delete entry`),
      destructive: true,
    },
    run: () => invoke("delete_history_entry", { transactionId: change.remove }),
  };
}

/** Run `change` once the reader confirms it, then `after`; a failure becomes an error toast. */
export async function changeHistory(change: HistoryChange, after: () => Promise<void>) {
  const { question, run } = asked(change);
  if (!await confirmAction(question)) return;
  try {
    await run();
    await after();
  } catch (reason) {
    showError(toMessage(reason));
  }
}
