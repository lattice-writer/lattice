/**
 * Block HTML in the visual editor (R-BLK-16): drawn from the sanitized markup,
 * its source shown while the caret is in it, and the file left byte for byte.
 * A block holding a script runs in the sandboxed frame an .html file previews
 * in instead (LATT-574, item 6). A block that is one iframe resizes from its
 * edges, its new size goes into the source, and one undo takes the resize back,
 * as asked for embedded pages. A project page is fitted to its content and can
 * be placed left, center or right (LATT-1069). As asked since, a side edge
 * scales the whole page, height included, larger or smaller up to the line, and
 * a page nobody has resized follows the note's text size.
 *
 * Clean implementation for Lattice; spec: docs/visual-editor-spec.md.
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VisualMarkdownEditorProps } from "../../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "../lattice-visual-editor";

type Props = VisualMarkdownEditorProps;

const FIGURE = `Fig. 1

<div>

<svg xmlns="http://www.w3.org/2000/svg" width="790" height="312" viewBox="0 0 790 312" onload="steal()">
  <rect x="20" y="40" width="180" height="80" fill="#eef4ff" stroke="#3b6fd8"/>
  <text x="110" y="85">Encoder</text>
</svg>

</div>

After.
`;

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };
const shadow = () => document.querySelector<HTMLElement>("[data-lattice-html-preview]")?.shadowRoot ?? null;
const block = () => screen.getByRole("group", { name: "HTML" });

function renderEditor(text: string, props: Partial<Props> = {}) {
  const onChange = vi.fn<Props["onChangeMarkdown"]>(() => true);
  render(<LatticeVisualMarkdownEditor text={text} activePath="notes.md" onChangeMarkdown={onChange} onUndo={() => true} onRedo={() => true} {...props} />);
  return { onChange };
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

describe("HTML block preview", () => {
  it("draws the SVG figure with its source hidden, and without its event handler", async () => {
    const { onChange } = renderEditor(FIGURE);
    await waitFor(() => expect(shadow()?.querySelector("svg rect")).not.toBeNull());
    const svg = shadow()!.querySelector("svg")!;
    expect(svg.getAttribute("viewBox")).toBe("0 0 790 312");
    expect(svg.hasAttribute("onload")).toBe(false);
    expect(shadow()!.querySelector("text")!.textContent).toBe("Encoder");
    expect(block()).toHaveAttribute("data-preview", "true");
    expect(block().querySelector("pre.lx-md-raw-source")).toHaveAttribute("hidden");
    // The source stays the document's text, so nothing was rewritten.
    expect(block().querySelector("pre.lx-md-raw-source")!.textContent).toContain('onload="steal()"');
    expect(onChange).not.toHaveBeenCalled();
  });

  it("shows the source while the caret is in it and the drawing once it leaves", async () => {
    const { onChange } = renderEditor(FIGURE);
    await waitFor(() => expect(shadow()?.querySelector("svg")).not.toBeNull());
    fireEvent.mouseDown(document.querySelector(".lx-md-html-preview")!, { button: 0 });
    await waitFor(() => expect(block()).toHaveAttribute("data-preview", "false"));
    expect(block().querySelector("pre.lx-md-raw-source")).not.toHaveAttribute("hidden");
    const { editor } = surface();
    expect(editor.state.selection.$from.parent.type.name).toBe("latticeRawBlock");

    act(() => {
      editor.view.dispatch(editor.state.tr.insertText("<!-- edited -->\n", editor.state.selection.from));
    });
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(String(onChange.mock.lastCall?.[0])).toBe(FIGURE.replace("\n<div>", "\n<!-- edited -->\n<div>"));

    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 2)));
    });
    await waitFor(() => expect(block()).toHaveAttribute("data-preview", "true"));
    expect(shadow()?.querySelector("svg rect")).not.toBeNull();
  });

  it("switches with Edit HTML and Show preview", async () => {
    renderEditor(FIGURE);
    fireEvent.click(await screen.findByRole("button", { name: "Edit HTML" }));
    await waitFor(() => expect(block()).toHaveAttribute("data-preview", "false"));
    fireEvent.click(screen.getByRole("button", { name: "Show preview" }));
    await waitFor(() => expect(block()).toHaveAttribute("data-preview", "true"));
  });

  it("toggles the source in a read-only view", async () => {
    renderEditor(FIGURE, { editable: false });
    await waitFor(() => expect(shadow()?.querySelector("svg")).not.toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "Edit HTML" }));
    await waitFor(() => expect(block()).toHaveAttribute("data-preview", "false"));
  });

  it("runs a block holding a script in the sandboxed frame, not in the drawing", async () => {
    renderEditor("<div><script>steal()</script></div>\n");
    expect(await screen.findByTitle("HTML preview")).toHaveAttribute("sandbox", "allow-scripts");
    expect(shadow()).toBeNull();
  });

  // LATT-946: the native app's loader answers with an asset URL, not the page itself.
  const PAGE_IN_LIST = `- A figure

    <iframe src="figures/cka-null.html" width="100%" height="380" style="border:0"></iframe>
`;
  const assetUrl = "lattice://island/asset/figures/cka-null.html?v=1798457215205";
  const framed = async () => new DOMParser().parseFromString((await screen.findByTitle("HTML preview")).getAttribute("srcdoc")!, "text/html");

  it("runs a project page the loader names by URL, inside the same sandbox", async () => {
    const page = "<!doctype html><p>零假设</p><script>draw()</script>";
    const fetch = vi.fn(async (url: string) => new Response(url === assetUrl ? page : "", { status: url === assetUrl ? 200 : 404 }));
    vi.stubGlobal("fetch", fetch);
    renderEditor(PAGE_IN_LIST, { onLoadAsset: async () => assetUrl });
    await waitFor(async () => expect((await framed()).querySelector("p")?.textContent).toBe("零假设"));
    // The page is the frame's own document, not a second frame inside it, so it can be measured.
    expect((await framed()).querySelector("iframe")).toBeNull();
    expect(screen.getByTitle("HTML preview")).toHaveAttribute("sandbox", "allow-scripts");
  });

  it.each([
    ["is missing", async () => null],
    ["cannot be fetched", async () => assetUrl],
  ])("says which project page it could not read when the file %s", async (_name, onLoadAsset) => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 404 })));
    renderEditor(PAGE_IN_LIST, { onLoadAsset });
    await waitFor(async () => expect((await framed()).body.textContent).toContain("Could not read figures/cka-null.html"));
    expect((await framed()).querySelector("iframe")).toBeNull();
  });

  it("says when the markup has nothing to show", async () => {
    renderEditor("<div><span></span></div>\n");
    await waitFor(() => expect(document.querySelector(".lx-md-html-preview")).toHaveAttribute("data-blank"));
    expect(document.querySelector(".lx-md-html-preview")).toHaveAttribute("data-empty-label", "Nothing to show");
  });

  it("says when a drawing is too complex to preview instead of drawing it", async () => {
    const chain = Array.from({ length: 6 }, (_, level) => `<g id="l${level + 1}">${`<use href="#l${level}"/>`.repeat(10)}</g>`).join("");
    renderEditor(`<svg width="9" height="9"><defs><g id="l0"><rect width="1" height="1"/></g>${chain}</defs><use href="#l6"/></svg>\n`);
    await waitFor(() => expect(document.querySelector(".lx-md-html-preview")).toHaveAttribute("data-blank"));
    expect(document.querySelector(".lx-md-html-preview")).toHaveAttribute("data-empty-label", "Too complex to preview");
    expect(shadow()?.querySelector("svg")).toBeNull();
  });
});

describe("resizing an embedded page", () => {
  const PAGE = `Results

<iframe src="figures/cka-null.html" width="500" height="380" style="border:0"></iframe>

After.
`;
  const frame = () => screen.getByTitle("HTML preview");
  const box = () => document.querySelector<HTMLElement>(".lx-md-iframe")!;
  const bars = () => [...document.querySelectorAll<HTMLElement>(".lx-md-iframe .lx-md-resize-handle")].map((bar) => bar.dataset.side);

  /** Drag a bar of the page, laid out as `drawn` in a line `line` wide, by `dx` and `dy`. */
  function drag(side: "left" | "right" | "bottom", dx: number, dy: number, { drawn = [500, 380], line = 500 } = {}) {
    vi.spyOn(box(), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, drawn[0], drawn[1]));
    vi.spyOn(box().parentElement!, "clientWidth", "get").mockReturnValue(line);
    fireEvent.pointerDown(box().querySelector(`[data-side="${side}"]`)!, { pointerId: 1, button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { pointerId: 1, clientX: 100 + dx, clientY: 100 + dy });
    fireEvent.pointerUp(window, { pointerId: 1, clientX: 100 + dx, clientY: 100 + dy });
  }

  it.each([
    // Centered, so 50 px at one edge is 100 px of width. The page stays laid out 500 px wide, its height in its own pixels.
    ["the right edge", "right", -50, 30, 'width="400" height="380" style="border:0" data-page-width="500"'],
    ["the left edge", "left", 50, 0, 'width="400" height="380" style="border:0" data-page-width="500"'],
    ["the bottom edge", "bottom", 40, -80, 'width="500" height="300" style="border:0"'],
  ] as const)("writes the new size into the source from %s", async (_name, side, dx, dy, tag) => {
    const { onChange } = renderEditor(PAGE);
    await screen.findByTitle("HTML preview");
    expect(bars()).toEqual(["left", "right", "bottom"]);
    const page = frame().getAttribute("srcdoc");
    drag(side, dx, dy);
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.calls.map(([text]) => text)).toEqual([PAGE.replace('width="500" height="380" style="border:0"', tag)]);
    // The page in the frame goes on running: it is not loaded again at its new size.
    expect(frame().getAttribute("srcdoc")).toBe(page);
  });

  it("writes a page dragged to the whole line as 100%, in a list item too", async () => {
    const text = `- A figure

    <iframe src="figures/cka-null.html" width=300 style="border:0; height: 200px"></iframe>
`;
    const { onChange } = renderEditor(text);
    await screen.findByTitle("HTML preview");
    drag("right", 400, 0, { drawn: [300, 200], line: 450 });
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.lastCall?.[0]).toBe(text.replace("width=300", 'width="100%"').replace("></iframe>", ' data-page-width="300"></iframe>'));
  });

  it.each([
    ["in a file that starts with text", PAGE],
    // The caret of a file just opened rests in its first block, here the page's own source.
    ["in a file that starts with the page", PAGE.replace("Results\n\n", "")],
  ])("goes back with one undo straight after the drag, still drawn, %s", async (_name, text) => {
    const onUndo = vi.fn(() => true);
    const props = { activePath: "notes.md", onChangeMarkdown: vi.fn<Props["onChangeMarkdown"]>(() => true), onUndo, onRedo: () => true };
    const view = render(<LatticeVisualMarkdownEditor text={text} {...props} />);
    await screen.findByTitle("HTML preview");
    expect(surface()).not.toHaveFocus();
    drag("right", -50, 0);
    await waitFor(() => expect(props.onChangeMarkdown).toHaveBeenCalledTimes(1));
    view.rerender(<LatticeVisualMarkdownEditor text={props.onChangeMarkdown.mock.lastCall![0]} {...props} />);
    await waitFor(() => expect(box().style.width).toBe("400px"));
    // Drawn whole at 400/500 of its size: the box follows, and the page in it is still 500 px wide.
    expect([frame().parentElement!.style.height, frame().style.width, frame().style.transform]).toEqual(["304px", "500px", "scale(0.8)"]);

    fireEvent.keyDown(document.activeElement!, { key: "z", ctrlKey: true });
    expect(onUndo).toHaveBeenCalledTimes(1);
    view.rerender(<LatticeVisualMarkdownEditor text={text} {...props} />);
    await waitFor(() => expect(box()?.style.width).toBe("500px"));
    expect(block()).toHaveAttribute("data-preview", "true");
  });

  // An embedded page leaves no blank under it, a page that is gone included.
  it("gives the line saying the page could not be read its own room, not the resized page's", async () => {
    renderEditor(PAGE.replace('width="500"', 'width="400" data-page-width="500"'), { onLoadAsset: async () => null });
    await waitFor(() => expect(frame()).toHaveAttribute("data-unreadable"));
    expect([frame().parentElement!.style.height, frame().style.height, frame().style.transform]).toEqual(["", "97px", ""]);
  });

  it("stays drawn and selected when an undo changes its size", async () => {
    const props = { activePath: "notes.md", onChangeMarkdown: () => true, onUndo: () => true, onRedo: () => true };
    const view = render(<LatticeVisualMarkdownEditor text={PAGE.replace("500", "400")} {...props} />);
    await screen.findByTitle("HTML preview");
    const { editor } = surface();
    act(() => {
      editor.view.focus();
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, editor.state.doc.child(0).nodeSize)));
    });
    view.rerender(<LatticeVisualMarkdownEditor text={PAGE} {...props} />);
    await waitFor(() => expect(box()?.style.width).toBe("500px"));
    expect((editor.state.selection as NodeSelection).node.textContent).toContain('width="500"');
    expect(block()).toHaveAttribute("data-preview", "true");
  });

  it.each([1, 2])("stays the selected block when page %i is restored above it", async (restored) => {
    const pages = [1, 2, 3].map((page) => `<iframe src="figures/page-${page}.html" width="500" height="380"></iframe>\n`);
    const props = { activePath: "notes.md", onChangeMarkdown: () => true, onUndo: () => true, onRedo: () => true };
    const before = pages.filter((_, index) => index + 1 !== restored).join("\n");
    const view = render(<LatticeVisualMarkdownEditor text={before} {...props} />);
    await screen.findAllByTitle("HTML preview");
    const { editor } = surface();
    act(() => {
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, editor.state.doc.child(0).nodeSize)));
    });
    view.rerender(<LatticeVisualMarkdownEditor text={pages.join("\n")} {...props} />);
    await waitFor(() => expect(editor.state.doc.childCount).toBe(3));
    expect((editor.state.selection as NodeSelection).node.textContent).toContain("page-3.html");
  });

  it.each([
    ["in a read-only view", PAGE, { editable: false }],
    ["beside other markup", '<iframe src="figures/cka-null.html"></iframe><p>Caption</p>\n', {}],
    ["inside a box of its own", '<div align="center"><iframe src="figures/cka-null.html"></iframe></div>\n', {}],
    ["whose style limits its size", '<iframe src="figures/cka-null.html" style="width:100%; max-width:640px"></iframe>\n', {}],
  ])("offers no bars on a page %s", async (_name, text, props) => {
    renderEditor(text, props);
    await screen.findByTitle("HTML preview");
    expect(document.querySelector(".lx-md-resize-handle")).toBeNull();
  });
});

