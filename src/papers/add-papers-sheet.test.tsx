import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RootErrorBoundary } from "../telemetry/root-error-boundary";
import { clearAddQueue, runAddQueue, type PaperAddRequest } from "./add-papers-queue";
import { AddPapersSheet } from "./add-papers-sheet";
import type { ResolvedCitationDraft } from "./bib-entry-dialog";
import type { LocalPdfCard } from "./pdf-card";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const LINK = "https://arxiv.org/abs/2312.00752";
const TITLE = "Mamba: Linear-Time Sequence Modeling with Selective State Spaces";

// What `resolve_citation_query` answers for LINK (models.rs ResolvedCitation, as serialized).
const RECORD = {
  key: "gu2023mamba", title: `{${TITLE}}`, author: "Gu, Albert and Dao, Tri", year: "2023",
  journal: "", booktitle: "", publisher: "", url: LINK, doi: "", entryType: "misc",
  bibtex: `@misc{gu2023mamba,\n  eprint = {2312.00752},\n  title = {{${TITLE}}},\n  url = {${LINK}},\n  year = {2023},\n}\n`,
  candidates: [],
  extraFields: { archiveprefix: "arXiv", eprint: "2312.00752", howpublished: "arXiv preprint arXiv:2312.00752" },
} satisfies ResolvedCitationDraft;

/** Paste `text` into a sheet inside the window's own crash boundary, and let the lookup answer. */
async function paste(
  text: string, onResolve: (query: string) => Promise<unknown>,
  onInspectPdf: (input: string) => Promise<LocalPdfCard> = vi.fn(),
  onAdd = vi.fn(),
) {
  invoke.mockResolvedValue(undefined);
  render(
    <RootErrorBoundary>
      <AddPapersSheet
        seed="" papers={[]} importing={false}
        onResolve={onResolve as (query: string) => Promise<ResolvedCitationDraft>}
        onInspectPdf={onInspectPdf}
        onAdd={onAdd} onStop={vi.fn()} onEnterManually={vi.fn()} onLinkLibrary={vi.fn()} onClose={vi.fn()}
      />
    </RootErrorBoundary>,
  );
  vi.useFakeTimers();
  fireEvent.change(screen.getByRole("textbox", { name: "Paste references" }), { target: { value: text } });
  // The box is read once typing pauses.
  await act(async () => { vi.advanceTimersByTime(500); });
  vi.useRealTimers();
  await act(async () => { await Promise.resolve(); });
}

const stateOf = (tone: string) => document.querySelector(`.add-papers-state[data-tone="${tone}"]`);

describe("AddPapersSheet lookups", () => {
  it("shows the record a pasted arXiv link resolves to as a new paper", async () => {
    const onResolve = vi.fn().mockResolvedValue(RECORD);
    await paste(LINK, onResolve);
    expect(onResolve).toHaveBeenCalledWith(LINK);
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
    expect(stateOf("new")).toHaveTextContent("New");
    expect(screen.getByRole("button", { name: /^Add/ })).toBeEnabled();
  });

  it.each([null, undefined, "gu2023mamba"])("reads a lookup answer that is not a record (%s) as not found", async (answer) => {
    // Regression: the mock backend answers unmodelled commands with null, and
    // the rows read `null.candidates` while rendering, which replaced the whole
    // window with "Lattice couldn’t open this window".
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    await paste(LINK, vi.fn().mockResolvedValue(answer));
    expect(await screen.findByText("Couldn't find this one")).toBeInTheDocument();
    expect(stateOf("failed")).toHaveAttribute("title", "The lookup returned no record.");
    expect(screen.queryByRole("alert", { name: "Lattice couldn’t open this window" })).not.toBeInTheDocument();
  });

  it("shows a failed lookup's reason on its card", async () => {
    await paste(LINK, vi.fn().mockRejectedValue("HTTP status client error (404 Not Found)"));
    expect(await screen.findByText("Couldn't find this one")).toBeInTheDocument();
    expect(stateOf("failed")?.getAttribute("title")).toContain("404 Not Found");
  });

  it("still adds a link to a PDF that no citation service knows", async () => {
    const added = vi.fn((items: PaperAddRequest[]) => void runAddQueue(items, async () => ({}), () => true));
    await paste("https://example.com/report.pdf", vi.fn().mockRejectedValue("No record found"), vi.fn(), added);
    expect(await screen.findByText("Read from the PDF when added")).toBeInTheDocument();
    expect(stateOf("new")).toHaveTextContent("New");
    expect(screen.getByRole("button", { name: /^Add/ })).toBeEnabled();
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: /^Add/ })); });
    expect(screen.getByText("Added")).toBeInTheDocument();
    expect(screen.queryByText("Read from the PDF when added")).not.toBeInTheDocument();
    clearAddQueue();
  });
});

