// The question a project that arrives asking for shell escape puts to the writer: the two answers, closing the
// notice counting as Keep off, and the recent projects lattice-core is handed before any open. Each answer names
// the project it was asked about, and both the question and the switch hold through a failure.
import {
  buildResult, expectInvoked, expectNotification, invokeCalls, projectCommands, projectSnapshot, ROOT,
  setAutoBuildMode, waitForBuildIdle,
} from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  dismissAppToast, getAppLogEntry, getAppToastOptions, getVisibleAppToastIds,
} from "../telemetry/app-log-store";

import { settingsDialog } from "./app-test-settings";

const { renderApp } = appHarness({ settingsDialog });

const TITLE = "Lattice paper asks to allow shell escape";
const question = () => getVisibleAppToastIds().find((id) => getAppLogEntry(id)?.title === TITLE);
const asked = () => waitFor(() => {
  expect(question()).toBeDefined();
  return question()!;
});

function openAsking(asksShellEscape = true, commands = {}) {
  setAutoBuildMode("manual");
  const snapshot = { ...projectSnapshot(), asksShellEscape };
  renderApp({
    ...commands,
    ...projectCommands(snapshot),
    build_project: buildResult(),
    answer_shell_escape: (args) => ({
      ...snapshot.manifest, trusted: (args as { allow: boolean }).allow,
    }),
  });
}

const answers = () => invokeCalls("answer_shell_escape").map((call) => call[1]);

describe("a project that asks to allow shell escape", () => {
  it("allows it on the writer's click and builds again with it", async () => {
    openAsking();
    const id = await asked();
    expect(getAppToastOptions(id)?.secondaryAction?.label).toBe("Allow on this computer");
    await act(async () => { await getAppToastOptions(id)!.secondaryAction!.onClick(); });
    await expectInvoked("build_project", expect.objectContaining({ force: true, projectRoot: ROOT }));
    expect(answers()).toEqual([{ projectRoot: ROOT, projectId: "paper-id", allow: true }]);
  });

  it("leads with keeping it off", async () => {
    openAsking();
    const id = await asked();
    expect(getAppToastOptions(id)?.primaryAction?.label).toBe("Keep off");
    await act(async () => { await getAppToastOptions(id)!.primaryAction!.onClick(); });
    expect(answers()).toEqual([{ projectRoot: ROOT, projectId: "paper-id", allow: false }]);
    // Opening builds on its own; only an allowed question forces another build.
    expect(invokeCalls("build_project", (args) => (args as { force: boolean }).force)).toEqual([]);
  });

  it("takes closing the notice as keeping it off", async () => {
    openAsking();
    const id = await asked();
    await act(async () => dismissAppToast(id));
    expect(answers()).toEqual([{ projectRoot: ROOT, projectId: "paper-id", allow: false }]);
  });

  it("asks nothing of a project that does not, and hands over the recent projects", async () => {
    localStorage.setItem("lattice.recent-projects.v1", JSON.stringify([{ name: "Old", path: "/Users/writer/old" }]));
    openAsking(false);
    await expectInvoked("initial_project", { recentProjects: ["/Users/writer/old"] });
    await screen.findByRole("button", { name: "Build" });
    expect(question()).toBeUndefined();
  });

  it("still takes the answer after a switch to another project fails", async () => {
    localStorage.setItem("lattice.recent-projects.v1", JSON.stringify([
      { name: "Lattice paper", path: ROOT }, { name: "Notes", path: "/tmp/notes" },
    ]));
    openAsking(true, {
      project_shown_elsewhere: false,
      open_project: () => { throw new Error("That folder cannot be read."); },
    });
    const id = await asked();
    await waitForBuildIdle();
    const title = screen.getByRole("button", { name: "Switch project" });
    fireEvent.pointerDown(title, { button: 0, pointerType: "mouse" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Open Notes in this window" }));
    await expectNotification(/That folder cannot be read/);
    await act(async () => { await getAppToastOptions(id)!.secondaryAction!.onClick(); });
    await expectInvoked("build_project", expect.objectContaining({ force: true, projectRoot: ROOT }));
  });

  it("shows shell escape off when turning it off holds but the project file cannot be written", async () => {
    setAutoBuildMode("manual");
    const trusted = projectSnapshot({ trusted: true });
    let turnedOff = false;
    renderApp({
      ...projectCommands(trusted),
      build_project: buildResult(),
      refresh_project: () => (turnedOff ? projectSnapshot() : trusted),
      update_project_manifest: () => {
        turnedOff = true;
        throw new Error("Could not write project.json.");
      },
    });
    await screen.findByRole("button", { name: "Build" });
    fireEvent.keyDown(window, { key: ",", metaKey: true });
    fireEvent.change(await screen.findByRole("searchbox", { name: "Search settings" }), {
      target: { value: "shell escape" },
    });
    fireEvent.keyDown(screen.getByRole("searchbox", { name: "Search settings" }), { key: "Enter" });
    const control = await screen.findByRole("switch", { name: "Allow shell escape" });
    expect(control).toBeChecked();
    fireEvent.click(control);
    await expectNotification(/Could not write project\.json/);
    expect(screen.getByRole("switch", { name: "Allow shell escape" })).not.toBeChecked();
    expect(invokeCalls("update_project_manifest").map((call) => call[1]))
      .toEqual([{ trusted: false, shownProject: "paper-id" }]);
  });
});