describe("a project page fitted to its content", () => {
  // The written box is wider and shorter than the chart, the case of the report.
  const NOTE = `Results

<iframe src="figures/cka-null.html" width="712" height="380" style="border:0"></iframe>

After.
`;
  const PAGE = `data:text/html;base64,${btoa('<!doctype html><svg width="560" height="420"></svg>')}`;
  const box = () => document.querySelector<HTMLElement>(".lx-md-fit-box")!;
  const frame = () => screen.getByTitle<HTMLIFrameElement>("HTML preview");
  const sheet = document.createElement("style");

  /** The note's text at `size` px, as Settings sets it in an open note: the style first, then a resize of the window. */
  function setTextSize(size: number) {
    sheet.textContent = `.lx-md-surface { font-size: ${size}px }`;
    act(() => { window.dispatchEvent(new Event("resize")); });
  }

  /** Drag a side bar of the box, drawn as `drawn` in the 800 px line, outward by `dx` at that side. */
  function dragSide(side: "left" | "right" | "bottom", dx: number, dy: number, drawn: [number, number]) {
    vi.spyOn(box(), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, ...drawn));
    fireEvent.pointerDown(box().querySelector(`[data-side="${side}"]`)!, { pointerId: 1, button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { pointerId: 1, clientX: 100 + dx, clientY: 100 + dy });
    fireEvent.pointerUp(window, { pointerId: 1, clientX: 100 + dx, clientY: 100 + dy });
  }

  /** What the frame's script reports for the page above in a frame `measureAt` wide. */
  function report(height: number, more: Partial<Record<string, unknown>> = {}) {
    act(() => {
      window.dispatchEvent(new MessageEvent("message", {
        source: frame().contentWindow,
        data: { type: "lattice:html-embed-fit", ground: "light", natural: 576, measureAt: 712, height, fills: false, more: false, dark: false, ...more },
      }));
    });
  }

  async function open(text = NOTE) {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    const rendered = renderEditor(text, { onLoadAsset: async () => PAGE });
    await screen.findByTitle("HTML preview");
    return rendered;
  }

  beforeEach(() => {
    document.head.append(sheet);
    // The text size of a note nobody has set another for.
    setTextSize(14);
  });
  afterEach(() => {
    sheet.remove();
    vi.restoreAllMocks();
  });

  it("is as wide as the chart and as tall as its content, and opening it writes nothing", async () => {
    const { onChange } = await open();
    report(436);
    expect(box().style.width).toBe("576px");
    expect(frame().style.height).toBe("436px");
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ["Align left", 'style="border:0" align="left"'],
    ["Align right", 'style="border:0" align="right"'],
  ])("writes %s as an image's alignment and nothing else", async (name, written) => {
    const { onChange } = await open();
    report(436);
    fireEvent.click(screen.getByRole("button", { name }));
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.lastCall?.[0]).toBe(NOTE.replace('style="border:0"', written));
  });

  it("offers no alignment to a page that takes the whole line", async () => {
    await open(NOTE.replace('width="712"', 'width="100%"'));
    report(436, { natural: 800, measureAt: 800 });
    expect(box().style.width).toBe("800px");
    expect(screen.queryByRole("button", { name: "Align left" })).toBeNull();
  });

  it("grows whole past its own width when its side is dragged out, and stops at the line", async () => {
    const { onChange } = await open();
    report(436);
    // Centered, so 50 px at one side is 100 px of width.
    dragSide("right", 50, 0, [576, 436]);
    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
    const resized = (width: string) => NOTE.replace('width="712" height="380" style="border:0"', `width="${width}" height="436" style="border:0" data-page-width="576"`);
    expect(onChange.mock.lastCall?.[0]).toBe(resized("676"));
    await waitFor(() => expect(box().style.width).toBe("676px"));
    // 436 px of the page at 676/576 is 511.7 px.
    expect(box().style.height).toBe("512px");
    expect([frame().style.width, frame().style.height, frame().style.transform]).toEqual(["576px", "436px", `scale(${676 / 576})`]);

    dragSide("left", -400, 0, [676, 512]);
    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(2));
    expect(onChange.mock.lastCall?.[0]).toBe(resized("100%"));
    await waitFor(() => expect(box().style.width).toBe("800px"));
    expect(frame().style.transform).toBe(`scale(${800 / 576})`);
  });

  it("stops at 40% of its own width when its side is dragged in", async () => {
    const { onChange } = await open();
    report(436);
    dragSide("right", -400, 0, [576, 436]);
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    // 40% of 576 px is 230.4 px.
    expect(onChange.mock.lastCall?.[0]).toContain('width="230" height="436" style="border:0" data-page-width="576"');
  });

  // The width alone is what an author writes, and what a drag wrote before it wrote both.
  it.each([
    ["as written by its author", NOTE, { natural: 576, measureAt: 712 }, [[14, 576], [18, 741], [28, 800], [10, 411]]],
    ["with a narrower width in the file", NOTE.replace("712", "400"), { natural: 400, measureAt: 400 }, [[14, 400], [18, 514], [28, 800], [10, 286]]],
    ["resized by hand", NOTE.replace('width="712"', 'width="400" data-page-width="576"'), { natural: 576, measureAt: 576 }, [[14, 400], [18, 400], [28, 400], [10, 400]]],
  ] as const)("follows the note's text size only until it is resized, writing nothing: %s", async (_name, text, measured, widths) => {
    const { onChange } = await open(text);
    report(436, measured);
    for (const [size, width] of widths) {
      setTextSize(size);
      expect(box().style.width, `${size} px`).toBe(`${width}px`);
    }
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each([
    ["only a width is written", NOTE],
    ["it was resized", NOTE.replace('width="712"', 'width="400"').replace('style="border:0"', 'style="border:0" data-page-width="576"')],
  ])("goes back to fitting itself on a double-click of a side bar when %s", async (_name, text) => {
    const { onChange } = await open(text);
    report(436);
    fireEvent.doubleClick(box().querySelector('[data-side="right"]')!);
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.lastCall?.[0]).toBe(NOTE.replace('width="712"', 'width="100%"'));
  });

  it("writes the height dragged in the page's own pixels while it is drawn at half its size", async () => {
    const { onChange } = await open(NOTE.replace('width="712"', 'width="356"').replace('style="border:0"', 'style="border:0" data-page-width="712"'));
    report(381, { natural: 712, fills: true });
    expect(box().style.height).toBe("190px");
    dragSide("bottom", 0, 50, [356, 190]);
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.lastCall?.[0]).toContain('width="356" height="480" style="border:0" data-page-width="712"');
  });

  it("scales markup with a script inside the whole line it takes", async () => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    const { onChange } = renderEditor('<div><svg width="560" height="420"></svg><script>draw()</script></div>\n');
    await screen.findByTitle("HTML preview");
    report(436, { measureAt: 800 });
    expect([box().style.width, frame().style.transform]).toEqual(["800px", ""]);
    setTextSize(18);
    // 800 px at 18/14 holds 622 px of the page.
    expect([box().style.width, frame().style.width, frame().style.transform]).toEqual(["800px", "622px", `scale(${800 / 622})`]);
    expect(onChange).not.toHaveBeenCalled();
  });

  it("scales an html code preview the same way, its size in the info string", async () => {
    const text = "```html\n<svg width=\"560\" height=\"420\"></svg>\n```\n";
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(800);
    const { onChange } = renderEditor(text);
    fireEvent.click(await screen.findByRole("button", { name: "Show HTML preview" }));
    await screen.findByTitle("HTML preview");
    report(436, { measureAt: 800 });
    setTextSize(18);
    expect(box().style.width).toBe("741px");
    expect(onChange).not.toHaveBeenCalled();

    dragSide("right", -50, 0, [741, 561]);
    await waitFor(() => expect(onChange).toHaveBeenCalled());
    expect(onChange.mock.lastCall?.[0]).toBe(text.replace("```html", "```html w=641px page=576px"));
    await waitFor(() => expect(frame().style.transform).toBe(`scale(${641 / 576})`));
    fireEvent.doubleClick(box().querySelector('[data-side="right"]')!);
    await waitFor(() => expect(onChange).toHaveBeenCalledTimes(2));
    expect(onChange.mock.lastCall?.[0]).toBe(text);
    await waitFor(() => expect(box().style.width).toBe("741px"));
  });

  it.each([
    ["taller than 1600 px", { height: 2400, more: true }],
    ["as tall as its window", { height: 381, fills: true }],
  ])("keeps the written height and the bottom bar for a page %s", async (_name, { height, ...more }) => {
    await open();
    report(height, more);
    expect(frame().style.height).toBe("380px");
    expect(box().querySelector('[data-side="bottom"]')).not.toBeNull();
    expect(box().hasAttribute("data-more")).toBe(height > 1600);
  });

  it("has no bottom bar while its height follows the content", async () => {
    await open();
    report(436);
    expect(box().querySelector('[data-side="bottom"]')).toBeNull();
  });
});

