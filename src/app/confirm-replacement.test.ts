import { invoke } from "@tauri-apps/api/core";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { saveAgentVisual } from "../agent/agent-visual-save";
import { registerConfirmActionHandler } from "../app-utils";
import { saveSourceCopy } from "./save-source-copy";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn(), confirm: vi.fn() }));

/** What the host writes: `notes` becomes `notes.txt`, which is already there. */
const TAKEN: Record<string, string> = { "/d/notes": "/d/notes.txt", "/d/chart": "/d/chart.html" };

const saves = [
  { name: "a copy of a file", typed: "/d/notes", command: "save_source_copy", save: () => saveSourceCopy("main.tex", "text") },
  {
    name: "an Agent visual", typed: "/d/chart", command: "save_agent_visual",
    save: () => saveAgentVisual({ filename: "chart.html", html: "<p>x</p>" }),
  },
];

describe.each(saves)("saving $name under a name typed without an extension", ({ typed, command, save }) => {
  const ask = vi.fn();
  let unregister: () => void;
  const written = () => vi.mocked(invoke).mock.calls.filter(([called]) => called === command).length;

  beforeEach(() => {
    vi.mocked(invoke).mockImplementation(async (called, args) => (
      called === "unasked_replacement" ? TAKEN[(args as { destination: string }).destination] ?? null : TAKEN[typed]
    ));
    vi.mocked(saveDialog).mockResolvedValue(typed);
    unregister = registerConfirmActionHandler(ask);
  });

  afterEach(() => {
    unregister();
    vi.clearAllMocks();
  });

  it("writes nothing when the writer keeps the file already there", async () => {
    ask.mockResolvedValue("cancel");
    await save();
    await vi.waitFor(() => expect(ask).toHaveBeenCalledOnce());
    expect(ask.mock.calls[0]![0]).toMatchObject({ title: `Replace “${TAKEN[typed]!.slice(3)}”?`, destructive: true });
    expect(written()).toBe(0);
  });

  it("writes once the writer says to replace it", async () => {
    ask.mockResolvedValue("confirm");
    await save();
    await vi.waitFor(() => expect(written()).toBe(1));
    expect(ask).toHaveBeenCalledOnce();
  });

  it("asks nothing when no file is under the finished name", async () => {
    vi.mocked(saveDialog).mockResolvedValue("/d/fresh");
    await save();
    await vi.waitFor(() => expect(written()).toBe(1));
    expect(ask).not.toHaveBeenCalled();
  });
});
