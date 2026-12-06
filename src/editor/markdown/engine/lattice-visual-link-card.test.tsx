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
