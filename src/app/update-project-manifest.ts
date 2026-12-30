import type { Dispatch, SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectManifest, ProjectSnapshot } from "../app-types";
import type { SettingsDialogProps } from "../settings/settings-dialog";
import { dismissAppToastByDedupeKey } from "../telemetry/app-log-store";
import { SHELL_ESCAPE_QUESTION } from "./shell-escape-offer";

/** Save what Settings changed in the project's manifest. Loaded on the first change. */
export async function updateProjectManifest(
  patch: Parameters<SettingsDialogProps["onUpdateManifest"]>[0],
  setProject: Dispatch<SetStateAction<ProjectSnapshot | null>>,
) {
  const { grammarIgnores } = patch;
  const saving = patch.spellingWords != null
    ? invoke<ProjectManifest>("set_project_spelling_words", { words: patch.spellingWords })
    : grammarIgnores
      ? invoke<ProjectManifest>("set_project_grammar_ignores", grammarIgnores)
      : invoke<ProjectManifest>("update_project_manifest", patch);
  const manifest = await saving.catch(async (error: unknown) => {
    // Turning shell escape off can hold while the project file cannot be
    // written, so the switch shows what the app now reads.
    if (patch.trusted != null) {
      const current = await invoke<ProjectSnapshot>("refresh_project");
      setProject((shown) => shown?.root === current.root ? { ...shown, manifest: current.manifest } : shown);
    }
    throw error;
  });
  // Setting the switch answers the question a notice may still be asking.
  if (patch.trusted != null) dismissAppToastByDedupeKey(SHELL_ESCAPE_QUESTION);
  setProject((current) => current ? { ...current, manifest } : current);
}
