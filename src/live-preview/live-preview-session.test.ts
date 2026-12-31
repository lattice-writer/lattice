import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { FIRST_LAYOUT_TIMEOUT_MS, LivePreviewSession } from "./live-preview-session";
import type { Item } from "./rtex-protocol";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  Channel: class {
    onmessage: (message: unknown) => void = () => {};
  },
}));
vi.mock("../pdf/pdfjs-runtime", () => ({ getDocument: vi.fn() }));

type Deferred<T> = { promise: Promise<T>; resolve: (value: T) => void };
function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

let events: { onmessage: (message: unknown) => void } | null;
let batches: string[][];
let sendGate: Deferred<void> | null;
let reads: Map<string, Deferred<string>[]>;

beforeEach(() => {
  events = null;
  batches = [];
  sendGate = null;
  reads = new Map();
  vi.mocked(invoke).mockReset().mockImplementation(async (command: string, args?: unknown) => {
    const payload = args as Record<string, unknown>;
    if (command === "live_preview_start") {
      events = payload.onEvent as typeof events;
      return 7;
    }
    if (command === "live_preview_send") {
      batches.push((payload.commands as string[]).map((line) => JSON.parse(line).cmd + (JSON.parse(line).text ? `:${JSON.parse(line).text}` : "")));
      if (sendGate) await sendGate.promise;
      return null;
    }
    if (command === "read_project_file") {
      const read = deferred<string>();
      const path = payload.path as string;
      reads.set(path, [...(reads.get(path) ?? []), read]);
      return read.promise;
    }
    return null;
  });
});

afterEach(() => vi.useRealTimers());

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const reply = (message: unknown) => events?.onmessage(message);
const editReply = (revision: number) => reply({
  reply: "edit", result: { edit_id: revision, source_revision: revision, outcome: { touched: [], added: [], removed: [] }, routed: "fast", reasons: [] },
});

