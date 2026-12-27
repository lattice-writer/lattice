// Which Vitest files a Synara pin move runs (scripts/ci-tier.mjs): the Node
// version and upgrade checks, and the third-party credits. A break anywhere
// else waits for the nightly.
import { existsSync } from "node:fs";
import path from "node:path";

const PIN = "scripts/synara-runtime.json";
const TESTS = ["scripts/check-synara-upgrade.test.mjs", "scripts/lib/node-runtime.test.mjs", "src/settings/acknowledgements-settings.test.tsx", "src/settings/third-party-notices.test.ts"];

/**
 * The pin's tests when `files` holds nothing but the pin and documentation
 * (`isDoc`), else null for the usual selection. A listed test that is gone
 * also gives null: Vitest passes a filter that matches nothing.
 */
export function pinTests(files, isDoc) {
  const alone = files.includes(PIN) && files.every((file) => file === PIN || isDoc(file));
  return alone && TESTS.every((test) => existsSync(path.resolve(import.meta.dirname, "..", test))) ? TESTS : null;
}
