// The question a project that arrives asking for shell escape puts to the writer: the two answers, closing the
// notice counting as Keep off, and the recent projects lattice-core is handed before any open.
import {
  buildResult, expectInvoked, invokeCalls, projectCommands, projectSnapshot, ROOT, setAutoBuildMode,
} from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import {
  dismissAppToast, getAppLogEntry, getAppToastOptions, getVisibleAppToastIds,
} from "../telemetry/app-log-store";

const { renderApp } = appHarness();

const TITLE = "Lattice paper asks to allow shell escape";
const question = () => getVisibleAppToastIds().find((id) => getAppLogEntry(id)?.title === TITLE);
const asked = () => waitFor(() => {
  expect(question()).toBeDefined();
  return question()!;
});

function openAsking(asksShellEscape = true) {
  setAutoBuildMode("manual");
  const snapshot = { ...projectSnapshot(), asksShellEscape };
  renderApp({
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
    expect(getAppToastOptions(id)?.primaryAction?.label).toBe("Allow on this computer");
    await act(async () => { await getAppToastOptions(id)!.primaryAction!.onClick(); });
    await expectInvoked("build_project", expect.objectContaining({ force: true, projectRoot: ROOT }));
    expect(answers()).toEqual([{ projectRoot: ROOT, allow: true }]);
  });

  it("keeps it off on the writer's click", async () => {
    openAsking();
    const id = await asked();
    expect(getAppToastOptions(id)?.secondaryAction?.label).toBe("Keep off");
    await act(async () => { await getAppToastOptions(id)!.secondaryAction!.onClick(); });
    expect(answers()).toEqual([{ projectRoot: ROOT, allow: false }]);
    // Opening builds on its own; only an allowed question forces another build.
    expect(invokeCalls("build_project", (args) => (args as { force: boolean }).force)).toEqual([]);
  });

  it("takes closing the notice as keeping it off", async () => {
    openAsking();
    const id = await asked();
    await act(async () => dismissAppToast(id));
    expect(answers()).toEqual([{ projectRoot: ROOT, allow: false }]);
  });

  it("asks nothing of a project that does not, and hands over the recent projects", async () => {
    localStorage.setItem("lattice.recent-projects.v1", JSON.stringify([{ name: "Old", path: "/Users/writer/old" }]));
    openAsking(false);
    await expectInvoked("initial_project", { recentProjects: ["/Users/writer/old"] });
    await screen.findByRole("button", { name: "Build" });
    expect(question()).toBeUndefined();
  });
});
