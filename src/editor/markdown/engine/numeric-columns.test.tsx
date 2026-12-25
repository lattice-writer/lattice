/**
 * Number columns (numeric-columns.ts). Intent, as asked for the native app's
 * Markdown views: only a column confirmed to be numbers, with no alignment of
 * the author's, moves to the line's end; text, leading zeros, versions, dates,
 * mixed precision and merged cells stay; and the file is never written to.
 */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";
import { MarkdownPrintView } from "./print-view";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const aligned = () => [...surface().querySelectorAll(".lx-md-numeric-cell")].map((cell) => cell.textContent);
const table = (header: string, delimiter: string, ...rows: string[]) => [header, delimiter, ...rows].join("\n") + "\n";

afterEach(cleanup);

const renderEditor = (text: string, numericColumns = true) => {
  const onChangeMarkdown = vi.fn((_markdown: string) => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" numericColumns={numericColumns} onChangeMarkdown={onChangeMarkdown} onUndo={() => true} onRedo={() => true} />);
  return onChangeMarkdown;
};

/** The position inside the body cell reading `text`. */
function inCell(editor: Editor, text: string): number {
  let found = -1;
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name === "tableCell" && node.textContent === text) found = pos + 2;
    return found < 0;
  });
  return found;
}

describe("number columns", () => {
  it("moves whole columns of one precision, header included, in Chinese and English tables", () => {
    renderEditor(table("| 样本 | 耗时（ms） | Δ | Runs |", "| --- | --- | --- | --- |", "| baseline | 8.10 | +1.5 | **3** |", "| 全量 | 111.10 | −0.3 | 12 |", "| rerank |  | -2.0 | 0 |"));
    expect(aligned()).toEqual(["耗时（ms）", "Δ", "Runs", "8.10", "+1.5", "3", "111.10", "−0.3", "12", "", "-2.0", "0"]);
  });

  it.each([
    ["text among the numbers", "Score", "1", "n/a"],
    ["a unit", "Time", "12 ms", "15 ms"],
    ["a percentage", "Share", "12%", "15%"],
    ["a thousands separator", "Cost", "1,200", "3,400"],
    ["a leading zero", "编号", "007", "012"],
    ["a three-part version", "Release", "1.2.3", "1.3.0"],
    ["a version header", "版本", "1.1", "1.2"],
    ["a date", "Day", "2026-12-25", "2026-12-26"],
    ["a date header", "Date", "2026.11", "2026.12"],
    ["mixed precision", "Value", "1.5", "2.25"],
    ["code", "Id", "`41`", "`42`"],
    ["a single value", "N", "4", ""],
    ["math", "x", "$1$", "$2$"],
  ])("leaves a column with %s where it is", (_case, header, first, second) => {
    renderEditor(table(`| ${header} |`, "| --- |", `| ${first} |`, `| ${second} |`));
    expect(surface().querySelectorAll("td")).toHaveLength(2);
    expect(aligned()).toEqual([]);
  });

  it("keeps the author's alignment and leaves a table with merged cells alone", () => {
    renderEditor([
      table("| Left | Right | Centre | Auto |", "| :--- | ---: | :---: | --- |", "| 1 | 2 | 3 | 4 |", "| 5 | 6 | 7 | 8 |"),
      '<!-- lattice-table-layout:v1 {"spans":[[0,0,1,2]]} -->',
      "",
      table("| Group | Group | Metric |", "| --- | --- | --- |", "| 10 | 11 | 12 |", "| 13 | 14 | 15 |"),
    ].join("\n"));
    expect(surface().querySelectorAll("table")).toHaveLength(2);
    expect(aligned()).toEqual(["Auto", "4", "8"]);
  });

  it("lines the same columns up in the print that becomes the PDF", async () => {
    render(<MarkdownPrintView text={table("| Time |", "| --- |", "| 8.10 |", "| 19.90 |")} activePath="notes.md" numericColumns onDone={() => {}} />);
    await waitFor(() => expect([...document.querySelectorAll(".lx-md-print .lx-md-numeric-cell")].map((cell) => cell.textContent)).toEqual(["Time", "8.10", "19.90"]));
  });

  it("lines them up in the passive view a long read-only document opens in", async () => {
    const long = table("| Time |", "| --- |", "| 8.10 |", "| 19.90 |") + "\n" + Array.from({ length: 130 }, (_, index) => `Run ${index + 1}.`).join("\n\n") + "\n";
    render(<LatticeVisualMarkdownEditor text={long} activePath="large.md" editable={false} numericColumns onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
    await waitFor(() => expect([...document.querySelectorAll(".lx-md-passive .lx-md-numeric-cell")].map((cell) => cell.textContent)).toEqual(["Time", "8.10", "19.90"]));
  });

  it("is off unless the host asks for it", () => {
    renderEditor(table("| N |", "| --- |", "| 1 |", "| 2 |"), false);
    expect(aligned()).toEqual([]);
  });

  it("holds the column while a number is half typed, then reads it again once the caret leaves", () => {
    renderEditor("Intro\n\n" + table("| Time |", "| --- |", "| 8.10 |", "| 19.90 |"));
    const { editor } = surface();
    const end = inCell(editor, "19.90") + "19.90".length;
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, end)));
      editor.view.dispatch(editor.state.tr.delete(end - 3, end));
    });
    expect(aligned()).toEqual(["Time", "8.10", "19"]);
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 1)));
    });
    expect(aligned()).toEqual([]);
  });

  it("writes nothing of the alignment into the file", async () => {
    const source = table("| Time |", "| --- |", "| 8.10 |", "| 19.90 |");
    const onChange = renderEditor("Intro\n\n" + source);
    const { editor } = surface();
    expect(aligned()).toEqual(["Time", "8.10", "19.90"]);
    act(() => {
      editor.commands.insertContentAt(1, "An ");
    });
    await waitFor(() => expect(onChange.mock.lastCall?.[0]).toBe("An Intro\n\n" + source), { timeout: 3000 });
  });
});