describe("a live preview session", () => {
  it("asks for rtex's starting revision before any edit, and sends edits in the order they were made", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    // Typed while rtex is still starting: queued behind the status request.
    session.noteText("main.tex", "Hello, world", "Hello world");
    await session.start();
    await flush();
    expect(batches.flat()).toEqual(["status", "edit:,"]);
    // One batch at a time: what is typed while one is being written waits for it.
    sendGate = deferred();
    session.noteText("main.tex", "Hello, world!", "Hello world");
    await flush();
    session.noteText("main.tex", "Hello, world!?", "Hello world");
    await flush();
    expect(batches.slice(1)).toEqual([["edit:!"]]);
    sendGate.resolve();
    await flush();
    expect(batches.slice(1)).toEqual([["edit:!"], ["edit:?"]]);
    session.dispose();
  });

  it("drops a file read that a newer change of the same file overtook", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    session.noteFilesChanged(["chapter.tex"], []);
    session.noteFilesChanged(["chapter.tex"], []);
    const [older, newer] = reads.get("chapter.tex")!;
    newer.resolve("pulled from Overleaf");
    await flush();
    older.resolve("an earlier save");
    await flush();
    expect(batches.flat()).toEqual(["status", "set_document:pulled from Overleaf"]);
    session.dispose();
  });

  it("stops painting edits once the PDF on screen was built from them", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    reply({ reply: "status", versions: { source_revision: 1, context_revision: 0, engine_generation: 0, layout_version: 0 }, convergence: null });
    session.noteText("main.tex", "ab", "a");
    await flush();
    editReply(2);
    // Saved, then built: the build compiled revision 2.
    session.noteSaved();
    const token = session.buildStarted();
    session.noteText("main.tex", "abc", "ab");
    await flush();
    editReply(3);
    reply({
      event: "ParagraphUpdate", par_id: 1, edit_id: 3, versions: { source_revision: 3, context_revision: 0, engine_generation: 0, layout_version: 1 },
      status: "ok", reasons: [], fragments: [], pagination_stale: false, context_stale: false,
      dl: { kind: "paragraph", fonts: {}, lines: [], other: [], flags: [], width: 0, height: 0, depth: 0 },
      diagnostics: [], timing: { total_us: 1, tex_us: 1, traverse_us: 0, pack_us: 0 },
    });
    expect(session.model.overlays.has(1)).toBe(true);
    // The PDF is still loading: the edit stays painted over the old one.
    session.baseLoading(token);
    expect(session.model.baseRevision).toBe(1);
    session.basePromoted();
    expect(session.model.baseRevision).toBe(2);
    // Revision 3 came after the build: still painted.
    expect(session.model.overlays.has(1)).toBe(true);
    session.dispose();
  });

  it("waits for the layout instead of painting a live paragraph set in none of its unit's fonts", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    reply({ reply: "status", versions: { source_revision: 1, context_revision: 0, engine_generation: 0, layout_version: 0 }, convergence: null });
    const fonts = { "1": { id: 1, name: "ec-lmss9" }, "2": { id: 2, name: "t1-stixgeneral" } };
    const row = (font: number) => ({ unit: 4, x: 0, y: 100, w: 10, h: 7, d: 2, items: [["g", font, 65, null, 0, 0, 0, 0] as Item] });
    session.model.applyLayout({
      pages: [{ page: 1, exact: true, hash: 1, dl: { kind: "page", fonts, lines: [row(1)], other: [], flags: [], width: 0, height: 0, depth: 0 } }],
      pagesTotal: 1,
      placements: [{ par_id: 8, fragments: [{ page: 1, first_line: 1, last_line: 1, x: 0, xs: [0], baselines: [100], approximate: false }], lines: 1, kind: "par" }],
      revision: 1,
      layoutVersion: 1,
      hasFallback: false,
    });
    const paragraph = (revision: number, font: number) => reply({
      event: "ParagraphUpdate", par_id: 8, edit_id: revision, versions: { source_revision: revision, context_revision: 0, engine_generation: 0, layout_version: 1 },
      status: "ok", reasons: [], fragments: [], pagination_stale: false, context_stale: false,
      dl: { kind: "paragraph", fonts, lines: [{ ...row(font), y: 7 }], other: [], flags: [], width: 0, height: 0, depth: 0 },
      diagnostics: [], timing: { total_us: 1, tex_us: 1, traverse_us: 0, pack_us: 0 },
    });
    paragraph(2, 1);
    expect(session.model.overlays.has(8)).toBe(true);
    expect(session.getSnapshot().layoutPending).toBe(false);
    paragraph(3, 2);
    expect(session.model.overlays.get(8)?.revision).toBe(2);
    expect(session.getSnapshot().layoutPending).toBe(true);
    session.dispose();
  });

  it("reports a quiet build until the PDF it made is on screen", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    const token = session.buildStarted(true);
    expect(session.getSnapshot().rebuilding).toBe(true);
    session.baseLoading(token, true);
    session.buildFinished();
    expect(session.getSnapshot().rebuilding).toBe(true);
    session.basePromoted();
    expect(session.getSnapshot().rebuilding).toBe(false);
    // A build the writer asked for shows itself: the session does not report it.
    session.baseLoading(session.buildStarted(), false);
    expect(session.getSnapshot().rebuilding).toBe(false);
    session.dispose();
  });

  // rtex 0.0.12 adds or removes a second blank line without a pass: no event follows.
  it("is not left updating after an edit that changes nothing drawn", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    reply({ reply: "status", versions: { source_revision: 1 }, convergence: null });
    session.noteText("main.tex", "a\n\n\nb", "a\n\nb");
    await flush();
    reply({
      reply: "edit",
      result: { edit_id: 1, source_revision: 2, outcome: { touched: [], added: [], removed: [] }, routed: "background", reasons: ["unchanged"] },
    });
    expect(session.getSnapshot().layoutPending).toBe(false);
    session.dispose();
  });

  // rtex 0.0.12 stamps the layout the last session saved with the current revision.
  it("does not take a restored layout to hold an edit made before it arrived", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    reply({ reply: "status", versions: { source_revision: 1 }, convergence: null });
    session.noteText("main.tex", "ab", "a");
    await flush();
    reply({
      reply: "edit",
      result: { edit_id: 1, source_revision: 2, outcome: { touched: [], added: [], removed: [] }, routed: "background", reasons: [] },
    });
    reply({
      event: "LayoutUpdate", restored: true, compile: { state: "Ok" },
      convergence: { state: "Converging", pass: 0, reasons: ["restored from the previous session"] },
      pages_changed: [{ page: 1, exact: true, hash: 1, dl: { kind: "page", fonts: {}, lines: [], other: [], flags: [], width: 0, height: 0, depth: 0 } }],
      pages_total: 1, placements: [], pdf_fallback: null, versions: { source_revision: 2, layout_version: 1 },
    });
    expect(session.model.layoutRevision).toBe(1);
    expect(session.getSnapshot().layoutPending).toBe(true);
    session.dispose();
  });

  it("reports rtex stopping on its own", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    reply({ event: "SessionExited", session: 7, stderr: "lualatex not found", code: null, signal: 9 });
    expect(session.getSnapshot()).toMatchObject({ phase: "exited", detail: "lualatex not found", exit: { code: null, signal: 9 } });
    session.dispose();
  });

  it("counts a host that no longer has its rtex as an exit, and sends it nothing more", async () => {
    vi.mocked(invoke).mockImplementation(async (command: string, args?: unknown) => {
      if (command === "live_preview_start") {
        events = (args as Record<string, unknown>).onEvent as typeof events;
        return 7;
      }
      if (command === "live_preview_send") throw "The live preview has stopped.";
      return null;
    });
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    await flush();
    expect(session.getSnapshot()).toMatchObject({ phase: "exited", detail: "The live preview has stopped.", exit: null });
    const sends = vi.mocked(invoke).mock.calls.filter(([command]) => command === "live_preview_send").length;
    session.noteText("main.tex", "a", "");
    await flush();
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === "live_preview_send").length).toBe(sends + 1);
    session.dispose();
  });

  it("waits for the document to compile when its first pass fails, then goes live", async () => {
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    const layout = (state: string) => reply({
      event: "LayoutUpdate", compile: { state }, convergence: { state: "Converged" }, pages_changed: [], pages_total: 1,
      placements: [], versions: { source_revision: 1, layout_version: 1 },
    });
    layout("Failed");
    expect(session.getSnapshot().phase).toBe("uncompiled");
    layout("Ok");
    expect(session.getSnapshot().phase).toBe("live");
    session.dispose();
  });

  const failedPass = () => reply({
    event: "LayoutUpdate", compile: { state: "Failed" }, convergence: { state: "PassLimitReached", passes: 2, reasons: [] },
    pages_changed: [], pages_total: 0, placements: [], versions: { source_revision: 1, layout_version: 0 },
  });
  const engine = (state: string) => reply({ event: "EngineState", engine_generation: 0, state, reason: null });

  it("keeps waiting for the document to compile when the engine's Ready comes after the failed first pass", async () => {
    // rtex 0.0.6 on a loaded Mac: the whole-document pass fails before the
    // engine has loaded the preamble, so Ready arrives second.
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    engine("Starting");
    failedPass();
    engine("Ready");
    expect(session.getSnapshot().phase).toBe("uncompiled");
    session.dispose();
  });

  it("says so when no first layout comes within a minute of the engine's Ready, and goes live if one comes after", async () => {
    vi.useFakeTimers();
    const session = new LivePreviewSession("/project", "main.tex");
    await session.start();
    engine("Starting");
    // Loading the preamble does not count.
    vi.advanceTimersByTime(2 * FIRST_LAYOUT_TIMEOUT_MS);
    expect(session.getSnapshot()).toMatchObject({ phase: "starting", overdue: false });
    engine("Ready");
    vi.advanceTimersByTime(FIRST_LAYOUT_TIMEOUT_MS - 1);
    expect(session.getSnapshot()).toMatchObject({ phase: "first-layout", overdue: false });
    vi.advanceTimersByTime(1);
    expect(session.getSnapshot()).toMatchObject({ phase: "first-layout", overdue: true });
    reply({
      event: "LayoutUpdate", compile: { state: "Ok" }, convergence: { state: "Converged" }, pages_changed: [], pages_total: 1,
      placements: [], versions: { source_revision: 1, layout_version: 1 },
    });
    expect(session.getSnapshot()).toMatchObject({ phase: "live", overdue: false });
    session.dispose();
  });

  it("is not overdue once the first pass has failed, nor once rtex is gone", async () => {
    vi.useFakeTimers();
    const failed = new LivePreviewSession("/project", "main.tex");
    await failed.start();
    engine("Ready");
    failedPass();
    vi.advanceTimersByTime(FIRST_LAYOUT_TIMEOUT_MS);
    expect(failed.getSnapshot()).toMatchObject({ phase: "uncompiled", overdue: false });
    failed.dispose();
    const exited = new LivePreviewSession("/project", "main.tex");
    await exited.start();
    engine("Ready");
    reply({ event: "SessionExited", session: 7, stderr: "", code: 1, signal: null });
    vi.advanceTimersByTime(FIRST_LAYOUT_TIMEOUT_MS);
    expect(exited.getSnapshot()).toMatchObject({ phase: "exited", overdue: false });
    exited.dispose();
  });
});
