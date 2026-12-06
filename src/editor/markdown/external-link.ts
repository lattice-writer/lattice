/** Opening a web or mail link in the default application, shared by the visual editor and Markdown source mode. */
import { t } from "@lingui/core/macro";
import { openUrl } from "@tauri-apps/plugin-opener";
import { hostErrorMessage } from "../../app-utils";
import { notifyError } from "../../telemetry/app-notify";

export const WEB_LINK = /^(?:https?:|mailto:)/i;

/** A refusal from the opener is shown, never swallowed. */
export function openExternalLink(href: string) {
  openUrl(href).catch((reason: unknown) => {
    notifyError(t`Links`, t`Could not open the link`, { detail: hostErrorMessage(reason) });
  });
}
