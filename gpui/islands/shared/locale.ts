/**
 * The interface language of an island page, activated from the app's own
 * catalog as the host names it (`doc:open`, `agent:open`, their `…:locale`).
 *
 * A request is compared with the last one asked for, not with the language
 * `i18n` has active: while a catalog is still loading, the active language is
 * the one before it, so a request for that language would look done and the
 * load in flight would land after it. A page the host told "zh-CN" and then
 * "en" before the Chinese catalog arrived stayed Chinese (LATA-159: the Git
 * workspace, first opened after a switch to English, read 更改 / PR, its queue
 * still holding the open message from the Chinese launch).
 * `activateAppLocale` drops a load a later request overtook.
 */
import { activateAppLocale } from "../../../src/i18n";

type Locale = "en" | "zh-CN";

let requested: Locale | null = null;
let activated: Promise<void> | null = null;

/** Activate `locale`; resolves once it is the active language, or a later request overtook it. */
export function activateLocale(locale: Locale): Promise<void> {
  if (requested !== locale || !activated) {
    requested = locale;
    // A load that failed is asked for again by the next request.
    activated = activateAppLocale(locale).catch((error: unknown) => {
      if (requested === locale) requested = null;
      throw error;
    });
  }
  return activated;
}
