/**
 * Notes on whole blocks. Asked for: "why can I not select the block of a
 * picture or of HTML to comment on it?" Every block's grip menu offers the
 * note first, and a block drawn as a picture is framed and numbered whole.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Editor } from "@tiptap/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { EditorComment } from "../../comments/editor-comment-data";
import type { VisualMarkdownEditorProps } from "../visual-editor-props";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

// jsdom draws no diagram and pans none.
vi.mock("pele", () => ({ render: vi.fn(() => ({ type: "flowchart", svg: "<svg viewBox=\"0 0 100 100\" />" })) }));
vi.mock("@panzoom/panzoom", () => ({ default: () => ({ pan: vi.fn(), zoomIn: vi.fn(), zoomOut: vi.fn(), reset: vi.fn(), destroy: vi.fn() }) }));

type Props = VisualMarkdownEditorProps;

/** Each block in the file's order, as it is written there. */
const BLOCKS = [
  "![Loss](loss.svg)",
  "![CE](ce.svg)",
  '<img src="loss.svg" width="49%"> <img src="ce.svg" width="49%">',
  "<div>Two runs per point.</div>",
  '<iframe src="page.html" width="100%" height="120"></iframe>',
  "```mermaid\ngraph LR\n  loss --> fit\n```",
  "$$\nL = 1.65\n$$",
];
// The first is in a list's second row: a list's first row takes the whole list.
const TEXT = [`- First.\n\n- ${BLOCKS[0]}`, ...BLOCKS.slice(1), "Words after."].join("\n\n");

const surface = () => screen.getByRole("textbox", { name: "Markdown document editor" }) as HTMLElement & { editor: Editor };

const renderEditor = (given: Partial<Props>) => render(
  <LatticeVisualMarkdownEditor text={TEXT} activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} {...given} />,
);

/** jsdom lays nothing out, and what the pointer is on is found by height: `element` gets a box of its own. */
const layOut = (element: Element, top: number, height: number) =>
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(100, top, 400, height));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("a note on a whole block (R-SRC-5, R-SRC-7)", () => {
  it.each(BLOCKS.map((source, index) => [source, index] as const))("is first in the grip's menu and quotes %j", async (source, index) => {
    const onCreateComment = vi.fn<NonNullable<Props["onCreateComment"]>>((_from, _to, _body, report) => report(null));
    renderEditor({ onCreateComment });
    await waitFor(() => expect(surface().children).toHaveLength(BLOCKS.length + 1));
    const blocks = [...surface().children];
    blocks.forEach((element, at) => layOut(element, 100 * at, 40));
    const rows = blocks[0]!.querySelectorAll("li");
    rows.forEach((row, at) => layOut(row, 20 * at, 20));
    fireEvent.mouseMove(index ? blocks[index]! : rows[1]!, { clientX: 150, clientY: index ? 100 * index + 10 : 30 });
    const grip = await waitFor(() => {
      const element = document.querySelector<HTMLElement>(".lx-md-block-control.is-grip");
      expect(element).not.toBeNull();
      return element!;
    });
    fireEvent.pointerDown(grip, { button: 0, clientY: 0 });
    fireEvent.pointerUp(window, { clientY: 0 });
    const [first] = within(await screen.findByRole("menu")).getAllByRole("menuitem");
    expect(first).toHaveTextContent("Comment");
    fireEvent.click(first!);
    const composer = await screen.findByRole("dialog", { name: "Add comment" });
    fireEvent.change(within(composer).getByRole("textbox", { name: "Comment" }), { target: { value: "Why?" } });
    fireEvent.click(within(composer).getByRole("button", { name: "Add comment" }));
    const [from, to] = onCreateComment.mock.calls[0]!;
    const quote = TEXT.slice(from, to);
    // A fenced block's passage is its code: the fences are not on the page to take.
    expect(quote).toBe(source.startsWith("```") ? "graph LR\n  loss --> fit" : source);
  });

  const noteOn = (quote: string, number: number): EditorComment => ({
    id: `c${number}`, number, path: "notes.md", from: TEXT.indexOf(quote), to: TEXT.indexOf(quote) + quote.length,
    quote, prefix: "", suffix: "", body: "Why?", authorId: "ada", authorName: "Ada", resolved: false, replies: [],
    createdAt: "2026-01-01T00:00:00.000Z", updatedAt: "2026-01-01T00:00:00.000Z",
  });

  it("frames each drawn block with its number in the margin, and leaves text its highlight", async () => {
    const notes = BLOCKS.map((source, index) => noteOn(source.startsWith("```") ? "loss --> fit" : source, index + 1));
    renderEditor({ editorComments: [...notes, noteOn("Words", BLOCKS.length + 1)] });
    // With nothing laid out every block is on one line, where one pin answers for several notes.
    const ids = [...notes.map((note) => note.id), `c${BLOCKS.length + 1}`];
    await waitFor(() => expect([...document.querySelectorAll(".lx-md-margin-pin")]
      .flatMap((pin) => pin.getAttribute("data-lx-comment-pin")!.split(" ")).sort()).toEqual(ids));
    const framed = [...surface().querySelectorAll("[data-lx-comment-block]")];
    expect(framed.map((element) => element.getAttribute("data-lx-comment-block"))).toEqual(notes.map((note) => note.id));
    // Only the number opens a framed block's card; the words keep their mark and their pin's anchor.
    expect([...surface().querySelectorAll("[data-lx-comment]")].map((element) => element.textContent)).toEqual(["Words"]);
    expect(surface().querySelectorAll("[data-lx-comment-pin]")).toHaveLength(1);
  });
});

// LATT-1117: the picture's and the page's own buttons hold Annotate, the note
// names the file, and offers none of the intents, which rework words.
describe("Annotate on a picture's or a page's buttons", () => {
  const annotationComposer = { location: () => "notes.md:1", canRevise: true };

  it.each([
    ['![Loss](figures/loss.svg)', "Picture · loss.svg"],
    ['<iframe src="figures/page.html" width="100%" height="120"></iframe>', "HTML page · page.html"],
  ])("opens the note on %j, called %j", async (source, name) => {
    const onCreateComment = vi.fn<NonNullable<Props["onCreateComment"]>>((_from, _to, _body, report) => report(null));
    const text = `Words before.\n\n${source}\n\nWords after.`;
    renderEditor({ text, onCreateComment, annotationComposer });
    fireEvent.click(await screen.findByRole("button", { name: "Annotate" }));
    const composer = await waitFor(() => {
      const element = document.querySelector<HTMLElement>(".annotation-form");
      expect(element).not.toBeNull();
      return element!;
    });
    expect(composer.querySelector(".annotation-quote-text")).toHaveTextContent(name);
    expect(within(composer).queryByRole("button", { name: "Rewrite" })).toBeNull();
    fireEvent.change(within(composer).getByRole("textbox", { name: "Annotation" }), { target: { value: "Bigger labels." } });
    fireEvent.click(within(composer).getByRole("button", { name: /^Save(?! and)/ }));
    const [from, to] = onCreateComment.mock.calls[0]!;
    expect(text.slice(from, to)).toBe(source);
  });
});

// LATT-1117: one action has one name in the block menu and on the block's buttons.
it("calls a picture's button Comment where the host has no note form", async () => {
  renderEditor({ text: "![Loss](figures/loss.svg)", onCreateComment: vi.fn() });
  expect(await screen.findByRole("button", { name: "Comment" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Annotate" })).toBeNull();
});
