// The harness's module mocks register as it loads: import it before anything it mocks.
import { expectInvoked, notesSnapshot, projectCommands, setAutoBuildMode } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { documentCanvas } from "./app-test-canvas";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

const { renderApp } = appHarness({ documentCanvas });

// The project title menu's keys.
describe("project switcher keys", () => {
  it("opens New project with ⇧⌘N, the project switcher's New project key", async () => {
    renderApp(projectCommands());
    await screen.findByRole("button", { name: "Switch project" });
    fireEvent.keyDown(window, { key: "n", metaKey: true, shiftKey: true });
    expect(await screen.findByRole("heading", { name: "Create a research project" })).toBeInTheDocument();
  });

  it("lists eight other projects in the switcher, then finds the rest from it", async () => {
    setAutoBuildMode("manual");
    const notes = notesSnapshot();
    localStorage.setItem("lattice.recent-projects.v1", JSON.stringify([
      { name: "Notes", path: notes.root },
      ...Array.from({ length: 12 }, (_, index) => ({ name: `Paper ${index}`, path: `/tmp/paper-${index}` })),
    ]));
    renderApp({
      ...projectCommands(notes, "# Private draft"),
      open_project_window: () => ({ label: "project-1", focusedExisting: false }),
      recent_project_states: (args) => (args as { paths: string[] }).paths.map((path) => ({ missing: false, overleaf: path === "/tmp/paper-10" })),
    });
    fireEvent.pointerDown(await screen.findByRole("button", { name: "Switch project" }), { button: 0 });
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByRole("menuitem", { name: "Paper 7" })).toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: "Paper 8" })).not.toBeInTheDocument();
    fireEvent.click(within(menu).getByRole("menuitem", { name: "All recent projects…" }));
    fireEvent.change(await screen.findByRole("searchbox", { name: "Search recent projects" }), { target: { value: "paper 10" } });
    const found = await screen.findByRole("option", { name: "Paper 10" });
    await waitFor(() => expect(found).toHaveTextContent("Overleaf"));
    expect(screen.queryByRole("option", { name: "Notes" })).not.toBeInTheDocument();
    fireEvent.click(found);
    await expectInvoked("open_project_window", { path: "/tmp/paper-10" });
  });
});
