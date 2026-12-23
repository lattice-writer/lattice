import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectSnapshot } from "../app-types";
import { engineChoicesChanged } from "../build/document-engine";
import { usePdfPreview } from "./use-pdf-preview";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
/** The Tauri event listeners the hook registers, by event, so a test can deliver one. */
const events = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    events.set(name, handler);
    return () => events.delete(name);
  }),
}));
beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.mocked(invoke).mockReset();
});

const PROJECT = {
  root: "/project",
  manifest: { rootDocuments: [{ path: "main.tex", name: "main", isDefault: true }, { path: "SI.tex", name: "SI", isDefault: false }] },
} as unknown as ProjectSnapshot;
const pdf = (text: string) => new TextEncoder().encode(`%PDF-1.5 ${text}`).buffer as ArrayBuffer;
const LIVE = { token: null, quiet: false };

function renderPreview() {
  return renderHook(() => usePdfPreview({ projectRef: { current: PROJECT } }));
}

describe("usePdfPreview", () => {
  it("names the document it shows, turns to another document's PDF at once, and keeps each one's bytes", () => {
    const view = renderPreview();
    const main = pdf("main");
    act(() => view.result.current.show(main, 0, true, LIVE, "main.tex", false));
    expect(view.result.current.shown).toEqual({ document: "main.tex", requested: false });
    const mainUrl = view.result.current.pdfUrl;
    expect(mainUrl).toBeTruthy();

    // Not immediate, but another document's: no debounce to wait out.
    const supplement = pdf("SI");
    act(() => view.result.current.show(supplement, 0, false, LIVE, "SI.tex", false));
    expect(view.result.current.shown).toEqual({ document: "SI.tex", requested: false });
    expect(view.result.current.pdfUrl).not.toBe(mainUrl);
    expect(view.result.current.shownBytes.get("main.tex")).toBe(main);
    expect(view.result.current.shownBytes.get("SI.tex")).toBe(supplement);

    // An autosave rebuild of the same document waits, and leaves `shown` as it was.
    const shown = view.result.current.shown;
    const url = view.result.current.pdfUrl;
    act(() => view.result.current.show(pdf("SI again"), 0, false, LIVE, "SI.tex", false));
    expect(view.result.current.pdfUrl).toBe(url);
    act(() => { vi.advanceTimersByTime(1_200); });
    expect(view.result.current.pdfUrl).not.toBe(url);
    expect(view.result.current.shown).toBe(shown);

    // A build asked for says so, even with the same pages.
    act(() => view.result.current.show(pdf("SI again"), 0, true, LIVE, "SI.tex", true));
    expect(view.result.current.shown).toEqual({ document: "SI.tex", requested: true });
    expect(view.result.current.shown).not.toBe(shown);
  });

  // The backend reads a one-off root's PDF (a subfiles chapter) while one
  // stands, so what is on disk is no document's until a build names it.
  it("shows the PDF on disk when a project opens, unnamed until a build says whose it is, and forgets the last project's", async () => {
    vi.mocked(invoke).mockImplementation(async (command) => command === "compiled_pdf_document" ? "main.tex" : pdf("on disk"));
    const view = renderPreview();
    act(() => view.result.current.show(pdf("other"), 0, true, LIVE, "SI.tex", false));
    const onRead = vi.fn();
    await act(async () => { view.result.current.reset("/project", onRead); });
    expect(invoke).toHaveBeenCalledWith("read_compiled_pdf", { projectRoot: "/project", document: "main.tex" });
    expect(onRead).toHaveBeenCalledOnce();
    expect(view.result.current.shown).toBeNull();
    expect(view.result.current.shownBytes.size).toBe(0);
    const url = view.result.current.pdfUrl;
    expect(url).toBeTruthy();
    // A build from before the reset shows nothing.
    act(() => view.result.current.show(pdf("late"), 0, true, LIVE, "SI.tex", false));
    expect(view.result.current.shown).toBeNull();
    expect(view.result.current.pdfUrl).toBe(url);
    // latexmk found nothing to do: the same pages, now named.
    act(() => view.result.current.show(pdf("on disk"), 1, true, LIVE, "chapters/one.tex", false));
    expect(view.result.current.pdfUrl).toBe(url);
    expect(view.result.current.shown).toEqual({ document: "chapters/one.tex", requested: false });
    expect(view.result.current.shownBytes.has("main.tex")).toBe(false);
  });

  // The approved engine plan: no PDF of another engine stays on screen, even
  // one no build has named while the backend has moved on to another document.
  it("asks about the very bytes on screen when an engine changes, and takes down outdated ones", async () => {
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === "compiled_pdf_document") return "main.tex";
      return command === "pdf_bytes_are_current" ? false : pdf("on disk");
    });
    const view = renderPreview();
    await act(async () => { view.result.current.reset("/project", vi.fn()); });
    expect(view.result.current.pdfUrl).toBeTruthy();
    // React holds what an act scope changed until the scope ends, so the
    // check is awaited inside it and the screen read after.
    await act(async () => {
      engineChoicesChanged();
      // SHA-256 of "%PDF-1.5 on disk".
      await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith("pdf_bytes_are_current", { projectRoot: "/project", document: "main.tex", sha256: "7f6f7c634fca521ae932e3e06d15bd48ea7444f905b9279e649c55af7ec0cb77" }));
    });
    expect(view.result.current.pdfUrl).toBeNull();
  });

  // The approved engine plan, under an rc file that picks the engine: a PDF
  // made before the file changed stays on screen only if the backend says so.
  it("asks again about the PDF on screen when the project's latexmkrc changes", async () => {
    vi.mocked(invoke).mockImplementation(async (command) => command !== "pdf_bytes_are_current");
    const view = renderPreview();
    act(() => view.result.current.show(pdf("main"), 0, true, LIVE, "main.tex", false));
    act(() => events.get("project-fs-changed")?.({ payload: { root: "/project", paths: ["intro.tex"] } }));
    expect(invoke).not.toHaveBeenCalled();
    await act(async () => {
      events.get("project-fs-changed")?.({ payload: { root: "/project", paths: ["latexmkrc"] } });
      await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith("pdf_bytes_are_current", expect.objectContaining({ document: "main.tex" })));
    });
    expect(view.result.current.pdfUrl).toBeNull();
  });

  it("keeps a delayed rebuild's pages for its document's tab when another document's build lands first", () => {
    const view = renderPreview();
    act(() => view.result.current.show(pdf("main 1"), 0, true, LIVE, "main.tex", false));
    const shownFirst = view.result.current.shownVersions["main.tex"];
    expect(shownFirst).toBeDefined();
    // An autosave rebuild of the manuscript, waiting out the debounce.
    const newer = pdf("main 2");
    act(() => view.result.current.show(newer, 0, false, LIVE, "main.tex", false));
    act(() => view.result.current.show(pdf("SI"), 0, false, LIVE, "SI.tex", true));
    expect(view.result.current.shown).toEqual({ document: "SI.tex", requested: true });
    expect(view.result.current.shownBytes.get("main.tex")).toBe(newer);
    // The manuscript's own tab hears that its bytes changed, though they were never shown.
    const kept = view.result.current.shownVersions["main.tex"];
    expect(kept).not.toBe(shownFirst);
    act(() => { vi.advanceTimersByTime(1_200); });
    expect(view.result.current.shown).toEqual({ document: "SI.tex", requested: true });
    // A rebuild of the supplement leaves the manuscript's version as it was.
    act(() => view.result.current.show(pdf("SI 2"), 0, true, LIVE, "SI.tex", false));
    expect(view.result.current.shownVersions["main.tex"]).toBe(kept);
  });
});
