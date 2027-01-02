/* eslint-disable lingui/no-unlocalized-strings -- Protocol keys and Agent tool errors/results are never rendered by Lattice UI. */

/**
 * The half of the Agent's spreadsheet tools that touches a workbook: Yjs and
 * the spreadsheet operations. It loads through `loadAgentSpreadsheetModel`
 * (`agent-spreadsheet-tools.ts`) with the first spreadsheet request, not at
 * startup; the registry the editor and App register with stays eager.
 */
import * as Y from "yjs";
import { isRecord } from "../app-utils";
import {
  applySpreadsheetBatch,
  parseSpreadsheetBatchUpdateArgs,
  parseSpreadsheetReadArgs,
  readSpreadsheet,
} from "../editor/spreadsheet/spreadsheet-operations";
import { withFormulaResults } from "../editor/spreadsheet/spreadsheet-results";
import {
  SPREADSHEET_AGENT_ORIGIN,
  reconcileSpreadsheetDoc,
  seedSpreadsheetDoc,
  spreadsheetDocContent,
  spreadsheetSnapshotFromDoc,
} from "../editor/spreadsheet/spreadsheet-yjs";
import { toolError } from "./agent-protocol";
import type { AgentSpreadsheetDocument } from "./agent-spreadsheet-tools";

export type SpreadsheetBatchResult = { appliedOperations: number; affectedCells: number; workbookRevision: number };

const SPREADSHEET_AGENT_REQUESTS_KEY = "spreadsheetAgentRequests";
const MAX_RECORDED_AGENT_REQUESTS = 256;

/** A workbook Y.Doc over a `.lattice-sheet` file's text, for a spreadsheet no editor has open. */
export function openSpreadsheetDoc(content: string): Y.Doc {
  const doc = new Y.Doc();
  if (content) doc.getText("content").insert(0, content);
  seedSpreadsheetDoc(doc);
  return doc;
}

/** A closed spreadsheet as the tools edit it: a save carries the results its edits lead to. */
export async function closedSpreadsheetDocument(
  path: string,
  file: { read: () => Promise<string>; write: (content: string) => Promise<void> },
): Promise<AgentSpreadsheetDocument> {
  const doc = openSpreadsheetDoc(await file.read());
  return {
    doc,
    canWrite: true,
    path,
    commit: async () => {
      reconcileSpreadsheetDoc(doc, await withFormulaResults(spreadsheetSnapshotFromDoc(doc)), SPREADSHEET_AGENT_ORIGIN);
      await file.write(spreadsheetDocContent(doc));
    },
    dispose: () => doc.destroy(),
  };
}

export async function readSpreadsheetRange(doc: Y.Doc, args: Record<string, unknown>): Promise<Record<string, unknown>> {
  const readArgs = parseSpreadsheetReadArgs(args);
  if (!readArgs.range) throw new Error("range is required.");
  const workbook = spreadsheetSnapshotFromDoc(doc);
  return readSpreadsheet(doc, readArgs, readArgs.include?.includes("values") === false ? workbook : await withFormulaResults(workbook));
}

/** Applies a batch once per request ID: a replayed ID returns the recorded result. */
export function recordedBatchResult(
  doc: Y.Doc,
  request: { id: string; action: string; args: Record<string, unknown> },
  args: Record<string, unknown>,
): SpreadsheetBatchResult {
  const batch = parseSpreadsheetBatchUpdateArgs(args);
  const requests = doc.getMap<unknown>(SPREADSHEET_AGENT_REQUESTS_KEY);
  const fingerprint = JSON.stringify({ action: request.action, args: request.args });
  const prior = requests.get(request.id);
  if (isRecord(prior)) {
    if (prior.fingerprint !== fingerprint || !isRecord(prior.result)) {
      throw toolError("This spreadsheet request ID was already used for a different payload.", "spreadsheet_request_id_conflict");
    }
    return prior.result as SpreadsheetBatchResult;
  }

  let result!: SpreadsheetBatchResult;
  doc.transact(() => {
    result = applySpreadsheetBatch(doc, batch);
    requests.set(request.id, { fingerprint, result, appliedAt: Date.now() });
    if (requests.size > MAX_RECORDED_AGENT_REQUESTS) {
      const oldest = [...requests.entries()]
        .filter(([id, value]) => id !== request.id && isRecord(value) && typeof value.appliedAt === "number")
        .sort(([, left], [, right]) => Number((left as Record<string, unknown>).appliedAt) - Number((right as Record<string, unknown>).appliedAt))[0];
      if (oldest) requests.delete(oldest[0]);
    }
  }, SPREADSHEET_AGENT_ORIGIN);
  return result;
}
