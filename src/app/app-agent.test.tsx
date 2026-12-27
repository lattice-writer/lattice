import { windowApi, synaraHook, chooseLayoutPreset, mockAppCommand, projectCommands, projectSnapshot, buildResult, deferred, type Deferred, setAutoBuildMode, buildButton, waitForBuildIdle, findFrame, postWindowMessage, expectInvoked, invokeCalls, pause, persistLayoutWithoutAgent, openAgentFrame, postProjectHistory, agentCheckpoint, postedOfType, chooseProjectMenuItem, selectPanelTab, fileNode, queryProjectTreeItem, argPath } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { formatAppLogs } from "../telemetry/app-log-store";
import { openUrl } from "@tauri-apps/plugin-opener";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

const { renderApp } = appHarness();

describe("Agent panel", () => {

  it("starts Synara when source control is requested", async () => {
    persistLayoutWithoutAgent();
    renderApp({ ...projectCommands(), git_status: () => ({
      available: true, repository: true, branch: "main", remote: "origin", remoteUrl: "git@github.com:leo1oel/lattice.git", files: [],
    }) });
    await screen.findByRole("button", { name: "Switch project" });
    expect(synaraHook.enabledCalls).not.toContain(true);
    fireEvent.click(screen.getByRole("button", { name: "Git status and commit" }));
    await waitFor(() => expect(synaraHook.enabledCalls).toContain(true));
    expect(document.querySelector('iframe[title="Changes"]')).not.toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Open this repository on GitHub" }));
    expect(openUrl).toHaveBeenCalledWith("https://github.com/leo1oel/lattice");
  });

  it("keeps the Agent panel at least as wide as its composer reports it needs", async () => {
    renderApp(projectCommands());
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame();
    const minimumWidth = () => (windowApi.setMinSize.mock.calls.at(-1)?.[0] as { width: number } | undefined)?.width ?? 0;
    await waitFor(() => expect(minimumWidth()).toBeGreaterThan(0));
    const before = minimumWidth();
    // Synara measures its composer (controls side by side, send button inside
    // the box) and reports the frame width that needs; the layout, and so the
    // window, may not go narrower.
    postWindowMessage(frame.contentWindow, { type: "synara:layout-metrics", minimumSidebarWidth: 560 });
    await waitFor(() => expect(minimumWidth()).toBeGreaterThanOrEqual(before + 200));
    // A narrower report (a shorter model label) gives the room back.
    postWindowMessage(frame.contentWindow, { type: "synara:layout-metrics", minimumSidebarWidth: 120 });
    await waitFor(() => expect(minimumWidth()).toBe(before));
    // Only the agent's own frame may report.
    postWindowMessage(window, { type: "synara:layout-metrics", minimumSidebarWidth: 560 });
    await pause(50);
    expect(minimumWidth()).toBe(before);
  });

  // The frame stays mounted behind another tab, where its own visibilityState
  // still says visible: only the host can tell it to stop keeping Claude warm.
  it("tells the Agent's frame whenever its panel is shown or hidden", async () => {
    renderApp(projectCommands());
    await screen.findByRole("button", { name: "Switch project" });
    const { postMessage } = await openAgentFrame({ ready: true });
    const visibility = () => postedOfType<{ visible: boolean }>(postMessage, "lattice:agent-panel-visibility").map(({ visible }) => visible);
    await waitFor(() => expect(visibility().at(-1)).toBe(true));
    await selectPanelTab("Project");
    await waitFor(() => expect(visibility().at(-1)).toBe(false));
    await selectPanelTab("Agent");
    await waitFor(() => expect(visibility().at(-1)).toBe(true));
    // A frame that reloads (a thread opened from elsewhere) hears it afresh.
    const before = visibility().length;
    postWindowMessage((await findFrame()).contentWindow, { type: "synara:embed-ready" });
    await waitFor(() => expect(visibility().length).toBe(before + 1));
    expect(visibility().at(-1)).toBe(true);
  });

  it("keeps the Agent's frame, and its running turn, through the Writing and Reading layouts", async () => {
    renderApp(projectCommands());
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame({ ready: true });
    const workspaceTab = () => within(document.querySelector(".trellis-presets")!).getByRole("tab", { name: "Workspace" });
    const panel = (id: string) => document.querySelector(`[data-trellis-part="panel"][data-panel="${id}"]`);
    for (const name of ["Writing", "Reading", "Workspace"] as const) {
      if (name === "Workspace") {
        fireEvent.click(workspaceTab());
        await waitFor(() => expect(workspaceTab()).toHaveAttribute("aria-selected", "true"));
      } else {
        await chooseLayoutPreset(name);
        await waitFor(() => expect(panel(`panel-${name.toLowerCase()}`)).not.toBeNull());
      }
      expect(frame.isConnected).toBe(true);
      expect(await findFrame()).toBe(frame);
      // The panels a layout parks wait for the writer's own layout, not behind a chip each.
      expect(document.querySelector(".trellis-titlebar-hidden")).toBeNull();
    }
    expect(document.querySelector('[data-trellis-part="panel"][data-panel="panel-project"]')).not.toBeNull();
  });

  it.each(["undo", "undo in manual mode", "same-count edit"])("rebuilds after an Agent %s", async (change) => {
    if (change === "undo in manual mode") setAutoBuildMode("manual");
    renderApp({
      ...projectCommands(), stat_project_file: () => ({ exists: true, mtimeMs: 1 }),
      build_project: buildResult({ durationMs: 5, rootDocument: "main.tex" }),
    });
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame();
    const entry = agentCheckpoint("undo", { additions: 2, deletions: 2 });
    postProjectHistory(frame, entry.threadId, [entry]);
    const builds = () => invokeCalls("build_project").length;
    const baseline = builds();
    postProjectHistory(frame, entry.threadId, change.startsWith("undo") ? [] : [{ ...entry, timestamp: "2026-08-07T10:01:00.000Z" }]);
    await waitFor(() => expect(builds()).toBe(baseline + 1), { timeout: 4_000 });
  });

  it("rebuilds after fresh agent checkpoints but not for replayed history", async () => {
    const tutorialSnapshot = projectSnapshot({ root: "/tmp/tutorial-paper", projectId: "tutorial-id", name: "Tutorial paper" });
    const built = buildResult({ durationMs: 5, rootDocument: "/private/outside/main.tex" })();
    let nextBuildHasPdf = false;
    // Held operations wait on their deferred until the test settles it.
    let heldBuild: Deferred | undefined;
    let heldPdfRead: Deferred | undefined;
    const holdNextBuild = () => (heldBuild = deferred());
    const buildCalls = () => invokeCalls("build_project").length;
    const tutorialBuilds = () => invokeCalls(
      "build_project", (args) => (args as { projectRoot?: string } | undefined)?.projectRoot === tutorialSnapshot.root,
    );
    // One checkpoint whose intro.tex work grows by `additions` lines.
    const postCheckpoint = (frame: HTMLIFrameElement, additions: number, deletions = 2) => {
      postProjectHistory(frame, "thread-1", [agentCheckpoint("1", { additions, deletions })]);
    };

    const view = renderApp({
      ...projectCommands(), open_tutorial_project: tutorialSnapshot,
      stat_project_file: () => ({ exists: true, mtimeMs: 1 }),
      build_project: async () => {
        const result = nextBuildHasPdf ? { ...built, hasPdf: true } : built;
        nextBuildHasPdf = false;
        const hold = heldBuild;
        heldBuild = undefined;
        if (hold) await hold.promise;
        return result;
      },
      read_compiled_pdf: async () => {
        const hold = heldPdfRead;
        heldPdfRead = undefined;
        if (!hold) return mockAppCommand("read_compiled_pdf");
        await hold.promise;
        return new ArrayBuffer(8);
      },
    });
    await screen.findByRole("button", { name: "Switch project" });
    const { frame, postMessage } = await openAgentFrame();

    // The first snapshot for a thread replays its existing history; it must
    // prime the fingerprints without scheduling a rebuild.
    postCheckpoint(frame, 1, 0);
    const baseline = buildCalls();
    await pause(2_200);
    expect(buildCalls()).toBe(baseline);

    // The same checkpoint growing new file work is fresh agent editing.
    postCheckpoint(frame, 5);
    await waitFor(() => expect(buildCalls()).toBe(baseline + 1), { timeout: 4_000 });
    await waitFor(() => expect(postMessage).toHaveBeenCalledWith(expect.objectContaining({
      type: "lattice:agent-compile-result", version: 1, threadId: "thread-1", turnId: "turn-1", checkpointRef: "ref-1",
      success: true, durationMs: 5, rootDocument: null, diagnostics: { errors: 0, warnings: 0 },
    }), synaraHook.runtime.origin));
    const agentCompileRelays = () => postedOfType(postMessage, "lattice:agent-compile-result").length;
    const relaysAfterFirstCheckpoint = agentCompileRelays();
    const clickBuild = () => fireEvent.click(buildButton());
    // Starts a manual build that stays in flight until the returned hold is settled, waits until `started`, then
    // lets fresh checkpoint work (`additions` lines) arrive in `checkpointFrame` behind it.
    const checkpointBehindHeldBuild = async (started: () => void, checkpointFrame: HTMLIFrameElement, additions: number) => {
      const held = holdNextBuild();
      clickBuild();
      await waitFor(started);
      postCheckpoint(checkpointFrame, additions);
      await pause(1_800);
      return held;
    };

    // A manual build during the checkpoint debounce must not consume its
    // association. The dedicated automatic pass still runs and owns the relay.
    postCheckpoint(frame, 9);
    clickBuild();
    await waitFor(() => expect(buildCalls()).toBe(baseline + 2));
    await waitForBuildIdle();
    expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint);
    await waitFor(() => expect(buildCalls()).toBe(baseline + 3), { timeout: 4_000 });
    await waitFor(() => expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint + 1));

    // A checkpoint that arrives during an in-flight manual build queues its
    // own pass; it must not be credited to the older output.
    let held = await checkpointBehindHeldBuild(() => expect(buildCalls()).toBe(baseline + 4), frame, 13);
    expect(buildCalls()).toBe(baseline + 4);
    expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint + 1);
    held.resolve();
    await waitFor(() => expect(buildCalls()).toBe(baseline + 5));
    await waitFor(() => expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint + 2));

    // A rejected backend build used to skip the loop condition and strand the
    // checkpoint pass forever. The queued owner must still run and relay.
    held = await checkpointBehindHeldBuild(() => expect(buildCalls()).toBe(baseline + 6), frame, 15);
    held.reject(new Error("build rejected"));
    await waitFor(() => expect(buildCalls()).toBe(baseline + 7));
    await waitFor(() => expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint + 3));

    // Reading a newly compiled PDF can reject independently of compilation.
    // That failure must not prevent a checkpoint queued during the read.
    nextBuildHasPdf = true;
    const pdfRead = heldPdfRead = deferred();
    clickBuild();
    // The read has started once it takes the hold.
    await waitFor(() => expect(heldPdfRead).toBeUndefined());
    postCheckpoint(frame, 16);
    await pause(1_800);
    pdfRead.reject(new Error("PDF read rejected"));
    await waitFor(() => expect(buildCalls()).toBe(baseline + 9));
    await waitFor(() => expect(agentCompileRelays()).toBe(relaysAfterFirstCheckpoint + 4));

    // Queued work and its associations belong to an immutable project scope. Switching while the old manual build
    // is in flight must cancel the queued checkpoint instead of compiling the incoming project under the old turn.
    held = await checkpointBehindHeldBuild(() => expect(buildCalls()).toBe(baseline + 10), frame, 17);
    await chooseProjectMenuItem("Guided tutorial");
    await expectInvoked("open_tutorial_project");
    held.resolve();
    await waitFor(() => expect(tutorialBuilds()).toHaveLength(1));
    await pause(2_000);
    expect(tutorialBuilds()).toHaveLength(1);

    const tutorialFrame = await findFrame();
    postCheckpoint(tutorialFrame, 10);
    await pause(2_000);
    expect(tutorialBuilds()).toHaveLength(1);

    // Unmount is another ownership boundary: resolving an old build afterward
    // must not launch its queued checkpoint pass against a dead window.
    held = await checkpointBehindHeldBuild(() => expect(tutorialBuilds()).toHaveLength(2), tutorialFrame, 14);
    view.unmount();
    held.resolve();
    await pause(100);
    expect(tutorialBuilds()).toHaveLength(2);
  }, 90_000);

  // The ask: a chat renamed from the Agent panel's history menu while another
  // chat is open shows its new name on its History rows at once.
  it("renames the History rows of a chat renamed while another chat is open", async () => {
    renderApp({ ...projectCommands(), list_project_history: () => [], get_project_history: () => [] });
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame();
    const one = agentCheckpoint("1", { additions: 2, deletions: 1 }, { label: "Agent: Edit the introduction", threadTitle: "Alpha chat" });
    const two = agentCheckpoint("2", { additions: 1, deletions: 0 }, { label: "Agent: Tighten the abstract", threadTitle: "Beta chat" });
    postProjectHistory(frame, "thread-1", [one]);
    // The writer opens another chat: only its snapshots arrive from now on.
    postProjectHistory(frame, "thread-2", [two]);
    fireEvent.click(await screen.findByRole("button", { name: "Project history" }));
    const drawer = await waitFor(() => {
      const node = document.querySelector<HTMLElement>(".project-history-drawer:not(.tool-loading-shell)");
      expect(node).not.toBeNull();
      return node!;
    }, { timeout: 20_000 });
    fireEvent.click(await within(drawer).findByRole("button", { name: "Activity" }));
    fireEvent.click(await within(drawer).findByRole("button", { name: /Agent: Edit the introduction/ }));
    expect(await within(drawer).findByText("Alpha chat")).toBeInTheDocument();

    postWindowMessage(frame.contentWindow, {
      type: "synara:thread-titles",
      version: 1,
      titles: [{ threadId: "thread-1", title: "Renamed from the history menu" }, { threadId: "thread-2", title: "Beta chat" }],
    });

    expect(await within(drawer).findByText("Renamed from the history menu")).toBeInTheDocument();
    expect(within(drawer).queryByText("Alpha chat")).toBeNull();
  });

  it("reveals and selects a folder the Agent links instead of opening it as a file", async () => {
    const sections = fileNode("sections", "folder", { children: [fileNode("sections/intro.tex")] });
    const snapshot = projectSnapshot({ files: [fileNode("main.tex"), sections] });
    renderApp({
      ...projectCommands(snapshot),
      // lattice-core's read_file refuses a folder with this text (tree.rs NOT_EDITABLE).
      read_project_file: (args) => {
        if (argPath(args) === "sections") throw new Error("This is a binary or unsupported file and cannot be opened in the source editor.");
        return "\\documentclass{article}";
      },
      stat_project_file: () => ({ exists: true, mtimeMs: 1 }),
    });
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame();
    // What Synara's embedded chat posts for a `sections/` link: the slash is dropped.
    postWindowMessage(frame.contentWindow, { type: "synara:open-file", filePath: "sections" });
    await waitFor(() => expect(queryProjectTreeItem("sections/")).toHaveAttribute("data-item-selected", "true"));
    expect(invokeCalls("read_project_file").map(([, args]) => argPath(args))).not.toContain("sections");
    expect(formatAppLogs()).not.toContain("binary or unsupported");
  });

  // The ask: a clicked link always does something, and says so when it cannot.
  it("hands a file outside the project to the backend and says when it cannot be opened", async () => {
    renderApp({
      ...projectCommands(),
      open_linked_file: (args) => {
        if (argPath(args).endsWith("gone.docx")) return { action: "missing" };
        throw new Error("No application is set to open this file.");
      },
    });
    await screen.findByRole("button", { name: "Switch project" });
    const { frame } = await openAgentFrame();
    postWindowMessage(frame.contentWindow, { type: "synara:open-file", filePath: "/tmp/forms/中期考核登记表-v4.docx" });
    await expectInvoked("open_linked_file", { path: "/tmp/forms/中期考核登记表-v4.docx", projectRoot: "/tmp/lattice-paper" });
    expect(await screen.findByText(/Could not open 中期考核登记表-v4\.docx\. No application is set/)).toBeInTheDocument();
    postWindowMessage(frame.contentWindow, { type: "synara:open-file", filePath: "/tmp/forms/gone.docx" });
    expect(await screen.findByText("gone.docx could not be found.")).toBeInTheDocument();
  });
});
