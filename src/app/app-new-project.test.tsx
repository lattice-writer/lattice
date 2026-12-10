// The harness's module mocks register as it loads: import it before anything it mocks.
import { buildResult, expectInvoked, projectCommands, projectSnapshot } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { documentCanvas } from "./app-test-canvas";
import { open } from "@tauri-apps/plugin-dialog";
import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const { renderApp } = appHarness({ documentCanvas });

// A project created from the welcome screen, on into its editor.
describe("welcome screen", () => {
  it("starts the first build as soon as a new project opens", async () => {
    const snapshot = projectSnapshot({ root: "/tmp/research/New paper", projectId: "new-paper-id", name: "New paper" });
    vi.mocked(open).mockResolvedValue("/tmp/research");
    renderApp({
      ...projectCommands(null), create_project: snapshot, build_project: buildResult(),
      // Creation no longer binds a window; the caller places the project.
      open_project: snapshot,
    });
    fireEvent.click(await screen.findByRole("button", { name: /new project/i }));
    fireEvent.change(await screen.findByLabelText("Project name"), { target: { value: "New paper" } });
    fireEvent.keyDown(screen.getByRole("combobox", { name: "Venue template" }), { key: "ArrowDown" });
    fireEvent.click(screen.getByRole("option", { name: "ICML 2026 (preprint)" }));
    fireEvent.click(screen.getByRole("button", { name: "Choose location" }));
    await expectInvoked("create_project", { parent: "/tmp/research", name: "New paper", venue: "icml" });
    await expectInvoked("build_project", expect.objectContaining({ force: false, projectRoot: "/tmp/research/New paper" }));
    expect(await screen.findByRole("button", { name: "Switch project" })).toHaveTextContent("New paper");
    expect(await screen.findByLabelText("Editor status", {}, { timeout: 20_000 })).toBeInTheDocument();
  }, 30_000);
});