describe("pressing a control under a leading HTML block", () => {
  // The caret of a file just opened rests in its first block, so a press that focused the editor would open its source.
  const TEXT = `<iframe src="figures/cka-null.html" width="500" height="380"></iframe>

\`\`\`html
<p>Hi</p>
\`\`\`

![Plot](figures/plot.png)

After.
`;

  it.each([
    "Show HTML preview",
    "Copy code",
    "Delete code block",
    "Code block settings",
    "Code block language: HTML. Click to change.",
    "Align left",
    "Image properties",
  ])("leaves the focus where it was for %s", async (name) => {
    renderEditor(TEXT);
    // jsdom focuses nothing on a press; a cancelled mousedown is what keeps a browser from doing so.
    expect(fireEvent.mouseDown(await screen.findByRole("button", { name }), { button: 0 })).toBe(false);
  });

  it("keeps the block drawn when a task is ticked, which focuses the editor", async () => {
    const { onChange } = renderEditor(`${TEXT}\n- [ ] a task\n`);
    await screen.findByTitle("HTML preview");
    const task = screen.getByRole("checkbox");
    fireEvent.mouseDown(task, { button: 0 });
    fireEvent.click(task);
    await waitFor(() => expect(surface()).toHaveFocus());
    await waitFor(() => expect(String(onChange.mock.lastCall?.[0])).toContain("- [x] a task"));
    expect(block()).toHaveAttribute("data-preview", "true");
  });
});
