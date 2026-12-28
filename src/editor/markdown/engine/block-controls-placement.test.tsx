/**
 * Where the block controls sit and which block the gutter targets (spec
 * R-CHR-5): centred on a rule's line, a short display formula's box and a
 * table's first row, and the nearer block from the margin between two.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { NodeSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const setRect = (element: Element, rect: DOMRect) => vi.spyOn(element, "getBoundingClientRect").mockReturnValue(rect);
const pressGrip = (grip: HTMLElement) => {
  fireEvent.pointerDown(grip, { button: 0, clientY: 0 });
  fireEvent.pointerUp(window, { clientY: 0 });
};

function renderEditor(text: string, listFolds?: VisualMarkdownEditorProps["listFolds"]) {
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} listFolds={listFolds} />);
  return { get editor() { return surface().editor; } };
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("block controls placement (R-CHR-5)", () => {
  it("centres the controls on a rule's line and reaches the rule from the margin below it", async () => {
    const { editor } = renderEditor("Above\n\n---\n\nBelow");
    const blocks = [...surface().children];
    setRect(blocks[0]!, new DOMRect(100, 100, 400, 28));
    setRect(blocks[1]!, new DOMRect(100, 160, 400, 1));
    setRect(blocks[2]!, new DOMRect(100, 195, 400, 28));
    // In the rule's lower margin: nearer the rule than the paragraph below,
    // where "the block just above" used to leave it reachable from nowhere.
    fireEvent.mouseMove(surface(), { clientX: 150, clientY: 175 });
    const grip = await screen.findByRole("button", { name: "Select block" });
    // The 24px controls straddle the 1px line, not hang below it.
    expect(grip.parentElement!.style.top).toBe("148.5px");
    pressGrip(grip);
    expect((editor.state.selection as NodeSelection).node?.type.name).toBe("horizontalRule");
  });

  it("centres the controls on a table's first row and a line of display math", async () => {
    renderEditor("| A | B |\n| - | - |\n| 1 | 2 |\n\n$$\nE = mc^2\n$$");
    const [table, math] = [...surface().children] as HTMLElement[];
    setRect(table!, new DOMRect(100, 100, 400, 80));
    setRect(table!.querySelector("tr")!, new DOMRect(100, 100, 400, 40));
    setRect(math!, new DOMRect(100, 200, 400, 36));
    fireEvent.mouseMove(table!, { clientX: 150, clientY: 160 });
    const controls = (await screen.findByRole("button", { name: "Select block" })).parentElement!;
    expect(controls.style.top).toBe("108px");
    fireEvent.mouseMove(math!, { clientX: 150, clientY: 210 });
    await waitFor(() => expect(screen.getByRole("button", { name: "Select block" }).parentElement!.style.top).toBe("206px"));
  });

  // The captain's "一些标题文字好像和左边+和拖动按钮没有横向对齐, 要低一点, 比如三级标题, 四级等等".
  it.each([
    // heading, first line's height in px, then the controls' top worked out by hand: the first line's middle (box top 100 + half the
    // line) less half the controls' 24px, so their middle is the line's middle.
    ["# One", 36, 100 + 18 - 12],
    ["### Three", 24.6, 100 + 12.3 - 12],
    ["#### Four", 20.8, 100 + 10.4 - 12],
    ["Body text", 28, 100 + 14 - 12],
    ["> Quote", 28, 100 + 14 - 12],
  ])("centres the controls on the first line of %s", async (markdown, lineHeight, top) => {
    renderEditor(markdown);
    const block = surface().children[0] as HTMLElement;
    setRect(block, new DOMRect(100, 100, 400, lineHeight * 2));
    const computed = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
      const style = computed(element, pseudo);
      if (element === block) Object.assign(style, { lineHeight: `${lineHeight}px` });
      return style;
    });
    fireEvent.mouseMove(block, { clientX: 150, clientY: 105 });
    const grip = await screen.findByRole("button", { name: "Select block" });
    expect(parseFloat(grip.parentElement!.style.top)).toBeCloseTo(top, 5);
    expect(parseFloat(grip.parentElement!.style.top) + 12).toBeCloseTo(100 + lineHeight / 2, 5);
  });

  // The captain's "我觉得 hover 到下面这个列表上时，左边应该也得有吧": every row has its own plus and grip, in one column
  // (the captain's choice "固定在左边一列：只上下移动"), and the first row's drag the whole list (their "拖整个列表").
  describe("a list under the pointer", () => {
    const folds = { folds: [], onChange: vi.fn(), onZoom: vi.fn() };
    /** Rows 28px tall with 4px between: a at 100, a1 at 128 under it, b at 160, c at 192. */
    const place = (text = "- a\n  - a1\n- b\n- c") => {
      renderEditor(text, folds);
      const list = surface().querySelector("ul")!;
      const [a, a1, b, c] = [...list.querySelectorAll("li")] as HTMLElement[];
      const rows: [HTMLElement, number, number][] = [[a!, 123, 100], [a1!, 160, 128], [b!, 123, 160], [c!, 123, 192]];
      setRect(list, new DOMRect(100, 100, 400, 120));
      for (const [item, x, y] of rows) {
        setRect(item, new DOMRect(x, y, 500 - x, item === a ? 56 : 28));
        setRect(item.querySelector("p")!, new DOMRect(x, y, 500 - x, 28));
      }
      setRect(a!.querySelector("ul")!, new DOMRect(160, 128, 340, 28));
    };
    const controlsAt = async (y: number, name: string) => {
      fireEvent.mouseMove(surface(), { clientX: 60, clientY: y });
      return waitFor(() => {
        const controls = screen.getByRole("button", { name }).parentElement!;
        expect(screen.getAllByRole("button", { name: "Add block below" })).toHaveLength(1);
        return controls;
      });
    };

    it.each([
      ["a later row", 205, "Select list item", 192],
      ["a nested row", 140, "Select list item", 128],
      ["the first row", 110, "Select bulleted list", 100],
    ])("shows one plus and grip on %s, with its focus icon", async (_name, y, grip, rowTop) => {
      place();
      const controls = await controlsAt(y, grip);
      expect(controls.style.top).toBe(`${rowTop}px`);
      expect(screen.getByRole("button", { name: "Focus on this item" }).style.top).toBe(`${rowTop}px`);
    });

    it("keeps every row's controls in one column, left of the first row's focus icon", async () => {
      place();
      const first = await controlsAt(110, "Select bulleted list");
      const column = [first.style.left, first.dataset.clear];
      for (const y of [140, 175, 205]) {
        const controls = await controlsAt(y, "Select list item");
        expect([controls.style.left, controls.dataset.clear]).toEqual(column);
      }
      expect(column[1]).toBe("bullet");
    });

    // The captain's "鼠标往下滑时，聚焦按钮一会儿出现、一会儿消失": the margin between two children sits inside their parent's box.
    it("gives the margin between two nested items to the nearer of them, not to their parent", async () => {
      renderEditor("- a\n  - a1\n  - a2\n- b", folds);
      const list = surface().querySelector("ul")!;
      const [a, a1, a2, b] = [...list.querySelectorAll("li")] as HTMLElement[];
      setRect(list, new DOMRect(100, 100, 400, 120));
      setRect(a!, new DOMRect(123, 100, 377, 88));
      setRect(a!.querySelector("p")!, new DOMRect(123, 100, 377, 28));
      setRect(a!.querySelector("ul")!, new DOMRect(160, 128, 340, 60));
      for (const [item, y] of [[a1!, 128], [a2!, 160]] as const) {
        setRect(item, new DOMRect(160, y, 340, 28));
        setRect(item.querySelector("p")!, new DOMRect(160, y, 340, 28));
      }
      setRect(b!, new DOMRect(123, 192, 377, 28));
      // 157 is in the 4px between a1 (128 to 156) and a2 (160 to 188), 1px from a1.
      expect((await controlsAt(157, "Select list item")).style.top).toBe("128px");
      expect((await controlsAt(110, "Select bulleted list")).style.top).toBe("100px");
    });

    // LATT-967's brief: "清单现在画两个拖动条，去掉一个".
    it("shows one grip on a task row", async () => {
      renderEditor("- [ ] one\n- [ ] two", folds);
      const list = surface().querySelector("ul")!;
      const [one, two] = [...list.querySelectorAll("li")] as HTMLElement[];
      setRect(list, new DOMRect(100, 100, 400, 60));
      setRect(one!, new DOMRect(120, 100, 380, 28));
      setRect(two!, new DOMRect(120, 132, 380, 28));
      expect((await controlsAt(140, "Select list item")).style.top).toBe("132px");
      expect(screen.queryByRole("button", { name: "Select task list" })).toBeNull();
    });
  });

  // The captain's goal: "列表项、引用、提示框、折叠块里的任意一块 … 左边都出现加号和拖动条".
  it("gives a later block inside a quote its own controls, and the quote's first row the quote's", async () => {
    const { editor } = renderEditor("> one\n>\n> two");
    const quote = surface().querySelector("blockquote")!;
    const [one, two] = [...quote.children] as HTMLElement[];
    setRect(quote, new DOMRect(100, 100, 400, 68));
    setRect(one!, new DOMRect(116, 100, 384, 28));
    setRect(two!, new DOMRect(116, 140, 384, 28));
    fireEvent.mouseMove(quote, { clientX: 60, clientY: 150 });
    const later = await screen.findByRole("button", { name: "Select block" });
    expect(later.parentElement!.style.top).toBe("140px");
    pressGrip(later);
    expect((editor.state.selection as NodeSelection).node.textContent).toBe("two");
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    fireEvent.mouseMove(quote, { clientX: 60, clientY: 110 });
    await waitFor(() => expect(screen.getByRole("button", { name: "Select block" }).parentElement!.style.top).toBe("100px"));
    pressGrip(screen.getByRole("button", { name: "Select block" }));
    expect((editor.state.selection as NodeSelection).node.type.name).toBe("blockquote");
  });
});

