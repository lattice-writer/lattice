import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentType, ReactNode } from "react";
import { afterEach, describe, expect, it, vi, type Mock } from "vitest";
import type * as Y from "yjs";
import type { LatticeSpreadsheetFile, SpreadsheetWorkbookData } from "./spreadsheet-types";
import { applyRenderAppearance } from "./spreadsheet-univer";
import { clone, makeApi, type CellValues, type MockApi, type MockMenuItem, type MockWorkbook } from "./spreadsheet-univer-test-utils";

const univerMock = vi.hoisted(() => ({
  uiPlugin: class MockUniverUIPlugin {},
  api: null as MockApi | null,
  workbooks: [] as MockWorkbook[],
  presetConfigs: [] as Array<Record<string, unknown>>,
  registeredPlugins: [] as Array<{ plugin: unknown; options: unknown }>,
  menuSchemas: [] as Array<Record<string, unknown>>,
  menus: [] as Array<{ item: MockMenuItem; path?: string }>,
  disposed: 0,
  theme: { current: { white: "#fff", black: "#000", gray: {} }, setTheme: vi.fn(), setDarkMode: vi.fn() },
}));
const tauriMock = vi.hoisted(() => ({ invoke: vi.fn(), save: vi.fn() }));
/** Each mounted editor's workbook document, by path, as the Agent tools see it. */
const sheetDocs = vi.hoisted(() => new Map<string, Y.Doc>());

vi.mock("@univerjs/core", async (importOriginal) => ({
  ...await importOriginal<typeof import("@univerjs/core")>(),
  BorderStyleTypes: { THIN: 1 },
  CommandType: { COMMAND: 0, OPERATION: 1, MUTATION: 2 },
  DOCS_FORMULA_BAR_EDITOR_UNIT_ID_KEY: "UNIVER_FORMULA_BAR",
  IConfirmService: Symbol("IConfirmService"),
  LocaleType: { EN_US: "enUS", ZH_CN: "zhCN" },
  LogLevel: { WARN: 2 },
  ThemeService: class {},
  Univer: class {
    registerPlugin(plugin: unknown, options: unknown) {
      univerMock.registeredPlugins.push({ plugin, options });
    }
    dispose() { univerMock.disposed += 1; }
    __getInjector() {
      return {
        get: () => ({
          getCurrentTheme: () => univerMock.theme.current,
          setTheme: univerMock.theme.setTheme,
          setDarkMode: univerMock.theme.setDarkMode,
          getRenderUnitById: () => null,
          created$: { subscribe: () => ({ unsubscribe: vi.fn() }) },
          register: vi.fn(),
          onStage: () => new Promise(() => {}),
          mergeMenu: (schema: Record<string, unknown>) => { univerMock.menuSchemas.push(schema); },
        }),
      };
    }
  },
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauriMock.invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: tauriMock.save }));
vi.mock("@univerjs/core/facade", () => ({ FUniver: { newAPI: () => (univerMock.api = makeApi(univerMock)) } }));
vi.mock("@univerjs/engine-render", () => ({
  IRenderManagerService: Symbol("IRenderManagerService"),
  SHEET_VIEWPORT_KEY: { VIEW_MAIN: "viewMain" },
}));
vi.mock("@univerjs/ui", () => ({
  IconManager: Symbol("IconManager"),
  IMenuManagerService: Symbol("IMenuManagerService"),
  MenuItemType: { BUTTON: 0, SELECTOR: 1 },
  UniverUIPlugin: univerMock.uiPlugin,
}));
vi.mock("@univerjs/preset-sheets-core", () => ({
  UniverSheetsCorePreset: (config: Record<string, unknown>) => {
    univerMock.presetConfigs.push(config);
    return { plugins: [[univerMock.uiPlugin, { container: config.container }]] };
  },
}));
vi.mock("@univerjs/preset-sheets-core/locales/en-US", () => ({ default: {} }));
vi.mock("@univerjs/preset-sheets-core/locales/zh-CN", () => ({ default: {} }));
vi.mock("./spreadsheet-results", () => ({}));
vi.mock("../../agent/agent-spreadsheet-tools", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../agent/agent-spreadsheet-tools")>();
  return {
    ...actual,
    registerAgentSpreadsheetDocument: (...args: Parameters<typeof actual.registerAgentSpreadsheetDocument>) => {
      sheetDocs.set(args[0], args[1].doc);
      return actual.registerAgentSpreadsheetDocument(...args);
    },
  };
});

