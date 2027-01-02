/** A stand-in for Univer's facade: enough of a workbook and its commands for the editor to drive. */
/* eslint-disable lingui/no-unlocalized-strings -- Univer's event names and cell notations, never shown */
import { vi } from "vitest";
import type { SpreadsheetCellData, SpreadsheetWorkbookData } from "./spreadsheet-types";

export type CellValues = Record<string, Record<string, SpreadsheetCellData | null>>;
type MockCommand = { id: string; type: number; params?: { unitId?: string; subUnitId?: string; cellValue?: CellValues } };
export type MockMenuItem = { id: string; title: string; tooltip?: string; icon?: string; action: () => void; order?: number };

type MockRange = ReturnType<typeof mockRange>;
export type MockWorkbook = ReturnType<typeof makeWorkbook>;
export type MockApi = ReturnType<typeof makeApi>;

/**
 * Where the stand-in records what a test reads back. It names no inferred type
 * of this file, which would make those types refer to themselves.
 */
type UniverRecords = { workbooks: unknown[]; menus: Array<{ item: MockMenuItem; path?: string }> };

export function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function mockRange(notation: string) {
  return {
    getA1Notation: () => notation,
    activate: vi.fn(),
    activateAsCurrentCell: vi.fn(),
  };
}

function makeSheet(snapshot: SpreadsheetWorkbookData, sheetId: string) {
  const sheet = () => snapshot.sheets[sheetId];
  const activeRange = mockRange("B2:C3");
  const activeCell = mockRange("B2");
  return {
    getSheetId: () => sheetId,
    getActiveRange: () => activeRange,
    getActiveCell: () => activeCell,
    getRange: (rowOrNotation: number | string, column?: number): MockRange =>
      mockRange(typeof rowOrNotation === "string" ? rowOrNotation : `${rowOrNotation}:${String(column)}`),
    getSheet: () => ({
      getCellRaw: (row: number, column: number) => sheet().cellData[row]?.[column] ?? null,
      getScrollLeftTopFromSnapshot: () => ({ scrollTop: sheet().scrollTop, scrollLeft: sheet().scrollLeft }),
    }),
    getZoom: () => sheet().zoomRatio,
    setDefaultStyle: vi.fn((style: Record<string, unknown>) => { sheet().defaultStyle = clone(style); }),
  };
}

function makeWorkbook(data: SpreadsheetWorkbookData) {
  const snapshot = clone(data);
  const sheets = new Map(snapshot.sheetOrder.map((sheetId) => [sheetId, makeSheet(snapshot, sheetId)]));
  const sheet = sheets.get(snapshot.sheetOrder[0])!;
  let activeSheet = sheet;
  const workbook = {
    data: snapshot,
    sheet,
    getId: () => snapshot.id,
    save: vi.fn(() => clone(snapshot)),
    getActiveSheet: () => activeSheet,
    getSheets: () => [...sheets.values()],
    getSheetBySheetId: (id: string) => sheets.get(id) ?? null,
    setActiveSheet: vi.fn((next: typeof sheet) => (activeSheet = next)),
  };
  return workbook;
}

export function makeApi(records: UniverRecords) {
  let active: MockWorkbook | null = null;
  const api = {
    Event: Object.fromEntries(["BeforeCommandExecute", "CommandExecuted", "SelectionChanged", "CellPointerMove", "SheetEditStarted", "SheetEditEnded", "ActiveSheetChanged"].map((name) => [name, name])),
    commandListener: undefined as ((command: MockCommand, options?: Record<string, unknown>) => void) | undefined,
    beforeListener: undefined as ((command: MockCommand) => void) | undefined,
    createWorkbook: (data: SpreadsheetWorkbookData) => {
      active = makeWorkbook(data);
      records.workbooks.push(active);
      return active;
    },
    disposeUnit: vi.fn(() => { active = null; }),
    // A command event carries its options beside the command's own fields.
    addEvent: (name: string, listener: (event: MockCommand & { options?: Record<string, unknown> }) => void) => {
      if (name === "BeforeCommandExecute") {
        api.beforeListener = listener;
        return { dispose: () => { if (api.beforeListener === listener) api.beforeListener = undefined; } };
      }
      if (name !== "CommandExecuted") return { dispose: vi.fn() };
      const forward = (command: MockCommand, options?: Record<string, unknown>) => listener({ ...command, options });
      api.commandListener = forward;
      return { dispose: () => { if (api.commandListener === forward) api.commandListener = undefined; } };
    },
    syncExecuteCommand: vi.fn((command: string, params: { subUnitId: string; cellValue: CellValues }) => {
      if (!active) return false;
      api.beforeListener?.({ id: command, type: 2, params });
      const cells = active.data.sheets[params.subUnitId].cellData;
      for (const [row, columns] of Object.entries(params.cellValue)) {
        for (const [column, value] of Object.entries(columns)) {
          if (value === null) delete cells[Number(row)]?.[Number(column)];
          else (cells[Number(row)] ??= {})[Number(column)] = clone(value);
        }
      }
      return true;
    }),
    getActiveWorkbook: () => active,
    getFormula: () => ({ executeCalculation: vi.fn() }),
    createMenu: (item: MockMenuItem) => {
      const menu: { item: MockMenuItem; path?: string } = { item };
      records.menus.push(menu);
      return { id: item.id, appendTo: (path: string) => { menu.path = path; } };
    },
  };
  return api;
}
