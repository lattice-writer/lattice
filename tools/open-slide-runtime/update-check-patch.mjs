// Open Slide checks npm for a newer @open-slide/core and offers to install it
// and restart. Lattice pins the version it ships and updates it with the app,
// so the embedded editor must never reach the registry or offer an update.
//
// The server's `/__update-check` and `/__update-package` routes are blocked in
// server.mjs, along with `/__release-notes`, which reads the release notes
// from the network. This patch is the page's side: the update poll never
// starts and the "what's new" dialog never mounts. The ⌘K update commands are
// removed with the rest of that menu's chrome (home-chrome.mjs).

import { moduleFilePath, replaceRequired } from "./patch-contract.mjs";

const USE_UPDATE = "/@open-slide/core/src/app/lib/use-update.ts";
const APP = "/@open-slide/core/src/app/app.tsx";

const INIT_UPDATES = `  initialized = true;
  void showWhatsNewAfterUpdate();
  void checkForUpdate();
  void resumeRunningUpdate();
`;

const WHATS_NEW_IMPORT = "import { WhatsNewDialog } from './components/update/whats-new-dialog';\n";
const WHATS_NEW_DIALOG = `      {/* Above the routes so a locked update survives back/forward navigation. */}
      {import.meta.env.DEV && <WhatsNewDialog />}
`;

export function transformOpenSlideUpdateCheck(source, id) {
  const modulePath = moduleFilePath(id);
  if (modulePath.endsWith(USE_UPDATE)) {
    return replaceRequired(source, INIT_UPDATES, "  initialized = true;\n", "update check");
  }
  if (modulePath.endsWith(APP)) {
    const withoutImport = replaceRequired(source, WHATS_NEW_IMPORT, "", "update check");
    return replaceRequired(withoutImport, WHATS_NEW_DIALOG, "", "update check");
  }
  return null;
}
