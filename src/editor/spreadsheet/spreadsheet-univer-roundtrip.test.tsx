/**
 * The editor over the real Univer, not a stand-in: what an upgrade of Univer
 * may not change is the file it was given. The fixture was written by this
 * editor on Univer 0.25.1 (formulas, a shared formula, styles, merges, three
 * sheets, frozen panes, rich text and a defined name).
 */
import { act, cleanup, render, waitFor } from "@testing-library/react";
import fc from "fast-check";
import { readFileSync } from "node:fs";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { createSpreadsheetUniver } from "./spreadsheet-univer";
import type { LatticeSpreadsheetFile, SpreadsheetWorkbookData } from "./spreadsheet-types";

const live = vi.hoisted(() => ({ api: null as ReturnType<typeof createSpreadsheetUniver>["univerAPI"] | null }));
vi.mock("./spreadsheet-univer", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./spreadsheet-univer")>();
  return {
    ...actual,
    createSpreadsheetUniver: (...args: Parameters<typeof actual.createSpreadsheetUniver>) => {
      const created = actual.createSpreadsheetUniver(...args);
      live.api = created.univerAPI;
      return created;
    },
  };
});

import { SpreadsheetEditor } from "./spreadsheet-editor";

const FIXTURE = readFileSync("src/editor/spreadsheet/fixtures/univer-0.25.1.lattice-sheet", "utf8");
const TUTORIAL = readFileSync("src-tauri/templates/tutorial/attention-results.lattice-sheet", "utf8");
const getContext = HTMLCanvasElement.prototype.getContext;

/** jsdom draws nothing; Univer only needs a context that takes its calls. */
function silentContext(canvas: HTMLCanvasElement) {
  const metrics = { actualBoundingBoxAscent: 8, actualBoundingBoxDescent: 2, fontBoundingBoxAscent: 8, fontBoundingBoxDescent: 2 };
  const methods: Record<string, unknown> = {
    canvas,
    measureText(text: string) { return { width: text.length * 7, ...metrics }; },
    getTransform() { return { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }; },
  };
  return new Proxy(methods, {
    get: (target, key: string) => key in target ? target[key] : () => ({ addColorStop() {} }),
  });
}

beforeAll(() => {
  HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement) { return silentContext(this); } as never;
  vi.stubGlobal("Path2D", class { addPath() {} rect() {} moveTo() {} lineTo() {} closePath() {} arc() {} });
});
afterAll(() => {
  HTMLCanvasElement.prototype.getContext = getContext;
  vi.unstubAllGlobals();
});
async function close() {
  cleanup();
  live.api = null;
  // The editor disposes Univer on the next task.
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
}
afterEach(close);

async function open(source: string) {
  // Univer warns about the zero-sized layout jsdom gives it.
  vi.spyOn(console, "warn").mockImplementation(() => {});
  const onChange = vi.fn<(next: string) => void>();
  const element = (text: string) => <SpreadsheetEditor path="a.lattice-sheet" source={text} onChange={onChange} onPersist={async () => true} />;
  const view = render(element(source));
  await waitFor(() => expect(live.api?.getActiveWorkbook()).toBeTruthy());
  const api = live.api!;
  const sheet = () => api.getActiveWorkbook()!.getSheets()[0];
  /** The workbook last written to the file. */
  const written = () => (JSON.parse(onChange.mock.lastCall![0]) as LatticeSpreadsheetFile).workbook;
  return { api, sheet, onChange, written, rewrite: (text: string) => view.rerender(element(text)) };
}

type Editor = Awaited<ReturnType<typeof open>>;

const workbookOf = (source: string) => (JSON.parse(source) as LatticeSpreadsheetFile).workbook;

/** `workbook` without the cell the test typed into, and the style it added to `source`. */
function without(workbook: SpreadsheetWorkbookData, source: string, row: number, column: number): SpreadsheetWorkbookData {
  const output = structuredClone(workbook);
  const cells = output.sheets[output.sheetOrder.find((id) => output.sheets[id].cellData[row]?.[column])!].cellData;
  const style = cells[row][column].s;
  delete cells[row][column];
  if (Object.keys(cells[row]).length === 0) delete cells[row];
  if (typeof style === "string" && !(style in workbookOf(source).styles)) delete output.styles[style];
  return output;
}

/** `workbook` without its formulas' results, which opening a file works out again. */
function withoutResults(workbook: SpreadsheetWorkbookData): SpreadsheetWorkbookData {
  const output = structuredClone(workbook);
  for (const sheet of Object.values(output.sheets)) {
    for (const row of Object.values(sheet.cellData)) {
      for (const value of Object.values(row)) {
        if (!value.f) continue;
        delete value.v;
        delete value.t;
      }
    }
  }
  return output;
}

