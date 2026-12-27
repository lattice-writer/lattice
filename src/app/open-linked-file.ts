import { msg } from "@lingui/core/macro";
import { invoke } from "@tauri-apps/api/core";
import { toMessage } from "../app-utils";
import { i18n } from "../i18n";
import { baseName } from "../lib/base-name";
import { showError } from "./notify";

/** `lattice_core::project::LinkedFile`, which has already opened or selected
 * what Lattice does not show itself. */
type LinkedFile =
  | { action: "lattice"; path: string }
  | { action: "open" | "reveal" | "missing" };

/** A file link clicked in the Agent panel of the Tauri app. */
export async function openLinkedFile(
  link: { path: string; line: number | null },
  projectRoot: string,
  stillCurrent: () => boolean,
  openProjectPath: (path: string, line: number | null) => void,
) {
  const name = baseName(link.path);
  try {
    const found = await invoke<LinkedFile>("open_linked_file", { path: link.path, projectRoot });
    if (!stillCurrent()) return;
    if (found.action === "lattice") openProjectPath(found.path, link.line);
    else if (found.action === "missing") showError(i18n._(msg`${name} could not be found.`));
  } catch (reason) {
    const message = toMessage(reason);
    showError(i18n._(msg`Could not open ${name}. ${message}`));
  }
}