import { SpreadsheetEditor, type SpreadsheetEditorProps } from "./spreadsheet-editor";
import { ConfirmActionProvider } from "../../components/ui/confirm-action-dialog";
import { activateAppLocale } from "../../i18n";
import { executeAgentSpreadsheetToolRequest, SYNARA_SPREADSHEET_TOOL_REQUEST } from "../../agent/agent-spreadsheet-tools";
import { applySpreadsheetBatch, readSpreadsheet } from "./spreadsheet-operations";
import { createDefaultSpreadsheet, serializeSpreadsheetFile } from "./spreadsheet-yjs";

afterEach(() => {
  // Unmount leftover editors before resetting Univer mocks. A thrown assertion
  // skips the rest of the test, and the next case would then talk to the
  // previous workbook's export menu / sheet ids.
  cleanup();
  univerMock.api = null;
  for (const list of [univerMock.workbooks, univerMock.presetConfigs, univerMock.registeredPlugins, univerMock.menuSchemas, univerMock.menus]) list.length = 0;
  univerMock.disposed = 0;
  univerMock.theme.setTheme.mockClear();
  univerMock.theme.setDarkMode.mockClear();
  tauriMock.invoke.mockReset();
  tauriMock.save.mockReset();
  sheetDocs.clear();
  for (const token of ["--editor-bg", "--text-primary", "--border-subtle", "--border-strong"]) document.documentElement.style.removeProperty(token);
  delete document.documentElement.dataset.theme;
});

function renderSheet(
  { file = createDefaultSpreadsheet("Sheet"), wrapper, ...props }: Partial<SpreadsheetEditorProps> & { file?: LatticeSpreadsheetFile; wrapper?: ComponentType<{ children: ReactNode }> } = {},
) {
  const onChange = vi.fn<(next: string) => void>();
  const view = render(
    <SpreadsheetEditor path="sheet.lattice-sheet" source={serializeSpreadsheetFile(file.workbook)} onChange={onChange} onPersist={async () => true} {...props} />,
    { wrapper },
  );
  return { view, onChange, workbook: univerMock.workbooks[0] };
}

/** A default workbook, with the document foreign (Agent) edits reach it through. */
function renderSeeded() {
  const rendered = renderSheet({ path: "seeded.lattice-sheet", source: "" });
  return { doc: sheetDocs.get("seeded.lattice-sheet")!, ...rendered };
}

function emitMutation(workbook: MockWorkbook, cellValue?: CellValues) {
  univerMock.api?.commandListener?.({
    id: "sheet.mutation.set-range-values",
    type: 2,
    params: { unitId: workbook.getId(), subUnitId: workbook.sheet.getSheetId(), cellValue },
  });
}

/** Run `emit` inside act and let the editor's microtask-scheduled reconcile settle. */
const settled = (emit: () => void) => act(async () => {
  emit();
  await Promise.resolve();
});
const dispatchMutation = (workbook: MockWorkbook, cellValue?: CellValues) => settled(() => emitMutation(workbook, cellValue));

async function savedWorkbook(onChange: Mock<(next: string) => void>): Promise<SpreadsheetWorkbookData> {
  await waitFor(() => expect(onChange).toHaveBeenCalled());
  return (JSON.parse(onChange.mock.calls.at(-1)?.[0] ?? "{}") as LatticeSpreadsheetFile).workbook;
}

const firstSheet = (workbook: SpreadsheetWorkbookData) => workbook.sheets[workbook.sheetOrder[0]];

