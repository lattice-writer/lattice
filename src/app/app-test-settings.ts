/**
 * The real Settings dialog for an App suite's `appHarness`. Importing this puts Settings in the suite's
 * import graph, so only the suites that test Settings do.
 */
import { beforeAll, vi } from "vitest";

export { SettingsDialogSurface as settingsDialog } from "../settings/settings-dialog-surface";

// Compiled before the first test: a suite's first open was otherwise a cold transform inside a `findBy…`,
// which a busy runner outlasts. `importActual`, since app-settings-shell-focus holds the mocked chunk back.
// eslint-disable-next-line lingui/no-unlocalized-strings -- a module path
beforeAll(async () => { await vi.importActual("../settings/settings-dialog"); });
