import { isBibFilePath, isHtmlFilePath } from "../app-utils";
import { isRunnable, type RunCommands } from "../terminal/run-file";
import type { TrellisTabKind } from "./trellis-controller";

export type DocumentTools = "build" | "run" | "views" | "paper" | null;

/** Which tools a document panel's header carries for one document. */
export function documentTools(kind: TrellisTabKind, key: string, root = "", commands?: RunCommands): DocumentTools {
  if (kind === "paper") return "paper";
  if (kind !== "file") return null;
  const lower = key.toLocaleLowerCase();
  if (lower.endsWith(".tex")) return "build";
  // A code file (or any file given a command) runs where a document builds.
  if (isRunnable(root, key, commands)) return "run";
  return lower.endsWith(".md") || isHtmlFilePath(key) || isBibFilePath(key) ? "views" : null;
}
