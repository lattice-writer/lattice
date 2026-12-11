import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { beginBibTurn, closeBibReview, endBibTurn, pathsToSync } from "./bib-turn-guard";

const tauri = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
const notify = vi.hoisted(() => ({ showError: vi.fn() }));
vi.mock("../app/notify", () => notify);

// LATT-282 agent-fallback: a turn's .bib changes are put back when its last live turn ends,
// and a checkpoint reaches the sync queue only after that.
const HELD = [{ path: "refs.bib", baseline: "@misc{a,}\n", agent: "@misc{forged,}\n" }];
let root = 0;
const project = () => `/project-${root++}`;
const calls = (name: string) => tauri.invoke.mock.calls.filter(([command]) => command === name);

beforeEach(() => {
  tauri.invoke.mockReset();
  tauri.invoke.mockImplementation(async (command: string) => command === "agent_bib_guard_begin" ? true : command === "agent_bib_guard_end" ? HELD : []);
  notify.showError.mockReset();
});
afterEach(closeBibReview);

describe("the bibliography turn guard", () => {
  it("begins once per project and ends only when its last turn does", async () => {
    const path = project();
    await beginBibTurn(path, "thread-1");
    await beginBibTurn(path, "thread-1");
    await beginBibTurn(path, "thread-2");
    expect(calls("agent_bib_guard_begin")).toHaveLength(1);
    await endBibTurn(path, "thread-1");
    expect(calls("agent_bib_guard_end")).toHaveLength(0);
    await endBibTurn(path, "thread-2");
    expect(calls("agent_bib_guard_end")).toEqual([["agent_bib_guard_end", { projectRoot: path }]]);
  });

  it("keeps .bib files out of the sync queue while the turn runs, and held ones after it", async () => {
    const path = project();
    await beginBibTurn(path, "t");
    expect(await pathsToSync(path, ["main.tex", "refs.bib", "Other.BIB"])).toEqual(["main.tex"]);
    await endBibTurn(path, "t");
    // refs.bib is held for review; a bibliography nothing changed on its own may sync.
    expect(await pathsToSync(path, ["main.tex", "refs.bib", "other.bib"])).toEqual(["main.tex", "other.bib"]);
  });

  it("leaves a project the sandbox already guards alone", async () => {
    tauri.invoke.mockImplementation(async (command: string) => command === "agent_bib_guard_begin" ? false : []);
    const path = project();
    await beginBibTurn(path, "t");
    expect(await pathsToSync(path, ["refs.bib"])).toEqual(["refs.bib"]);
    await endBibTurn(path, "t");
    expect(calls("agent_bib_guard_end")).toHaveLength(0);
  });

  it("says so when the put-back fails", async () => {
    tauri.invoke.mockImplementation(async (command: string) => {
      if (command === "agent_bib_guard_end") throw new Error("read-only folder");
      return true;
    });
    const path = project();
    await beginBibTurn(path, "t");
    await endBibTurn(path, "t");
    expect(notify.showError).toHaveBeenCalledWith(expect.stringContaining("read-only folder"));
  });
});
