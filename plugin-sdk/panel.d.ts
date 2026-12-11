// SPDX-License-Identifier: MIT
// The client a plugin panel's page gets as `window.lattice` (plugin API level
// 2). It is the page's only way to ask Lattice for anything: Lattice answers
// a topic exactly when the plugin's manifest declares it and the writer
// granted it.
import type { BibliographyEntriesResult, CommandContext } from "./api";

/** What a page may ask for, with the permission each needs. */
export interface Topics {
  /** `project-read = ["context"]` */
  "project.context": CommandContext;
  /** `project-read = ["bibliography"]` */
  "project.bibliography": BibliographyEntriesResult;
  /** `app-read = ["build-status"]` */
  "app.build-status": {
    state: "idle" | "running" | "succeeded" | "failed";
    errors: number;
    durationMs: number | null;
  };
  /** `app-read = ["agent-usage"]`. `available` is false until Lattice has a
   * usage feed of its own to read. */
  "app.agent-usage": { available: boolean };
}

/** Why a request was refused. */
export type RefusalCode = "notDeclared" | "notGranted" | "unknownTopic" | "unavailable" | "failed";

export interface RefusedError extends Error {
  code: RefusalCode;
}

export interface LatticePanelClient {
  /** The topic's value now. Rejects with a `RefusedError`. */
  read<T extends keyof Topics>(topic: T): Promise<Topics[T]>;
  /** Calls back with the value now and again each time it changes, or with
   * the refusal as `error`. Returns a function that stops it. */
  subscribe<T extends keyof Topics>(
    topic: T,
    listener: (value: Topics[T] | undefined, error?: RefusedError) => void,
  ): () => void;
}

declare global {
  interface Window {
    readonly lattice: LatticePanelClient;
  }
  const lattice: LatticePanelClient;
}
