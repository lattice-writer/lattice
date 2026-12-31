/**
 * The project's files as the Markdown page reaches them, through its host
 * (main.tsx's `md:read`, `md:load-asset` and `md:import-asset`, and `md:paste-refused`).
 */
import { hostErrorMessage } from "../../../src/app-utils";
import { showError } from "../../../src/app/notify";
import { host } from "../shared/host";

export const readProjectFile = (path: string) => host().request<string>("md:read", { path });

/** A figure as the host loads it: its URL, and a PDF page's width in points where the host knows it. */
type LoadedImage = { url: string; points?: number };

export const loadAsset = (path: string) => host().request<string | LoadedImage | null>("md:load-asset", { path })
  .then((loaded) => (typeof loaded === "string" ? loaded : loaded?.url ?? null))
  .catch(() => null);

/** An image the visual editor was given, saved under `figures/`; a refusal is shown, as the Tauri app's import shows it. */
async function importAsset(file: File): Promise<string | null> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let index = 0; index < bytes.length; index += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  return host().request<string | null>("md:import-asset", { base64: btoa(binary), type: file.type || "image/png" })
    .catch((reason: unknown) => {
      showError(hostErrorMessage(reason));
      return null;
    });
}

/** The visual editor's two ends of a pasted image: saved, or refused where the file takes no edits and the host says why (`md:paste-refused`). */
export const imageImports = {
  onImportAsset: importAsset,
  onImagePasteRefused: () => host().post("md:paste-refused"),
};
