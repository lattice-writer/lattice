import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AgentBibReviewSheet } from "./agent-bib-review-sheet";

const tauri = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
const notify = vi.hoisted(() => ({ showNotice: vi.fn(), showError: vi.fn() }));
vi.mock("../app/notify", () => notify);

// LATT-282 agent-fallback: with no sandbox, what the Agent wrote straight into a .bib is put
// back and offered to the writer entry by entry, each with its reference check.
const BASE = "@article{a,\n  title = {Alpha},\n  year = {2017},\n}\n\n@article{b,\n  title = {Beta},\n  year = {2018},\n}\n";
const AGENT = "@article{a,\n  title = {Alpha},\n  year = {2019},\n}\n\n@article{b,\n  title = {Beta},\n  year = {2018},\n}\n\n@article{forged,\n  title = {A Paper Nobody Wrote},\n  year = {2024},\n}\n";
const HELD = [{ id: "turn-1", path: "references.bib", baseline: BASE, agent: AGENT }];

function backend() {
  tauri.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "read_project_file": return BASE;
      case "list_citation_usages": return [];
      case "bibliography_audit_entry": {
        const entry = args?.entry as { key: string; bibtex: string };
        return entry.key === "forged"
          ? { status: "unavailable", publicationReason: "no_match", message: "No match.", before: entry.bibtex, changes: [] }
          : { status: "checked", message: "Verified publication metadata is available.", before: entry.bibtex, changes: [] };
      }
      case "agent_bib_guard_resolve": return [];
      default: return null;
    }
  });
}

const renderSheet = () => {
  const onRewrite = vi.fn(async (_path: string, change: (current: string) => string) => change(BASE) !== BASE);
  const onClose = vi.fn();
  render(<AgentBibReviewSheet projectRoot="/p" held={HELD} onRewrite={onRewrite} onClose={onClose} />);
  return { onRewrite, onClose };
};
const box = (title: string) => screen.getByText(title, { selector: "strong" }).closest("li")!.querySelector("input")!;

beforeEach(() => {
  tauri.invoke.mockReset();
  notify.showNotice.mockReset();
  notify.showError.mockReset();
});
afterEach(cleanup);

describe("AgentBibReviewSheet", () => {
  it("lists what the agent changed, unticked, each with what its reference check found", async () => {
    backend();
    renderSheet();
    await screen.findByText("A Paper Nobody Wrote");
    expect(box("A Paper Nobody Wrote").checked).toBe(false);
    expect(box("Alpha").checked).toBe(false);
    await screen.findByText("No matching publication found");
    expect(screen.getAllByText("No update found")).toHaveLength(1);
    // The check reads the agent's own entry, not the text that was put back.
    const checked = tauri.invoke.mock.calls.filter(([command]) => command === "bibliography_audit_entry");
    expect(checked.map(([, args]) => (args as { entry: { key: string } }).entry.key).sort()).toEqual(["a", "forged"]);
    expect((checked.find(([, args]) => (args as { entry: { key: string } }).entry.key === "forged")![1] as { entry: { bibtex: string } }).entry.bibtex)
      .toContain("A Paper Nobody Wrote");
    expect(screen.getByText("0 of 2 selected")).toBeTruthy();
  });

  it("keeps only what is ticked and settles the file", async () => {
    backend();
    const { onRewrite, onClose } = renderSheet();
    await screen.findByText("A Paper Nobody Wrote");
    fireEvent.click(box("Alpha"));
    fireEvent.click(screen.getByRole("button", { name: "Keep 1 change" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const written = onRewrite.mock.calls[0][1](BASE);
    expect(written).toContain("year = {2019}");
    expect(written).not.toContain("forged");
    expect(tauri.invoke).toHaveBeenCalledWith("agent_bib_guard_resolve", { projectRoot: "/p", ids: ["turn-1"] });
  });

  it("discards every change when none is ticked", async () => {
    backend();
    const { onRewrite, onClose } = renderSheet();
    await screen.findByText("A Paper Nobody Wrote");
    fireEvent.click(screen.getByRole("button", { name: "Discard all" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onRewrite).not.toHaveBeenCalled();
    expect(tauri.invoke).toHaveBeenCalledWith("agent_bib_guard_resolve", { projectRoot: "/p", ids: ["turn-1"] });
  });

  it("adds what a later turn changed while the sheet is open, and stays open for it", async () => {
    backend();
    const onClose = vi.fn();
    const sheet = (held: typeof HELD) => <AgentBibReviewSheet projectRoot="/p" held={held} onRewrite={async () => true} onClose={onClose} />;
    const view = render(sheet(HELD));
    await screen.findByText("A Paper Nobody Wrote");
    fireEvent.click(box("Alpha"));
    const later = { id: "turn-2", path: "references.bib", baseline: BASE, agent: BASE.replace("Beta", "Beta Retitled") };
    view.rerender(sheet([...HELD, later]));
    await screen.findByText("Beta Retitled");
    expect(box("Alpha").checked).toBe(true);
    expect(screen.getByText("1 of 3 selected")).toBeTruthy();
  });

  // LATT-296 review: the .bib ends as it was plus the accepted entries, whatever its size.
  it("writes nothing over a bibliography too large to read, and keeps it held", async () => {
    const tooLarge = "This file is too large to open in the editor (9437184 bytes; the limit is 8388608 bytes).";
    backend();
    const answer = tauri.invoke.getMockImplementation()!;
    tauri.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "read_project_file") throw tooLarge;
      return answer(command, args);
    });
    const { onRewrite, onClose } = renderSheet();
    await screen.findByText("A Paper Nobody Wrote");
    fireEvent.click(box("Alpha"));
    fireEvent.click(screen.getByRole("button", { name: "Keep 1 change" }));
    await waitFor(() => expect(notify.showError).toHaveBeenCalledWith(tooLarge));
    expect(onRewrite).not.toHaveBeenCalled();
    expect(tauri.invoke).not.toHaveBeenCalledWith("write_project_file", expect.anything());
    expect(tauri.invoke).not.toHaveBeenCalledWith("agent_bib_guard_resolve", expect.anything());
    expect(onClose).not.toHaveBeenCalled();
  });

  it("leaves the file held when its write fails", async () => {
    backend();
    const { onClose } = (() => {
      const onRewrite = vi.fn(async () => { throw new Error("disk full"); });
      const close = vi.fn();
      render(<AgentBibReviewSheet projectRoot="/p" held={HELD} onRewrite={onRewrite} onClose={close} />);
      return { onClose: close };
    })();
    await screen.findByText("A Paper Nobody Wrote");
    fireEvent.click(box("Alpha"));
    fireEvent.click(screen.getByRole("button", { name: "Keep 1 change" }));
    await waitFor(() => expect(notify.showError).toHaveBeenCalledWith("disk full"));
    expect(tauri.invoke).not.toHaveBeenCalledWith("agent_bib_guard_resolve", expect.anything());
    expect(onClose).not.toHaveBeenCalled();
  });
});
