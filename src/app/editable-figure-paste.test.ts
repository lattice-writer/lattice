import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EditableFigureManifest } from "../editor/insert/editable-figure";
import { pasteEditableFigure } from "./editable-figure-paste";

const { invoke, confirmAction } = vi.hoisted(() => ({ invoke: vi.fn(), confirmAction: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../app-utils", async (original) => ({ ...await original<typeof import("../app-utils")>(), confirmAction }));

const SOURCE = "\\documentclass{article}\n\\usepackage{graphicx}\n\\graphicspath{{figures/}}\n\\begin{document}\nSee here.\n\\end{document}\n";
// A setting beside a definition is more than definitions, so both are shown before they are added (docs/editable-figures.md).
const PREAMBLE = ["\\providecommand\\cmpdmark[1]{\\textbf{#1}}", "\\setchemfig{atom sep=2em}"];
const manifest: EditableFigureManifest = {
  version: 1,
  source: { name: "scheme.reactio", data: "e30=" },
  outputs: [{ name: "scheme.tex", data: "" }],
  entry: "scheme.tex",
  preamble: PREAMBLE,
};

describe("pasting a figure whose preamble lines need a yes", () => {
  let view: EditorView;
  const selection = { anchor: SOURCE.indexOf("here"), head: SOURCE.indexOf("here") + "here".length };
  const paste = (figure = manifest) => pasteEditableFigure(view, figure, { projectRoot: "/p", refreshProject: async () => undefined });

  beforeEach(() => {
    view = new EditorView({ state: EditorState.create({ doc: SOURCE, selection }), parent: document.body });
    invoke.mockReset().mockImplementation(async (command: string) => command === "read_project_file"
      ? ""
      : { directory: "figures", entry: "scheme.tex", source: "figures/scheme.reactio", packages: [] });
  });
  afterEach(() => view.destroy());

  // The goal of the fix: Cancel on that question cancels the paste.
  it("leaves the project, the document and the selection as they were on Cancel", async () => {
    confirmAction.mockResolvedValue(false);
    await paste();
    expect(invoke).not.toHaveBeenCalledWith("import_editable_figure", expect.anything());
    expect(view.state.doc.toString()).toBe(SOURCE);
    expect(view.state.selection.main).toMatchObject({ from: selection.anchor, to: selection.head });
  });

  // A block of settings alone defines no command and was dropped without a question (docs/editable-figures.md).
  it("shows settings alone and adds them on a yes", async () => {
    confirmAction.mockResolvedValue(true);
    await paste({ ...manifest, preamble: [PREAMBLE[1]] });
    expect(confirmAction).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining(PREAMBLE[1]) }));
    expect(view.state.doc.toString()).toContain(`${PREAMBLE[1]}\n\\begin{document}`);
  });

  it("includes the figure and adds the lines on a yes", async () => {
    confirmAction.mockResolvedValue(true);
    await paste();
    expect(view.state.doc.toString()).toBe(SOURCE
      .replace("\\begin{document}", `${PREAMBLE.join("\n")}\n\\begin{document}`)
      .replace("See here.", "See \\input{figures/scheme}."));
  });
});
