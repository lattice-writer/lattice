/** Visual mode's selection toolbar: the formats over a selection in the drawn page, and where it stands aside. */
import { describe, expect, it } from "vitest";
import { host, visualView } from "./visual-test-editor";

const toolbar = (container: ParentNode) => container.querySelector<HTMLElement>(".lx-tex-selection-toolbar");
const buttons = (container: ParentNode) => [...container.querySelectorAll<HTMLElement>(".lx-tex-selection-toolbar-button")];

const doc = "The method introduces a measure.\n\nA second paragraph.\nInline $x + y$ math.\nA \\textbf{bold} word here.\n";

/** A Visual editor with the native app's toolbar on, a selection over [from, to). */
async function selected(from: number, to: number) {
  return visualView(doc, from, { ...host(), selectionToolbar: true }, []).then(async (view) => {
    view.focus();
    view.dispatch({ selection: { anchor: from, head: to } });
    await Promise.resolve();
    return view;
  });
}

describe("Visual mode's selection toolbar", () => {
  it("shows the formats over a word, pressed for the formats the selection already has", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from + "introduces".length);
    const bar = toolbar(view.dom.parentElement!);
    expect(bar?.classList.contains("is-shown")).toBe(true);
    expect(buttons(view.dom.parentElement!).map((button) => button.dataset.action)).toEqual([
      "bold", "italic", "underline", "strikethrough", "quote",
    ]);
    expect(buttons(view.dom.parentElement!).every((button) => !button.classList.contains("is-pressed"))).toBe(true);
    expect(buttons(view.dom.parentElement!).every((button) => button.getAttribute("aria-pressed") === "false")).toBe(true);
  });

  it("draws each format as the source toolbar's glyph, named for assistive tech", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from + "introduces".length);
    for (const button of buttons(view.dom.parentElement!)) {
      expect(button.textContent).toBe("");
      expect(button.getAttribute("aria-label")).toBe(button.title);
      const icon = button.querySelector("svg.lx-tex-selection-toolbar-icon");
      expect(icon?.getAttribute("stroke")).toBe("currentColor");
      expect(icon?.querySelectorAll("path").length).toBeGreaterThan(0);
    }
  });

  it("wraps the selection in \\textbf from Bold, and shows Bold pressed", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from + "introduces".length);
    const bold = buttons(view.dom.parentElement!).find((button) => button.dataset.action === "bold")!;
    bold.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    await Promise.resolve();
    expect(view.state.doc.toString()).toContain("\\textbf{introduces}");
    const pressed = buttons(view.dom.parentElement!).find((button) => button.dataset.action === "bold")!;
    expect(pressed.classList.contains("is-pressed")).toBe(true);
  });

  it("stands aside for a selection that crosses a block", async () => {
    const from = doc.indexOf("measure");
    const to = doc.indexOf("second");
    const view = await selected(from, to);
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
  });

  it("stands aside for a selection that covers drawn math", async () => {
    const from = doc.indexOf("$x");
    const view = await selected(from, from + "$x + y$".length);
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
  });

  it("stands aside for a caret", async () => {
    const at = doc.indexOf("method");
    const view = await selected(at, at);
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
  });

  it("stands aside for a selection from inside a format past its hidden closing brace", async () => {
    // The hidden \\textbf{ ends where the selection starts; the hidden } inside it still refuses it.
    const from = doc.indexOf("bold}");
    const view = await selected(from, doc.indexOf(" word") + " word".length);
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
  });

  it("comes back after a press that ends in a cancel", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from);
    view.contentDOM.dispatchEvent(new PointerEvent("pointerdown", { button: 0, bubbles: true }));
    window.dispatchEvent(new PointerEvent("pointercancel"));
    view.dispatch({ selection: { anchor: from, head: from + "introduces".length } });
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).toBe(true);
  });

  it("hides when the editor loses focus", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from + "introduces".length);
    view.contentDOM.blur();
    view.dispatch({ selection: { anchor: from, head: from + 3 } });
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
  });

  it("waits for a pointer drag to end", async () => {
    const from = doc.indexOf("introduces");
    const view = await selected(from, from);
    view.contentDOM.dispatchEvent(new PointerEvent("pointerdown", { button: 0, bubbles: true }));
    view.dispatch({ selection: { anchor: from, head: from + "introduces".length } });
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).not.toBe(true);
    window.dispatchEvent(new PointerEvent("pointerup", { button: 0 }));
    expect(toolbar(view.dom.parentElement!)?.classList.contains("is-shown")).toBe(true);
  });
});
