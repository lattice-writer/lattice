/**
 * LaTeX Visual mode's selection toolbar: the source editor's buttons over a
 * selection in the drawn page, only Annotate where the formats cannot wrap.
 */
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { visualView } from "../editor/latex/visual/visual-test-editor";
import { useVisualSelectionToolbar, type VisualSelectionHost } from "./visual-selection-toolbar";

const doc = "The method introduces a measure.\n\nA second paragraph.\nInline $x + y$ math.\nA \\textbf{bold} word here.\n";
const span = (words: string): [number, number] => [doc.indexOf(words), doc.indexOf(words) + words.length];

afterEach(cleanup);

/** A Visual editor in the pane the toolbar is placed in, with the toolbar following it. */
async function mounted(host: Partial<VisualSelectionHost> = {}) {
  let follow: ReturnType<typeof useVisualSelectionToolbar>["onUpdate"] = () => {};
  const view = await visualView(doc, 0, undefined, EditorView.updateListener.of((update) => act(() => follow(update))));
  const pane = document.body.appendChild(document.createElement("div"));
  pane.className = "source-editor";
  pane.append(view.dom);
  pane.getBoundingClientRect = () => new DOMRect(0, 0, 800, 600);
  view.scrollDOM.getBoundingClientRect = () => new DOMRect(0, 0, 800, 600);
  view.coordsAtPos = () => ({ left: 100, right: 140, top: 200, bottom: 220 });
  const full: VisualSelectionHost = { highlight: async () => null, annotate: async () => true, markDraft: () => {}, onAnnotateRequest: () => () => {}, ...host };
  function Bar({ editor }: { editor: EditorView }) {
    const bar = useVisualSelectionToolbar(editor, "main.tex", full);
    follow = bar.onUpdate;
    return bar.elements;
  }
  render(<Bar editor={view} />);
  const select = (from: number, to: number) => act(() => {
    view.focus();
    view.dispatch({ selection: { anchor: from, head: to } });
  });
  return { view, select };
}

const names = () => screen.queryAllByRole("button").map((button) => button.getAttribute("aria-label")).filter(Boolean);
const button = (name: string) => screen.getByRole("button", { name });

describe("Visual mode's selection toolbar", () => {
  it("offers the source toolbar's buttons in its order, without the agent's", async () => {
    const { select } = await mounted();
    await select(...span("introduces"));
    expect(names().slice(0, 8)).toEqual([
      "Bold", "Italic", "Underline", "Strikethrough", "Quote", "Annotate", "Link", "Heading level",
    ]);
    expect(button("Highlight color")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Polish" })).toBeNull();
    expect(button("Bold").getAttribute("aria-pressed")).toBe("false");
  });

  it("wraps the selection in \\textbf from Bold, and shows Bold pressed", async () => {
    const { view, select } = await mounted();
    await select(...span("introduces"));
    act(() => { fireEvent.click(button("Bold")); });
    expect(view.state.doc.toString()).toContain("\\textbf{introduces}");
    const { from, to } = view.state.selection.main;
    await select(from, to);
    expect(button("Bold").getAttribute("aria-pressed")).toBe("true");
  });

  it.each([
    ["crosses a block", doc.indexOf("measure"), doc.indexOf("second")],
    ["covers drawn math", ...span("$x + y$")],
    ["runs from inside a format past its hidden closing brace", doc.indexOf("bold}"), doc.indexOf(" word") + " word".length],
  ])("offers only Annotate for a selection that %s", async (_, from, to) => {
    const { select } = await mounted();
    await select(from as number, to as number);
    expect(names()).toEqual(["Annotate"]);
  });

  it("stands aside for a caret", async () => {
    const { select } = await mounted();
    await select(4, 4);
    expect(screen.queryByRole("toolbar")).toBeNull();
  });

  it("sends the note written on the selection to the app, marked while it is written", async () => {
    const annotate = vi.fn(async () => true);
    const markDraft = vi.fn();
    const { select } = await mounted({ annotate, markDraft });
    await select(...span("introduces"));
    act(() => { fireEvent.click(button("Annotate")); });
    expect(markDraft).toHaveBeenLastCalledWith(expect.anything(), expect.objectContaining({ quote: "introduces" }));
    const field = within(screen.getByRole("dialog", { name: "Annotate" })).getByRole("textbox");
    fireEvent.change(field, { target: { value: "Which measure?" } });
    await act(async () => { fireEvent.keyDown(field, { key: "Enter", metaKey: true }); });
    const [from, to] = span("introduces");
    expect(annotate).toHaveBeenCalledWith(expect.objectContaining({ from, to, quote: "introduces", body: "Which measure?", revise: false }));
    expect(markDraft).toHaveBeenLastCalledWith(expect.anything(), null);
  });

  it("opens the note form on the selection at the app's Annotate selection, after the toolbar has gone", async () => {
    let ask = () => {};
    const { view, select } = await mounted({ onAnnotateRequest: (open) => { ask = open; return () => {}; } });
    act(() => { ask(); });
    expect(screen.queryByRole("dialog")).toBeNull();

    await select(...span("introduces"));
    // The command menu takes the keyboard from the page.
    act(() => { view.contentDOM.blur(); window.dispatchEvent(new Event("blur")); });
    expect(screen.queryByRole("toolbar")).toBeNull();
    act(() => { ask(); });
    expect(within(screen.getByRole("dialog", { name: "Annotate" })).getByText("introduces")).toBeTruthy();
  });

  it("makes the app's highlight edit in the page", async () => {
    const at = doc.indexOf("introduces");
    const highlight = vi.fn(async () => ({
      changes: [{ from: at, to: at, insert: "\\colorbox[HTML]{FFF1A6}{" }, { from: at + 10, to: at + 10, insert: "}" }],
      anchor: at + 24, head: at + 34,
    }));
    const { view, select } = await mounted({ highlight });
    await select(...span("introduces"));
    await act(async () => { fireEvent.click(document.querySelector<HTMLElement>(".hl-pen")!); });
    expect(highlight).toHaveBeenCalledWith(at, at + 10, "#FFF1A6");
    expect(view.state.doc.toString()).toContain("\\colorbox[HTML]{FFF1A6}{introduces}");
  });

  it("waits for a pointer drag to end", async () => {
    const { view, select } = await mounted();
    fireEvent.pointerDown(view.contentDOM, { button: 0 });
    await select(...span("introduces"));
    expect(screen.queryByRole("toolbar")).toBeNull();
    act(() => { fireEvent.pointerUp(window, { button: 0 }); });
    expect(button("Bold")).toBeTruthy();
  });

  it("comes back after a press that ends in a cancel", async () => {
    const { view, select } = await mounted();
    fireEvent.pointerDown(view.contentDOM, { button: 0 });
    act(() => { fireEvent.pointerCancel(window); });
    await select(...span("introduces"));
    expect(button("Bold")).toBeTruthy();
  });

  it("goes when the editor loses focus", async () => {
    const { view, select } = await mounted();
    await select(...span("introduces"));
    act(() => {
      view.contentDOM.blur();
      view.dispatch({ selection: { anchor: 4, head: 10 } });
    });
    expect(screen.queryByRole("toolbar")).toBeNull();
  });
});
