/**
 * Formula results for a workbook no editor holds. A `.lattice-sheet` keeps the
 * result of each formula beside it, and nothing updates that when the file is
 * rewritten while closed, so the Agent's tools work the results out here, with
 * Univer's formula engine and nothing drawn.
 */
import { LifecycleService, LifecycleStages, LocaleType, LogLevel, Univer, UniverInstanceType, type IWorkbookData, type Workbook } from "@univerjs/core";
import { FUniver } from "@univerjs/core/facade";
import { UniverFormulaEnginePlugin } from "@univerjs/engine-formula";
import "@univerjs/engine-formula/facade";
import { UniverSheetsPlugin } from "@univerjs/sheets";
import { CalculationMode, UniverSheetsFormulaPlugin } from "@univerjs/sheets-formula";
import { clone, type SpreadsheetWorkbookData } from "./spreadsheet-types";

const hasFormula = (workbook: SpreadsheetWorkbookData) => workbook.sheetOrder.some((id) =>
  Object.values(workbook.sheets[id].cellData).some((row) => Object.values(row).some((cell) => cell.f || cell.si)));

/** Well past what the largest sheets take, so that a stalled engine is an error rather than an endless tool call. */
const CALCULATION_TIMEOUT_MS = 60_000;

/** `workbook` with every formula's result worked out from the values it holds now. */
export async function withFormulaResults(workbook: SpreadsheetWorkbookData): Promise<SpreadsheetWorkbookData> {
  if (!hasFormula(workbook)) return workbook;
  // Nothing here is shown, but Univer throws on a message asked for with no locale.
  const univer = new Univer({ locale: LocaleType.EN_US, locales: { [LocaleType.EN_US]: {} }, logLevel: LogLevel.WARN });
  try {
    univer.registerPlugin(UniverFormulaEnginePlugin);
    univer.registerPlugin(UniverSheetsPlugin);
    univer.registerPlugin(UniverSheetsFormulaPlugin, { initialFormulaComputing: CalculationMode.NO_CALCULATION });
    const unit = univer.createUnit<IWorkbookData, Workbook>(UniverInstanceType.UNIVER_SHEET, clone(workbook) as unknown as IWorkbookData);
    // Outside Node, the engine takes calculations only once Univer counts as
    // rendered, which nothing but its UI ever declares.
    univer.__getInjector().get(LifecycleService).stage = LifecycleStages.Rendered;
    const formula = FUniver.newAPI(univer).getFormula();
    formula.executeCalculation();
    await formula.onCalculationResultApplied(CALCULATION_TIMEOUT_MS);
    const computed = unit.save() as unknown as SpreadsheetWorkbookData;
    const output = clone(workbook);
    for (const id of output.sheetOrder) copyValues(output.sheets[id].cellData, computed.sheets[id].cellData);
    return output;
  } finally {
    univer.dispose();
  }
}

type Cells = SpreadsheetWorkbookData["sheets"][string]["cellData"];

/** Only values, so nothing else Univer normalizes on its way through reaches the file. */
function copyValues(target: Cells, computed: Cells): void {
  // Both sides: an array formula fills cells that hold no formula, and empties them when it shrinks.
  const keys = (left: object = {}, right: object = {}) => [...new Set([...Object.keys(left), ...Object.keys(right)])].map(Number);
  for (const row of keys(target, computed)) {
    for (const column of keys(target[row], computed[row])) {
      const next = computed[row]?.[column];
      const cell = target[row]?.[column];
      if ((cell?.v ?? null) === (next?.v ?? null)) continue;
      const output = (target[row] ??= {})[column] ??= {};
      if (next?.v === undefined || next.v === null) {
        delete output.v;
        delete output.t;
      } else Object.assign(output, { v: next.v, t: next.t });
    }
  }
}
