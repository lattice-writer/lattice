import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, renderHook } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { engineChoicesChanged } from "../build/document-engine";
import { reviewMode } from "./review-mode-store";
import { MARKED_PDF_DELAY_MS, useMarkedPdf } from "./use-marked-pdf";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const host = vi.mocked(invoke);
// The host's answer: the PDF, then the byte saying what it leaves unmarked.
const answer = (gap: number) => new Uint8Array([...new TextEncoder().encode("%PDF-1.7 marked"), gap]).buffer;
const PDF = answer(0);

beforeEach(async () => {
  vi.useFakeTimers();
  host.mockImplementation(async (command: string) => {
    if (command === "review_mode_load") return { startedAt: "2026-11-08T00:00:00Z", bases: { "main.tex": "x" } };
    if (command === "review_changes_pdf") return PDF;
    return null;
  });
  globalThis.URL.createObjectURL = vi.fn(() => "blob:marked");
  globalThis.URL.revokeObjectURL = vi.fn();
  await reviewMode.load("/project");
});

afterEach(async () => {
  // Unmounted before review mode changes, so no test's hook builds in the next.
  cleanup();
  await reviewMode.load(null);
  vi.useRealTimers();
  host.mockReset();
});

const settle = () => act(async () => {
  await vi.advanceTimersByTimeAsync(MARKED_PDF_DELAY_MS + 10);
});

describe("review mode's marked PDF", () => {
  it("is built as soon as review mode is on and after each build of the paper, but not while the clean PDF is asked for", async () => {
    const builds = () => host.mock.calls.filter(([command]) => command === "review_changes_pdf").length;
    const { result, rerender } = renderHook(({ url }) => useMarkedPdf("/project", url, "main.tex"), { initialProps: { url: "blob:paper-1" } });
    await settle();
    expect(result.current).toEqual({ url: "blob:marked", building: false, error: null, gap: null });
    expect(builds()).toBe(1);

    rerender({ url: "blob:paper-2" });
    await settle();
    expect(builds()).toBe(2);

    act(() => reviewMode.setMarked(false));
    await settle();
    expect(result.current.url).toBeNull();
    rerender({ url: "blob:paper-3" });
    await settle();
    expect(builds()).toBe(2);

    act(() => reviewMode.setMarked(true));
    await settle();
    expect(result.current.url).toBe("blob:marked");
  });

  it("falls back to the paper's own PDF with the reason when latexdiff fails or times out", async () => {
    host.mockImplementation(async (command: string) => {
      if (command === "review_changes_pdf") {
        throw new Error("latexdiff was stopped after 5 minutes without finishing.");
      }
      return null;
    });
    const { result } = renderHook(() => useMarkedPdf("/project", "blob:paper", "main.tex"));
    await settle();
    expect(result.current.url).toBeNull();
    expect(result.current.building).toBe(false);
    expect(result.current.error).toContain("latexdiff was stopped");
  });

  // LATT-1190 left the fallback to plainer marks unannounced.
  it("says what the marked PDF leaves unmarked, until one is built with every mark", async () => {
    let gap = 1;
    host.mockImplementation(async (command: string) => (command === "review_changes_pdf" ? answer(gap) : null));
    const { result, rerender } = renderHook(({ url }) => useMarkedPdf("/project", url, "main.tex"), { initialProps: { url: "blob:paper-1" } });
    await settle();
    expect(result.current.gap).toBe("plainer");

    gap = 2;
    rerender({ url: "blob:paper-2" });
    await settle();
    expect(result.current.gap).toBe("some-changes");

    gap = 0;
    rerender({ url: "blob:paper-3" });
    await settle();
    expect(result.current.gap).toBeNull();
  });

  it("drops an answer a newer build has replaced", async () => {
    let resolveFirst: (bytes: ArrayBuffer) => void = () => undefined;
    let builds = 0;
    host.mockImplementation((command: string) => {
      if (command !== "review_changes_pdf") return Promise.resolve(null);
      builds += 1;
      return builds === 1 ? new Promise((resolve) => { resolveFirst = resolve as never; }) : Promise.resolve(PDF);
    });
    const { result, rerender } = renderHook(({ url }) => useMarkedPdf("/project", url, "main.tex"), { initialProps: { url: "blob:1" } });
    await settle();
    rerender({ url: "blob:2" });
    await settle();
    expect(result.current.url).toBe("blob:marked");
    vi.mocked(URL.createObjectURL).mockClear();
    await act(async () => resolveFirst(PDF));
    expect(URL.createObjectURL).not.toHaveBeenCalled();
  });

  // The captain's narrower scope: after an engine change no earlier PDF is shown, marked ones included.
  it("takes down the marked PDF only while the paper's own engine change awaits a build", async () => {
    let held: boolean | Promise<boolean> = false;
    host.mockImplementation(async (command: string) => {
      if (command === "main_pdf_awaits_rebuild") return held;
      return command === "review_changes_pdf" ? PDF : null;
    });
    const { result, rerender } = renderHook(({ url }) => useMarkedPdf("/project", url, "main.tex"), { initialProps: { url: "blob:paper-1" as string | null } });
    await settle();
    expect(result.current.url).toBe("blob:marked");
    // Another document's engine leaves the paper's marked PDF up, even before the backend answers.
    held = new Promise<boolean>(() => {});
    await act(async () => engineChoicesChanged("zh.tex"));
    expect(result.current.url).toBe("blob:marked");
    held = false;
    // Off the screen while the backend has not answered for the new choice.
    let reply = (_: boolean) => {};
    held = new Promise<boolean>((resolve) => { reply = resolve; });
    await act(async () => engineChoicesChanged("main.tex"));
    expect(result.current.url).toBeNull();
    await act(async () => reply(false));
    expect(result.current.url).toBe("blob:marked");
    held = true;
    await act(async () => engineChoicesChanged("main.tex"));
    expect(result.current.url).toBeNull();
    rerender({ url: null });
    await settle();
    expect(result.current.url).toBeNull();
    held = false;
    rerender({ url: "blob:paper-2" });
    // One wait for the backend's answer, one for the build it allows.
    await settle();
    await settle();
    expect(result.current.url).toBe("blob:marked");
    // Nor does it stay when the backend cannot say.
    host.mockImplementation(async (command: string) => {
      if (command === "main_pdf_awaits_rebuild") throw "unreadable";
      return command === "review_changes_pdf" ? PDF : null;
    });
    await act(async () => engineChoicesChanged("main.tex"));
    expect(result.current.url).toBeNull();
  });
});