describe("AddPapersSheet batches", () => {
  afterEach(() => localStorage.removeItem("lattice.papers.save-full-text.v1"));

  function open(seed: string, onAdd = vi.fn(), onResolve = vi.fn(() => new Promise<ResolvedCitationDraft>(() => undefined))) {
    render(
      <AddPapersSheet
        seed={seed} papers={[]} importing={false}
        onResolve={onResolve}
        onInspectPdf={vi.fn()}
        onAdd={onAdd} onStop={vi.fn()} onEnterManually={vi.fn()} onLinkLibrary={vi.fn()} onClose={vi.fn()}
      />,
    );
    return onAdd;
  }

  it("adds pasted identifiers at once, before their lookups answer, with Enter on the focused Add button", () => {
    // Opened from a list pasted into the Papers box; the lookups never answer.
    const onAdd = open("arXiv:1706.03762\n10.1038/s41586-021-03819-2\narXiv:1706.03762");
    const add = screen.getByRole("button", { name: "Add 2 papers" });
    expect(add).toHaveFocus();
    fireEvent.click(add);
    expect(onAdd).toHaveBeenCalledWith([
      expect.objectContaining({ input: "arXiv:1706.03762" }),
      expect.objectContaining({ input: "10.1038/s41586-021-03819-2" }),
    ]);
  });

  // The captain's words: "默认改成下载全文"; a choice already made is kept.
  it.each([
    [null, true],
    ["true", true],
    ["false", false],
  ])("saves full text unless turned off (stored: %s)", (stored, checked) => {
    if (stored !== null) localStorage.setItem("lattice.papers.save-full-text.v1", stored);
    open("");
    const box = () => screen.getByRole<HTMLInputElement>("checkbox", { name: "Also save full text (Markdown)" });
    expect(box().checked).toBe(checked);
    fireEvent.click(box());
    expect(localStorage.getItem("lattice.papers.save-full-text.v1")).toBe(String(!checked));
    cleanup();
    open("");
    expect(box().checked).toBe(!checked);
  });

  it("looks up a failed reference again on retry", async () => {
    const onResolve = vi.fn()
      .mockRejectedValueOnce("Network down")
      .mockResolvedValue(RECORD);
    open(LINK, vi.fn(), onResolve);
    fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
    expect(onResolve).toHaveBeenCalledTimes(2);
  });
});

describe("AddPapersSheet added rows", () => {
  it("names what an added link's entry lacks, as the citation report says", async () => {
    const add = (items: PaperAddRequest[]) => {
      void runAddQueue(items, async () => ({ citationKey: "sparse", missing: ["title", "author", "year"] }), () => true);
    };
    await paste("https://example.com/post", vi.fn().mockResolvedValue(RECORD), vi.fn(), vi.fn(add));
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add 1 paper" })); });
    expect(await screen.findByText("Missing title, author and year")).toBeInTheDocument();
    clearAddQueue();
  });
});

describe("AddPapersSheet PDF files", () => {
  const PATH = "/Users/leonardo/Downloads/Qwen-SVG-tech-report.pdf";
  // What `inspect_local_pdf` answers for the Qwen-SVG tech report (ipc/papers.rs LocalPdfCard).
  const CARD: LocalPdfCard = {
    probeId: "probe-1", fileName: "Qwen-SVG-tech-report.pdf",
    title: "Qwen-SVG: Unified Vision-Language-Audio Generation via Pure Code Representation",
    authors: "Zhang, Jie and Li, Wei", year: "2026", found: "github", foundValue: "QwenLM/Qwen-SVG", foundOrigin: "README",
    candidates: [], sameFile: false, scanned: false, localOnly: false,
  };

  it("looks at a pasted path, shows how its citation was found, and adds the checked file, not the text", async () => {
    const onInspectPdf = vi.fn().mockResolvedValue(CARD);
    const onAdd = vi.fn();
    await paste(PATH, vi.fn(), onInspectPdf, onAdd);
    expect(onInspectPdf).toHaveBeenCalledWith(PATH);
    expect(await screen.findByText(CARD.title)).toBeInTheDocument();
    expect(screen.getByText(/Cited as QwenLM\/Qwen-SVG cites it in its README/)).toBeInTheDocument();
    expect(document.querySelector(".add-papers-rows")).not.toHaveTextContent("Downloads");
    fireEvent.click(screen.getByRole("button", { name: "Add 1 paper" }));
    expect(onAdd).toHaveBeenCalledWith([expect.objectContaining({ input: PATH, label: CARD.title, localPdf: { probeId: "probe-1", candidate: undefined } })]);
  });
});