describe("SpreadsheetEditor", () => {
  // Leo's A1 read "TiMtiMMIT□", and the cell editor opened on it empty:
  // Univer's own rich-text markers (\x1f…\x1e a link's range, \b a block)
  // inside a plain value. None reaches a cell, shown or written.
  it("shows a value holding Univer's reserved characters as its plain text", () => {
    const file = createDefaultSpreadsheet("Reserved");
    firstSheet(file.workbook).cellData[0] = { 0: { v: "TiMtiMMIT\x1f", t: 1 }, 1: { v: "a\bb\x1e\tc\nd", t: 1 } };
    const { workbook } = renderSheet({ file });
    expect(firstSheet(workbook.data).cellData[0][0].v).toBe("TiMtiMMIT");
    expect(firstSheet(workbook.data).cellData[0][1].v).toBe("ab\tc\nd");
  });

  it("leaves a reserved character in a cell nobody edits as the file has it", async () => {
    const file = createDefaultSpreadsheet("Reserved");
    firstSheet(file.workbook).cellData[0] = { 0: { v: "TiM\x1c", t: 1 } };
    const { onChange, workbook } = renderSheet({ file });
    firstSheet(workbook.data).cellData[20] = { 0: { v: "A note", t: 1 } };
    await dispatchMutation(workbook);
    expect(firstSheet(await savedWorkbook(onChange)).cellData).toMatchObject({ 0: { 0: { v: "TiM\x1c" } }, 20: { 0: { v: "A note" } } });
  });

  it("keeps Univer's reserved characters out of what an edit writes into a cell", () => {
    renderSheet();
    const params = { cellValue: { 0: { 0: { v: "MIT\x1f", t: 1 }, 1: { v: 3 } } } };
    univerMock.api?.beforeListener?.({ id: "sheet.mutation.set-range-values", type: 2, params });
    expect(params.cellValue[0][0].v).toBe("MIT");
    expect(params.cellValue[0][1].v).toBe(3);
  });

  it("contains a malformed native file instead of crashing the workspace", () => {
    const { view } = renderSheet({ source: "{}" });
    expect(view.getByRole("alert")).toHaveTextContent("Couldn’t open this spreadsheet");
    expect(univerMock.workbooks).toHaveLength(0);
  });

  it("restores and reports per-user sheet navigation without changing the file", () => {
    const file = createDefaultSpreadsheet("Views");
    const firstSheetId = file.workbook.sheetOrder[0];
    const secondSheetId = "sheet-local-view";
    file.workbook.sheetOrder.push(secondSheetId);
    file.workbook.sheets[secondSheetId] = { ...clone(file.workbook.sheets[firstSheetId]), id: secondSheetId, name: "Analysis", cellData: {} };
    const views = {
      [firstSheetId]: { zoomRatio: 1.1, scrollTop: 20, scrollLeft: 10 },
      [secondSheetId]: { zoomRatio: 1.5, scrollTop: 240, scrollLeft: 80 },
    };
    const onViewState = vi.fn();
    const { view, workbook } = renderSheet({
      file,
      initialViewState: { activeSheetId: secondSheetId, activeRange: "D5:F8", activeCell: "D5", sheets: views },
      onViewState,
    });

    expect(workbook.data.sheets[firstSheetId]).toMatchObject(views[firstSheetId]);
    expect(workbook.data.sheets[secondSheetId]).toMatchObject(views[secondSheetId]);
    expect(workbook.setActiveSheet).toHaveBeenCalledWith(workbook.getSheetBySheetId(secondSheetId));
    view.unmount();
    expect(onViewState).toHaveBeenLastCalledWith(expect.objectContaining({
      activeSheetId: secondSheetId,
      sheets: expect.objectContaining({ [secondSheetId]: views[secondSheetId] }),
    }));
  });

  it("attaches a Lattice scrollbar to the All Functions list while it is open", async () => {
    const { view } = renderSheet();
    const host = view.container.querySelector<HTMLElement>(".spreadsheet-univer-host");
    const panel = document.createElement("div");
    panel.dataset.uComp = "sheets-formula-functions-panel";
    panel.innerHTML = '<div><ul class="univer-overflow-y-auto"></ul></div>';
    const list = panel.querySelector<HTMLElement>("ul");
    const scrollbar = () => view.container.querySelector(".spreadsheet-functions-scrollbar-surface .external-scrollbar");

    expect(host).not.toBeNull();
    act(() => host?.append(panel));
    await waitFor(() => expect(scrollbar()).not.toBeNull());
    await waitFor(() => {
      fireEvent.pointerEnter(list!);
      expect(scrollbar()).toHaveAttribute("data-hovering");
    });
    act(() => panel.remove());
    await waitFor(() => expect(view.container.querySelector(".spreadsheet-functions-scrollbar-surface")).not.toBeInTheDocument());
  });

  it("reconciles local Univer commands into the native file", async () => {
    const { view, onChange, workbook } = renderSheet();
    const sheet = firstSheet(workbook.data);
    sheet.name = "Renamed";
    sheet.cellData[0] = { 0: { f: "=2+2", s: { bl: 1, ff: "Times New Roman" } } };
    sheet.mergeData = [{ startRow: 1, startColumn: 0, endRow: 1, endColumn: 1 }];

    await dispatchMutation(workbook);
    const savedSheet = firstSheet(await savedWorkbook(onChange));
    expect(savedSheet).toMatchObject({
      name: "Renamed",
      cellData: { 0: { 0: { f: "=2+2", s: { bl: 1, ff: "Times New Roman" } } } },
      mergeData: [{ startRow: 1, startColumn: 0, endRow: 1, endColumn: 1 }],
    });
    expect(savedSheet).not.toHaveProperty("defaultStyle");
    view.unmount();
    // Univer's nested React root must unmount after the outer React commit.
    // Doing it synchronously here triggers React 19's nested-root race.
    await waitFor(() => expect(univerMock.disposed).toBe(1));
  });

  it("preserves workbook instance without rebuild when resizing column width locally", async () => {
    const { onChange, workbook } = renderSheet();
    firstSheet(workbook.data).columnData = { 5: { w: 240 } };

    await dispatchMutation(workbook);
    await savedWorkbook(onChange);
    expect(univerMock.workbooks).toHaveLength(1);
    expect(univerMock.api?.disposeUnit).not.toHaveBeenCalled();
  });

  // Opening the tutorial sheet rewrote it and logged an Edit in History:
  // Univer's formula engine fills in computed values and plugin resources as
  // a sheet opens, and those were taken for a local edit.
  it("writes nothing for a sheet opened and closed unchanged, and Univer's derived values with the next edit", async () => {
    const file = createDefaultSpreadsheet("Results");
    firstSheet(file.workbook).cellData = { 3: { 5: { f: "=C4/C3" } }, 7: { 2: { f: "=AVERAGE(C3:C6)" } } };
    const opened = () => {
      const rendered = renderSheet({ file });
      const workbook = univerMock.workbooks.at(-1)!;
      return { ...rendered, workbook, sheet: firstSheet(workbook.data) };
    };
    // As Univer 0.25 does on open: its own mutations around the computed
    // values, which it writes with the cell mutation an edit uses (here both
    // on its own and folded into a snapshot of the formula mutations).
    const formulaEngine = async ({ workbook, sheet }: ReturnType<typeof opened>) => {
      const listener = univerMock.api!.commandListener!;
      const computed = (row: number, column: number, v: number) => {
        sheet.cellData[row][column] = { ...sheet.cellData[row][column], v, t: 2 };
        const params = { unitId: workbook.getId(), subUnitId: sheet.id, cellValue: { [row]: { [column]: { v, t: 2 } } } };
        listener({ id: "sheet.mutation.set-range-values", type: 2, params }, { onlyLocal: true, fromFormula: true });
      };
      await settled(() => computed(7, 2, 0.77825));
      await settled(() => {
        workbook.data.resources = [{ name: "SHEET_RANGE_PROTECTION_PLUGIN", data: "" }];
        listener({ id: "formula.mutation.set-formula-calculation-start", type: 2, params: {} });
        computed(3, 5, 1.0104712041884816);
        listener({ id: "formula.mutation.set-formula-calculation-result", type: 2, params: {} });
      });
    };
    const unchanged = opened();
    await formulaEngine(unchanged);
    unchanged.view.unmount();
    expect(unchanged.onChange).not.toHaveBeenCalled();

    const edited = opened();
    const { onChange, sheet, workbook } = edited;
    await formulaEngine(edited);
    sheet.cellData[20] = { 0: { v: "A note", t: 1 } };
    await dispatchMutation(workbook);
    expect(firstSheet(await savedWorkbook(onChange)).cellData).toMatchObject({ 3: { 5: { v: 1.0104712041884816 } }, 7: { 2: { v: 0.77825 } }, 20: { 0: { v: "A note" } } });
  });

  it("does not reconcile view-only Univer commands into the native file", async () => {
    const { onChange, workbook } = renderSheet();
    await settled(() => univerMock.api?.commandListener?.({ id: "sheet.operation.set-scroll", type: 1, params: { unitId: workbook.getId() } }));
    expect(onChange).not.toHaveBeenCalled();
    expect(workbook.save).not.toHaveBeenCalled();
  });

  it("writes sparse cell mutations without saving the whole Univer workbook", async () => {
    const { doc, workbook } = renderSeeded();
    workbook.save.mockClear();
    workbook.data.sheets[workbook.sheet.getSheetId()].cellData[0] = { 0: { v: "fast", t: 1 } };

    await dispatchMutation(workbook, { 0: { 0: { v: "fast", t: 1 } } });
    expect(readSpreadsheet(doc, { range: "A1", include: ["values"] }).values).toEqual([["fast"]]);
    expect(workbook.save).not.toHaveBeenCalled();
  });

  it("exports the current workbook as a binary Excel file", async () => {
    await activateAppLocale("zh-CN");
    tauriMock.save.mockResolvedValue("/tmp/results.xlsx");
    tauriMock.invoke.mockImplementation(async (command: string) => (
      command === "unasked_replacement" ? null : "/tmp/results.xlsx"
    ));
    renderSheet({ path: "results.lattice-sheet" });

    const factory = expect.any(Function);
    expect(univerMock.menuSchemas).toContainEqual({ "ribbon.start.layout": { "lattice.spreadsheet.formulas": {
      order: -2,
      menuItemFactory: factory,
      "lattice.spreadsheet.formulas.all": { order: 0, menuItemFactory: factory },
    } } });
    const formulas = (univerMock.menuSchemas[0]["ribbon.start.layout"] as Record<string, unknown>)["lattice.spreadsheet.formulas"] as {
      menuItemFactory: () => unknown;
      "lattice.spreadsheet.formulas.all": { menuItemFactory: () => unknown };
    };
    expect(formulas.menuItemFactory()).toMatchObject({
      commandId: "formula-ui.operation.insert-function",
      title: "公式",
      tooltip: "插入公式",
      icon: "FunctionIcon",
      type: 1,
      selections: ["SUMIF", "SUM", "AVERAGE", "IF", "COUNT", "MAX", "MIN"].map((name) => ({ label: { name }, value: name })),
    });
    expect(formulas["lattice.spreadsheet.formulas.all"].menuItemFactory()).toMatchObject({ title: "全部函数…", type: 0 });
    const exportMenu = univerMock.menus.filter(({ item }) => item.id === "lattice.spreadsheet.export-xlsx").at(-1);
    expect(exportMenu).toMatchObject({
      item: { title: "导出 Excel", tooltip: "导出 Excel", icon: "ExportIcon", order: Number.MAX_SAFE_INTEGER - 1 },
      path: "ribbon.start.others",
    });
    act(() => exportMenu?.item.action());

    await waitFor(() => expect(tauriMock.invoke).toHaveBeenCalledWith("save_xlsx", expect.anything(), expect.anything()));
    expect(tauriMock.save).toHaveBeenCalledWith(expect.objectContaining({
      title: "导出 Excel",
      defaultPath: "results.xlsx",
      filters: [{ name: "Excel 工作簿", extensions: ["xlsx"] }],
    }));
    expect(tauriMock.invoke).toHaveBeenCalledWith(
      "save_xlsx",
      expect.any(ArrayBuffer),
      expect.objectContaining({ headers: { "x-xlsx-destination": expect.any(String) } }),
    );
  });

  it("uses visual colors without replacing the spreadsheet's default font", async () => {
    const setTokens = (tokens: Record<string, string>) => {
      for (const [name, value] of Object.entries(tokens)) document.documentElement.style.setProperty(name, value);
    };
    setTokens({ "--editor-bg": "#123456", "--text-primary": "#fedcba", "--border-subtle": "#345678", "--border-strong": "#456789" });
    const file = createDefaultSpreadsheet("Appearance");
    const sheet = firstSheet(file.workbook);
    sheet.defaultStyle = { bl: 1 };
    const { onChange, workbook } = renderSheet({ file });

    const displayedSheet = workbook.data.sheets[sheet.id];
    expect(displayedSheet.defaultStyle).toMatchObject({
      bl: 1,
      bg: { rgb: "#123456" },
      cl: { rgb: "#fedcba" },
      bd: { b: { s: 1, cl: { rgb: "#456789" } }, r: { s: 1, cl: { rgb: "#456789" } } },
    });
    expect(displayedSheet.defaultStyle).not.toHaveProperty("ff");
    expect(displayedSheet.defaultStyle).not.toHaveProperty("fs");
    expect(univerMock.theme.setTheme).toHaveBeenCalledWith(expect.objectContaining({ gray: expect.objectContaining({ 0: "#123456", 1000: "#fedcba" }) }));
    expect(univerMock.theme.setDarkMode).toHaveBeenCalledWith(false);
    expect(univerMock.presetConfigs[0]).toMatchObject({
      ribbonType: "simple",
      sheets: {
        scrollConfig: {
          barSize: 8,
          barBorder: 0,
          thumbMargin: 2,
          thumbBackgroundColor: "rgba(0, 0, 0, 0)",
          trackBackgroundColor: "rgba(0, 0, 0, 0)",
          trackBorderColor: "rgba(0, 0, 0, 0)",
        },
      },
      menu: Object.fromEntries([
        "sheet.command.add-range-protection-from-toolbar",
        "sheet.contextMenu.permission",
        "sheet.command.add-range-protection-from-sheet-bar",
        "formula-ui.operation.insert-function.common",
        "formula-ui.operation.insert-function.financial",
        "formula-ui.operation.insert-function.database",
        "sheet.toolbar.text-to-number",
      ].map((id) => [id, { hidden: true }])),
    });

    await act(async () => {
      setTokens({ "--editor-bg": "#1b1b1d", "--text-primary": "#e9e9e7" });
      document.documentElement.dataset.theme = "dark";
      await Promise.resolve();
    });
    await waitFor(() => expect(univerMock.theme.setDarkMode).toHaveBeenLastCalledWith(true));
    expect(univerMock.theme.setTheme).toHaveBeenLastCalledWith(expect.objectContaining({
      gray: expect.objectContaining({ 0: "#1b1b1d", 200: "#456789", 300: "#345678", 1000: "#1b1b1d" }),
    }));
    // Stored inverted: Univer's dark canvas inverts them back to #1b1b1d and #e9e9e7.
    const darkEdge = { s: 1, cl: { rgb: "rgba(0, 0, 0, 0.12)" } };
    expect(displayedSheet.defaultStyle).toMatchObject({ bg: { rgb: "rgba(227, 227, 229, 1)" }, cl: { rgb: "rgba(23, 23, 21, 1)" }, bd: { b: darkEdge, r: darkEdge } });

    displayedSheet.name = "Changed";
    await dispatchMutation(workbook);
    expect((await savedWorkbook(onChange)).sheets[sheet.id].defaultStyle).toEqual({ bl: 1 });
  });

  // The ask: under a tint the toolbar takes the surface of the panel around it;
  // on Graphite the stylesheet's own neutral applies.
  it("hands the toolbar the tint's ground, and takes it back on Graphite", async () => {
    const root = document.documentElement;
    root.style.setProperty("--editor-bg", "#f6fbf6");
    const { view } = renderSheet();
    const host = view.container.querySelector<HTMLElement>(".spreadsheet-univer-host")!;
    const surface = () => host.style.getPropertyValue("--spreadsheet-ribbon-surface");
    expect(surface()).toBe("#f6fbf6");

    await act(async () => { root.style.setProperty("--editor-bg", "#fafafa"); });
    await waitFor(() => expect(surface()).toBe(""));
  });

  // The ask: under a tint the row numbers and column letters take the surface
  // of the panel around them; Graphite keeps its own header neutral. The
  // grounds are theme.css's light Graphite and Sage.
  it.each([
    ["#fafafa", "#F4F4F5"],
    ["#f6fbf6", "#f6fbf6"],
  ])("paints the headers of a sheet on %s in %s", (background, surface) => {
    const header = () => ({ setCustomHeader: vi.fn(), makeDirty: vi.fn() });
    const rows = header();
    const columns = header();
    const corner = { setProps: vi.fn(() => ({ makeDirty: vi.fn() })) };
    const render = {
      components: new Map<string, unknown>([
        ["__SpreadsheetRowHeader__", rows],
        ["__SpreadsheetColumnHeader__", columns],
        ["__SpreadsheetLeftTopPlaceholder__", corner],
      ]),
      scene: { makeDirty: vi.fn(), getViewport: () => undefined },
    };
    const renderManager = { getRenderUnitById: (id: string) => (id === "sheet" ? render : undefined) };

    applyRenderAppearance(renderManager as unknown as Parameters<typeof applyRenderAppearance>[0], "sheet", {
      background, foreground: "#242426", surface: "#fafafa", border: "#dddddd", gridline: "#cccccc", muted: "#5f5f64", dark: false,
    });

    for (const painted of [rows, columns]) {
      expect(painted.setCustomHeader).toHaveBeenCalledWith({ headerStyle: expect.objectContaining({ backgroundColor: surface }) });
    }
    expect(corner.setProps).toHaveBeenCalledWith(expect.objectContaining({ fill: surface }));
  });

  it.each([
    {
      locale: "en" as const,
      univer: { title: "Delete worksheet", children: "Confirm to delete this worksheet?", confirmText: "Confirm", cancelText: "Cancel" },
      dialog: "Delete worksheet?",
      description: "The worksheet and all of its contents will be removed",
      cancel: "Cancel",
      confirm: "Delete",
    },
    {
      locale: "zh-CN" as const,
      univer: { title: "删除工作表", children: "确认删除此工作表，删除后将不可找回，确定要删除吗？", confirmText: "确认", cancelText: "取消" },
      dialog: "删除工作表？",
      description: "这张工作表的内容会全部删除，无法恢复",
      cancel: "取消",
      confirm: "删除",
    },
  ])("routes $locale worksheet deletion through the Lattice destructive dialog", async ({ locale, univer, dialog, description, cancel, confirm }) => {
    await activateAppLocale(locale);
    renderSheet({ wrapper: ConfirmActionProvider });
    const uiRegistration = univerMock.registeredPlugins.find(({ plugin }) => plugin === univerMock.uiPlugin);
    // eslint-disable-next-line no-unsafe-optional-chaining -- a missing value fails the test either way
    const override = (uiRegistration?.options as {
      override: Array<[unknown, { useValue: { confirm(params: unknown): Promise<boolean> } }]>;
    }).override[0][1].useValue;

    let confirmation: Promise<boolean> | undefined;
    act(() => {
      confirmation = override.confirm({
        id: "sheet.confirm.remove-sheet",
        title: { title: univer.title },
        children: { title: univer.children },
        confirmText: univer.confirmText,
        cancelText: univer.cancelText,
      });
    });

    expect(await screen.findByRole("dialog", { name: dialog })).toHaveAccessibleDescription(description);
    expect(document.querySelector(".confirm-action-modal")).toHaveAttribute("data-destructive", "true");
    expect(screen.getByRole("button", { name: cancel })).toHaveFocus();
    fireEvent.click(screen.getByRole("button", { name: confirm }));
    await expect(confirmation).resolves.toBe(true);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("awaits a real local save before confirming an Agent update", async () => {
    const onPersist = vi.fn(async () => true);
    const { onChange } = renderSheet({ path: "agent.lattice-sheet", onPersist });

    const result = await executeAgentSpreadsheetToolRequest({
      type: SYNARA_SPREADSHEET_TOOL_REQUEST,
      version: 1,
      id: crypto.randomUUID(),
      action: "batch_update",
      args: { path: "agent.lattice-sheet", operations: [{ type: "set_values", range: "A1", values: [["Agent"]] }] },
      expiresAt: Date.now() + 10_000,
    });

    expect(onPersist).toHaveBeenCalledOnce();
    expect(result).toMatchObject({ ok: true, result: { persistenceConfirmed: true } });
    expect(firstSheet(await savedWorkbook(onChange)).cellData[0][0].v).toBe("Agent");
  });

  it("rebases a queued local command over a foreign update without losing either cell", async () => {
    const { doc, workbook } = renderSeeded();
    const sheet = firstSheet(workbook.data);
    sheet.cellData[0] = { 0: { v: "local", t: 1 } };

    await settled(() => {
      emitMutation(workbook, { 0: { 0: { v: "local", t: 1 } } });
      applySpreadsheetBatch(doc, { operations: [{ type: "set_values", range: "B1", values: [["remote"]] }] });
    });

    expect(readSpreadsheet(doc, { range: "A1:B1", include: ["values"] }).values).toEqual([["local", "remote"]]);
    expect(workbook.data.sheets[sheet.id].cellData[0]).toMatchObject({ 0: { v: "local" }, 1: { v: "remote" } });
  });

  it("patches foreign cells without echo and preserves view state across foreign structure changes", async () => {
    const { doc, workbook: initial } = renderSeeded();
    const localOrigins: unknown[] = [];
    doc.on("afterTransaction", (transaction) => {
      if (transaction.origin === "spreadsheet-local") localOrigins.push(transaction.origin);
    });
    Object.assign(firstSheet(initial.data), { scrollTop: 240, scrollLeft: 80, zoomRatio: 1.4 });
    const applyRemote = (operation: Parameters<typeof applySpreadsheetBatch>[1]["operations"][number]) =>
      settled(() => applySpreadsheetBatch(doc, { operations: [operation] }));

    await applyRemote({ type: "set_values", range: "A1", values: [[42]] });
    expect(univerMock.api?.syncExecuteCommand).toHaveBeenCalledWith(
      "sheet.mutation.set-range-values",
      expect.objectContaining({ cellValue: { 0: { 0: expect.objectContaining({ v: 42 }) } } }),
      { fromCollab: true },
    );

    await applyRemote({ type: "rename_sheet", sheet: "Sheet1", name: "Remote" });
    expect(univerMock.workbooks).toHaveLength(2);
    const replacement = univerMock.workbooks[1];
    expect(firstSheet(replacement.data)).toMatchObject({ name: "Remote", scrollTop: 240, scrollLeft: 80, zoomRatio: 1.4 });
    expect(replacement.setActiveSheet).toHaveBeenCalled();
    expect(localOrigins).toEqual([]);
  });

  it("draws an outside rewrite of the file without dropping the results worked out for its formulas", async () => {
    const file = createDefaultSpreadsheet("Outside");
    firstSheet(file.workbook).cellData = { 0: { 0: { v: "Baseline" }, 1: { f: "=1+1" } } };
    const onChange = vi.fn<(next: string) => void>();
    const editor = (source: string) => <SpreadsheetEditor path="outside.lattice-sheet" source={source} onChange={onChange} onPersist={async () => true} />;
    const view = render(editor(serializeSpreadsheetFile(file.workbook)));
    const workbook = univerMock.workbooks[0];
    const sheet = firstSheet(workbook.data);
    sheet.cellData[0][1] = { f: "=1+1", v: 2 };
    await settled(() => univerMock.api!.commandListener!({
      id: "sheet.mutation.set-range-values",
      type: 2,
      params: { unitId: workbook.getId(), subUnitId: sheet.id, cellValue: { 0: { 1: { v: 2 } } } },
    }, { onlyLocal: true, fromFormula: true }));

    firstSheet(file.workbook).cellData[0][0] = { v: "Baseline B" };
    await settled(() => view.rerender(editor(serializeSpreadsheetFile(file.workbook))));

    expect(sheet.cellData[0]).toMatchObject({ 0: { v: "Baseline B" }, 1: { f: "=1+1", v: 2 } });
    expect(firstSheet(await savedWorkbook(onChange)).cellData[0]).toMatchObject({ 0: { v: "Baseline B" }, 1: { f: "=1+1", v: 2 } });
  });

  // Univer lists a cell's fields in its own order. Drawing that as a change
  // recalculated the formula, which reordered it again: the page hung.
  it("does not redraw a cell whose fields only changed order", async () => {
    const { doc, workbook } = renderSeeded();
    const sheet = firstSheet(workbook.data);
    await settled(() => applySpreadsheetBatch(doc, { operations: [{ type: "set_values", range: "A1", values: [[1]] }] }));
    const cell = sheet.cellData[0][0];
    sheet.cellData[0][0] = Object.fromEntries(Object.entries(cell).reverse());
    await dispatchMutation(workbook, { 0: { 0: sheet.cellData[0][0] } });
    univerMock.api!.syncExecuteCommand.mockClear();

    await settled(() => applySpreadsheetBatch(doc, { operations: [{ type: "set_values", range: "B1", values: [["b"]] }] }));

    expect(univerMock.api!.syncExecuteCommand).toHaveBeenCalledTimes(1);
    expect(Object.keys(univerMock.api!.syncExecuteCommand.mock.calls[0][1].cellValue[0])).toEqual(["1"]);
  });

  // Univer lists a cell's fields in its own order. Drawing that as a change
  // recalculated the formula, which reordered it again: the page hung.
  it("does not redraw a cell whose fields only changed order", async () => {
    const { doc, workbook } = renderSeeded();
    const sheet = firstSheet(workbook.data);
    await settled(() => applySpreadsheetBatch(doc, { operations: [{ type: "set_values", range: "A1", values: [[1]] }] }));
    const cell = sheet.cellData[0][0];
    sheet.cellData[0][0] = Object.fromEntries(Object.entries(cell).reverse());
    await dispatchMutation(workbook, { 0: { 0: sheet.cellData[0][0] } });
    univerMock.api!.syncExecuteCommand.mockClear();

    await settled(() => applySpreadsheetBatch(doc, { operations: [{ type: "set_values", range: "B1", values: [["b"]] }] }));

    expect(univerMock.api!.syncExecuteCommand).toHaveBeenCalledTimes(1);
    expect(Object.keys(univerMock.api!.syncExecuteCommand.mock.calls[0][1].cellValue[0])).toEqual(["1"]);
  });
});
