/** The link hover card opens the link it shows, and is placed again once the page preview arrives. */
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { clearLinkPreviews } from "./chrome/link-preview";
import { LatticeVisualMarkdownEditor } from "./lattice-visual-editor";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async (importOriginal) => ({ ...(await importOriginal<typeof import("@tauri-apps/api/core")>()), invoke }));
const openUrl = vi.hoisted(() => vi.fn(async (_url: string) => undefined));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

afterEach(() => {
  cleanup();
  clearLinkPreviews();
  vi.clearAllMocks();
});

describe("the link hover card opens the link it shows", () => {
  it("opens the URL row and the preview in the browser, and places itself again when the preview arrives", async () => {
    vi.useFakeTimers();
    try {
      let arrive!: (answer: unknown) => void;
      invoke.mockReturnValue(new Promise((resolve) => { arrive = resolve; }));
      render(<LatticeVisualMarkdownEditor text="[Paper](https://arxiv.org/abs/2401.00001)" activePath="notes.md" onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
      const link = screen.getByRole("link", { name: "Paper" });
      fireEvent.mouseOver(link);
      await act(() => vi.advanceTimersByTimeAsync(300));
      const card = document.querySelector<HTMLElement>(".lx-md-link-card")!;
      await act(() => vi.advanceTimersByTimeAsync(10));
      card.style.left = "123px";
      arrive({ ok: true, metadata: { domain: "arxiv.org", title: "Sparse coding" } });
      await act(() => vi.advanceTimersByTimeAsync(10));
      expect(card).toHaveTextContent("Sparse coding");
      // The second placement (after the preview) overwrote the marker.
      expect(card.style.left).not.toBe("123px");
      fireEvent.click(within(card).getByRole("button", { name: "Open link" }));
      expect(openUrl).toHaveBeenCalledWith("https://arxiv.org/abs/2401.00001");
      expect(document.querySelector(".lx-md-link-card")).toBeNull();
      fireEvent.mouseOver(link);
      await act(() => vi.advanceTimersByTimeAsync(300));
      fireEvent.click(document.querySelector(".lx-md-link-card-target")!);
      expect(openUrl).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

// Asked for on LATT-961: hovering an `@` citation shows the paper, not its file path.
describe("a citation's hover card shows the library paper", () => {
  it("shows title, authors, venue and year after 150 ms, and the title opens the paper", async () => {
    vi.useFakeTimers();
    try {
      const open = vi.fn();
      const papers = [{
        arxivId: "1706.03762", title: "Attention Is All You Need", authors: "Vaswani, Ashish and Shazeer, Noam",
        venue: "Advances in Neural Information Processing Systems", year: "2017", citationKey: "vaswani2017attention",
        hasFullText: true, hasBlog: false,
      }];
      render(<LatticeVisualMarkdownEditor text="[@vaswani2017attention](../.research/papers/1706.03762/paper.md)" activePath="notes/reading.md" papers={papers} onOpenProjectPath={open} onChangeMarkdown={() => true} onUndo={() => true} onRedo={() => true} />);
      fireEvent.mouseOver(screen.getByRole("link", { name: "@vaswani2017attention" }));
      await act(() => vi.advanceTimersByTimeAsync(150));
      const card = screen.getByRole("group", { name: "Attention Is All You Need" });
      expect(card).toHaveTextContent("Ashish Vaswani, Noam Shazeer");
      expect(card).toHaveTextContent("Advances in Neural Information Processing Systems, 2017");
      expect(card).not.toHaveTextContent(".research/papers");
      // The asked-for one card everywhere: the PDF's badge and library line.
      expect(card).toHaveTextContent("arXiv 1706.03762");
      expect(card).toHaveTextContent("Full text in Papers");
      expect(within(card).getByRole("button", { name: "Copy key" })).toBeInTheDocument();
      // The pointer crosses to the card: it is still there well after leaving the chip.
      fireEvent.mouseOut(screen.getByRole("link", { name: "@vaswani2017attention" }));
      await act(() => vi.advanceTimersByTimeAsync(250));
      fireEvent.mouseEnter(card);
      await act(() => vi.advanceTimersByTimeAsync(500));
      // Reported bug: the card closed as the pointer reached the pencil inside it.
      fireEvent.mouseOut(card, { relatedTarget: within(card).getByRole("button", { name: "Edit link" }) });
      await act(() => vi.advanceTimersByTimeAsync(500));
      expect(card).toBeInTheDocument();
      fireEvent.click(within(card).getByRole("button", { name: "Attention Is All You Need" }));
      expect(open).toHaveBeenCalledWith(".research/papers/1706.03762/paper.md");
    } finally {
      vi.useRealTimers();
    }
  });
});