/** A value cell or a formula with a stored result, which need not be the right one. */
const cell = (styleIds: string[]) => fc.tuple(
  fc.oneof(
    fc.string({ unit: fc.constantFrom("a", "Z", " ", "0", "7", ".", "=", "%", "<", "&", '"', "'", "中", "é", "😀"), minLength: 1, maxLength: 12 }).map((v) => ({ v, t: 1 })),
    fc.oneof(fc.integer(), fc.double({ noNaN: true, noDefaultInfinity: true })).map((v) => ({ v: v || 0, t: 2 })),
    fc.constantFrom(0, 1).map((v) => ({ v, t: 3 })),
    fc.tuple(fc.constantFrom("=SUM(A1:B2)", "=A1*2", "=total+1", "=0.1+0.2", '=IF(B1>0,"是","否")'), fc.integer()).map(([f, v]) => ({ f, v, t: 2 })),
  ),
  fc.option(fc.constantFrom(...styleIds), { nil: undefined }),
).map(([value, s]) => (s ? { ...value, s } : value));

const color = fc.constantFrom("#000000", "#ffffff", "#475569", "#FF0000");
const style = fc.record({
  bl: fc.constant(1), it: fc.constant(1), ul: fc.constant({ s: 1 }), st: fc.constant({ s: 1 }), ff: fc.constantFrom("Georgia", "Arial"),
  fs: fc.integer({ min: 8, max: 32 }), ht: fc.constantFrom(1, 2, 3), vt: fc.constantFrom(1, 2, 3), tb: fc.constantFrom(1, 2, 3),
  bg: fc.record({ rgb: color }), cl: fc.record({ rgb: color }), n: fc.record({ pattern: fc.constantFrom("0.0%", "#,##0.00", "yyyy-mm-dd", "@") }),
  bd: fc.record({ b: fc.record({ s: fc.constantFrom(1, 8), cl: fc.record({ rgb: color }) }) }),
}, { requiredKeys: [] });

/** Merged areas in their own rows below the values, so no two overlap. */
const merges = fc.subarray([12, 14, 16]).map((rows) => rows.map((row) => ({ startRow: row, endRow: row + 1, startColumn: 0, endColumn: 2 })));
const freeze = fc.oneof(
  // Unfrozen as Univer writes it, and as a new Lattice file holds it.
  fc.constantFrom(-1, 0).map((start) => ({ startColumn: start, startRow: start, xSplit: 0, ySplit: 0 })),
  fc.tuple(fc.integer({ min: 1, max: 3 }), fc.integer({ min: 1, max: 3 })).map(([x, y]) => ({ startColumn: x, startRow: y, xSplit: x, ySplit: y })),
);

const STYLE_IDS = ["s0", "s1", "s2"];
const sheetParts = fc.record({
  cells: fc.array(fc.tuple(fc.nat(11), fc.nat(5), cell(STYLE_IDS)), { maxLength: 30 }),
  mergeData: merges,
  freeze,
  hidden: fc.constantFrom(0, 1),
  tabColor: fc.constantFrom("", "#00aa55"),
  rowHeight: fc.option(fc.integer({ min: 20, max: 80 }), { nil: undefined }),
  columnWidth: fc.option(fc.integer({ min: 40, max: 240 }), { nil: undefined }),
});

/** A `.lattice-sheet` on the fixture's sheet skeleton, with its values, styles and layout drawn at random. */
const workbookFile = fc.record({
  locale: fc.constantFrom("enUS", "zhCN", "zh-CN"),
  styles: fc.tuple(style, style, style),
  sheets: fc.array(sheetParts, { minLength: 1, maxLength: 3 }),
}).map(({ locale, styles, sheets }) => {
  const file = JSON.parse(FIXTURE) as LatticeSpreadsheetFile;
  const workbook = file.workbook;
  const skeleton = workbook.sheets.sheet_default;
  workbook.locale = locale;
  workbook.styles = Object.fromEntries(styles.map((value, index) => [STYLE_IDS[index], value]));
  workbook.sheetOrder = sheets.map((_, index) => (index ? `sheet_${index}` : "sheet_default"));
  workbook.sheets = Object.fromEntries(sheets.map((parts, index) => {
    const id = workbook.sheetOrder[index];
    const cellData: Record<number, Record<number, unknown>> = {};
    for (const [row, column, value] of parts.cells) (cellData[row] ??= {})[column] = value;
    return [id, {
      ...skeleton,
      id,
      // The fixture's defined name points into "Data".
      name: index ? `表 ${index}` : "Data",
      cellData,
      mergeData: parts.mergeData,
      freeze: parts.freeze,
      // A workbook opens on its first sheet, which stays visible.
      hidden: index ? parts.hidden : 0,
      tabColor: parts.tabColor,
      rowData: parts.rowHeight ? { 0: { h: parts.rowHeight, ia: 0 } } : {},
      columnData: parts.columnWidth ? { 0: { w: parts.columnWidth } } : {},
    }];
  })) as unknown as SpreadsheetWorkbookData["sheets"];
  return JSON.stringify(file);
});