// A bug: with the pointer resting on the page, typing redraws the blocks under it, the browser sends
// mouseover where the pointer already is, and the controls came back after every keystroke.
describe("block controls while typing with the pointer at rest", () => {
  it("stay away until the pointer reaches another place, an HTML block's page included", async () => {
    const { editor } = renderEditor('Notes on the demo\n\n<iframe src="https://example.com/demo" width="600" height="300"></iframe>');
    const [paragraph, html] = [...surface().children] as HTMLElement[];
    setRect(paragraph!, new DOMRect(100, 100, 600, 28));
    setRect(html!, new DOMRect(100, 200, 600, 300));
    fireEvent.mouseMove(paragraph!, { clientX: 150, clientY: 110 });
    await screen.findByRole("button", { name: "Select block" });

    act(() => editor.view.dispatch(editor.state.tr.insertText("s", 1)));
    fireEvent.mouseOver(surface().children[0]!, { clientX: 150, clientY: 110 });
    expect(screen.queryByRole("button", { name: "Select block" })).toBeNull();

    // The page's own moves never reach the document: entering it is all the editor hears.
    fireEvent.mouseOver(html!.querySelector("iframe")!, { clientX: 150, clientY: 260 });
    expect((await screen.findByRole("button", { name: "Select block" })).parentElement!.style.top).toBe("200px");

    // Scrolling can bring the page under a pointer that stays where it is.
    act(() => editor.view.dispatch(editor.state.tr.insertText("s", 1)));
    fireEvent.mouseOver(html!.querySelector("iframe")!, { clientX: 150, clientY: 260 });
    expect((await screen.findByRole("button", { name: "Select block" })).parentElement!.style.top).toBe("200px");
  });
});