describe("SpreadsheetEditor over Univer", () => {
  it("keeps any workbook as it was through an edit", async () => {
    await fc.assert(fc.asyncProperty(workbookFile, async (source) => {
      try {
        const { sheet, onChange, written } = await open(source);
        act(() => { sheet().getRange("J21").setValue({ v: "typed", s: { bl: 1 } }); });
        await waitFor(() => expect(onChange).toHaveBeenCalled(), { timeout: 5_000 });
        expect(withoutResults(without(written(), source, 20, 9))).toEqual(withoutResults(workbookOf(source)));
      } finally {
        await close();
      }
    }), { seed: 170, numRuns: 20 });
  }, 120_000);

  it.each([
    ["a file written by Univer 0.25.1", FIXTURE],
    // Univer 1.7 rejects the old locale spelling as a setting, not as file data.
    ["a file naming the zhCN locale", FIXTURE.replace('"locale": "enUS"', '"locale": "zhCN"')],
    ["a file naming the zh-CN locale", FIXTURE.replace('"locale": "enUS"', '"locale": "zh-CN"')],
  ])("keeps %s as it was through an edit", async (_label, source) => {
    const { sheet, onChange, written } = await open(source);
    // A new style has the editor save the whole workbook from Univer.
    act(() => { sheet().getRange("J21").setValue({ v: "typed", s: { bl: 1 } }); });

    await waitFor(() => expect(onChange).toHaveBeenCalled(), { timeout: 5_000 });
    expect(written().sheets.sheet_default.cellData[20][9].v).toBe("typed");
    expect(without(written(), source, 20, 9)).toEqual(workbookOf(source));
  });

  it("keeps the tutorial's sheet as it was, adding only the results of its formulas", async () => {
    const { sheet, onChange, written } = await open(TUTORIAL);
    act(() => { sheet().getRange("J21").setValue({ v: "typed", s: { bl: 1 } }); });

    await waitFor(() => expect(onChange).toHaveBeenCalled(), { timeout: 5_000 });
    const output = without(written(), TUTORIAL, 20, 9);
    for (const row of Object.values(output.sheets.results.cellData)) {
      for (const cell of Object.values(row)) if (cell.f) expect(cell.v).toEqual(expect.any(Number));
    }
    // The plugin records Univer adds to a file that has none.
    delete output.resources;
    expect(withoutResults(output)).toEqual(workbookOf(TUTORIAL));
  });

  it("offers Format painter and Clear formatting as soon as a file is open", async () => {
    await open(FIXTURE);
    // Univer left to itself takes more than 3 s.
    await waitFor(() => {
      for (const name of ["Format painter", "Clear formatting"]) expect(document.querySelector<HTMLButtonElement>(`[aria-label="${name}"]`)?.disabled).toBe(false);
    }, { timeout: 2_000 });
  });

  // Each is the only edit: nothing after it may be what carries the formula to the file.
  it.each<[string, string, (editor: Editor) => unknown, string]>([
    ["typed into an empty cell", "J21", ({ sheet }) => sheet().getRange("J21").setValue("=B3+1"), "=B3+1"],
    ["typed as a function of a range", "J21", ({ sheet }) => sheet().getRange("J21").setValue("=SUM(B3:B5)"), "=SUM(B3:B5)"],
    ["typed over another formula", "B6", ({ sheet }) => sheet().getRange("B6").setValue("=B3+1"), "=B3+1"],
    ["pasted", "J21", ({ api, sheet }) => {
      sheet().getRange("J21").activate();
      // Univer registers its paste command only some time after the workbook is up.
      return waitFor(() => api.pasteIntoSheet(undefined, "=B3+1"), { timeout: 5_000 });
    }, "=B3+1"],
  ])("saves a formula %s, with its result", async (_label, notation, edit, formula) => {
    const editor = await open(FIXTURE);
    await act(async () => { await edit(editor); });
    const range = () => editor.sheet().getRange(notation);
    await waitFor(() => expect(range().getValue()).toEqual(expect.any(Number)), { timeout: 5_000 });
    const result = range().getValue();
    const row = range().getRow();
    const column = range().getColumn();
    // Closed at once: the file has what the cell was showing.
    await close();

    expect(editor.onChange).toHaveBeenCalled();
    expect(editor.written().sheets.sheet_default.cellData[row][column]).toMatchObject({ f: formula, v: result });

    const reopened = await open(editor.onChange.mock.lastCall![0]);
    expect(reopened.sheet().getRange(notation).getFormula()).toBe(formula);
    expect(reopened.sheet().getRange(notation).getValue()).toBe(result);
  });

  it("saves the formulas a fill down writes, with their results", async () => {
    const { sheet, onChange, written } = await open(FIXTURE);
    act(() => { sheet().getRange("J21").setValue("=B3+1"); });
    await waitFor(() => expect(written().sheets.sheet_default.cellData[20]?.[9]?.f).toBe("=B3+1"), { timeout: 5_000 });

    await act(async () => { await sheet().getRange("J21").autoFill(sheet().getRange("J21:J23")); });
    await waitFor(() => expect(sheet().getRange("J23").getValue()).toEqual(expect.any(Number)), { timeout: 5_000 });
    const results = ["J22", "J23"].map((notation) => sheet().getRange(notation).getValue());
    await close();

    const cells = written().sheets.sheet_default.cellData;
    expect(onChange).toHaveBeenCalled();
    expect([cells[21]?.[9]?.v, cells[22]?.[9]?.v]).toEqual(results);
    const reopened = await open(onChange.mock.lastCall![0]);
    expect(reopened.sheet().getRange("J22").getFormula()).toBe("=B4+1");
    expect(reopened.sheet().getRange("J23").getFormula()).toBe("=B5+1");
  });

  it("writes nothing when a file is opened and its formulas worked out", async () => {
    const { sheet, onChange } = await open(TUTORIAL);
    const results = () => sheet().getSheet().getCellMatrix();
    const formulas: Array<[number, number]> = [];
    for (const [row, cells] of Object.entries(workbookOf(TUTORIAL).sheets.results.cellData)) {
      for (const [column, value] of Object.entries(cells)) if (value.f) formulas.push([Number(row), Number(column)]);
    }
    await waitFor(() => {
      for (const [row, column] of formulas) expect(results().getValue(row, column)?.v).toEqual(expect.any(Number));
    }, { timeout: 5_000 });
    await close();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("shows results of the values a closed file was rewritten with, leaving the file alone until an edit", async () => {
    const stale = JSON.parse(FIXTURE) as LatticeSpreadsheetFile;
    // B6 still holds the result of B3 as it was.
    stale.workbook.sheets.sheet_default.cellData[2][1].v = 100;
    const { sheet, onChange } = await open(JSON.stringify(stale));

    await waitFor(() => expect(sheet().getRange("B6").getValue()).toBe(107), { timeout: 5_000 });
    // The Excel export takes this snapshot.
    expect(sheet().getSheet().getCellRaw(5, 1)?.v).toBe(107);
    await close();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("draws an outside rewrite and works its formulas out again", async () => {
    const { sheet, rewrite } = await open(FIXTURE);
    const next = JSON.parse(FIXTURE) as LatticeSpreadsheetFile;
    next.workbook.sheets.sheet_default.cellData[2][1].v = 100;
    act(() => rewrite(JSON.stringify(next)));

    await waitFor(() => expect(sheet().getRange("B6").getValue()).toBe(107));
    expect(sheet().getRange("B3").getValue()).toBe(100);
  });

  it("rebuilds the workbook when an outside rewrite renames a sheet", async () => {
    const { sheet, rewrite } = await open(FIXTURE);
    const next = JSON.parse(FIXTURE) as LatticeSpreadsheetFile;
    next.workbook.sheets.sheet_default.name = "Renamed";
    next.workbook.sheets.sheet_default.cellData[2][1].v = 100;
    act(() => rewrite(JSON.stringify(next)));

    await waitFor(() => expect(sheet().getSheetName()).toBe("Renamed"), { timeout: 5_000 });
    expect(sheet().getRange("B3").getValue()).toBe(100);
    await waitFor(() => expect(sheet().getRange("B6").getValue()).toBe(107), { timeout: 5_000 });
  });

  it("keeps reserved characters out of a typed value, and takes the edit back on undo", async () => {
    const { api, sheet, onChange, written } = await open(FIXTURE);
    act(() => { sheet().getRange("J21").setValue("a\u001cb"); });
    await waitFor(() => expect(onChange).toHaveBeenCalled(), { timeout: 5_000 });
    expect(written().sheets.sheet_default.cellData[20][9].v).toBe("ab");

    onChange.mockClear();
    await act(async () => { await api.undo(); });
    await waitFor(() => expect(onChange).toHaveBeenCalled(), { timeout: 5_000 });
    expect(written()).toEqual(workbookOf(FIXTURE));
  });
});
