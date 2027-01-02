import { type Commands, refreshableProject, projectSnapshot, deferred, openPaper, expectInvoked, invokeCalls, visualEditorOf, chooseProjectMenuItem, openTreeFile, chooseLayoutPreset, findElement, waitForSelectedTab, pause, ROOT } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { documentCanvas } from "./app-test-canvas";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

/** Formulas written twice in an imported Paper, repaired on entry. */
const { renderApp } = appHarness({ documentCanvas });

const ID = "2407.06438";
const NOTED = "2103.00020";
const path = (arxivId: string) => `.research/papers/${arxivId}/paper.md`;
const note = (arxivId: string) => ({
  id: "n", path: path(arxivId), from: 2, to: 9, quote: "Doubled", body: "Keep", authorId: "a", authorName: "A",
  createdAt: "1", updatedAt: "1", replies: [],
});

function renderPaper(commands: Commands) {
  let text = "# Doubled body";
  renderApp({
    ...refreshableProject(projectSnapshot(), "\\documentclass{main}"),
    list_papers: () => [{ arxivId: ID, title: "Formula paper", hasFullText: true }],
    read_paper: () => text,
    ...commands,
  });
  return { rewrite: () => { text = "# Repaired body"; } };
}

async function typeIntoPaper() {
  await openPaper("Formula paper");
  await screen.findByRole("heading", { name: "Doubled body" });
  const editor = visualEditorOf(await screen.findByRole("textbox", { name: "Markdown document editor" }));
  act(() => editor.commands.insertContentAt(editor.state.doc.content.size, " typed"));
}

const repairs = () => invokeCalls("repair_paper_formulas_unasked").map(([, args]) => (args as { arxivId: string }).arxivId);

describe("paper formulas", () => {
  it("repairs a Paper on screen only once it is left and its save has landed", async () => {
    const scan = deferred<string[]>();
    const written = deferred<void>();
    renderPaper({
      papers_awaiting_formula_repair: () => scan.promise,
      repair_paper_formulas_unasked: true,
      write_project_file: () => written.promise,
    });
    await typeIntoPaper();
    scan.resolve([ID, "other"]);
    await waitFor(() => expect(repairs()).toEqual(["other"]));
    // The switch itself waits for the save, so the Paper stays on screen until it lands.
    const left = openTreeFile("main.tex");
    await waitFor(() => expect(invokeCalls("write_project_file")).toHaveLength(1));
    await pause(50);
    expect(repairs()).toEqual(["other"]);
    written.resolve();
    await left;
    await waitFor(() => expect(repairs()).toEqual(["other", ID]));
  });

  it("reads the copy beside the notes again when the repair overtook it", async () => {
    const beside = deferred<string>();
    const scan = deferred<string[]>();
    let reads = 0;
    renderPaper({
      papers_awaiting_formula_repair: () => scan.promise,
      repair_paper_formulas_unasked: true,
      // The second read is the read-only copy's, on its way as the repair lands.
      read_paper: () => [() => "# Doubled body", () => beside.promise][reads++]?.() ?? "# Repaired body",
    });
    await openPaper("Formula paper");
    await screen.findByRole("heading", { name: "Doubled body" });
    await chooseLayoutPreset("Reading");
    scan.resolve([ID]);
    fireEvent.pointerDown(await findElement(".trellis-snapshot"), { button: 0 });
    await waitForSelectedTab("main.tex");
    await waitFor(() => expect(reads).toBe(2));
    await expectInvoked("repair_paper_formulas_unasked", { arxivId: ID, projectRoot: ROOT });
    await act(async () => beside.resolve("# Doubled body"));
    const copy = await findElement(".trellis-paper-snapshot");
    await waitFor(() => expect(copy).toHaveTextContent("Repaired body"));
  });

  it("opens a Paper under repair only once it is written", async () => {
    const repaired = deferred<boolean>();
    const paper = renderPaper({
      papers_awaiting_formula_repair: [ID],
      repair_paper_formulas_unasked: () => repaired.promise,
    });
    await expectInvoked("repair_paper_formulas_unasked", { arxivId: ID, projectRoot: ROOT });
    await openPaper("Formula paper");
    await pause(50);
    expect(invokeCalls("read_paper")).toHaveLength(0);
    paper.rewrite();
    repaired.resolve(true);
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
  });

  it("leaves a Paper on screen or annotated since the scan, and tries the others after a failure", async () => {
    const scan = deferred<string[]>();
    renderPaper({
      papers_awaiting_formula_repair: () => scan.promise,
      repair_paper_formulas_unasked: (args) => {
        if ((args as { arxivId: string }).arxivId === "fails") throw new Error("Permission denied");
        return false;
      },
      list_annotations: { annotations: [note(NOTED)], rounds: [] },
    });
    await openPaper("Formula paper");
    await screen.findByRole("heading", { name: "Doubled body" });
    scan.resolve(["fails", NOTED, ID, "last"]);
    await waitFor(() => expect(repairs()).toContain("last"));
    expect(repairs()).toEqual(["fails", "last"]);
  });

  it("asks nothing more for a project left since its scan", async () => {
    const scan = deferred<string[]>();
    let scanned = false;
    renderPaper({
      papers_awaiting_formula_repair: () => {
        if (scanned) return [];
        scanned = true;
        return scan.promise;
      },
      open_tutorial_project: () => projectSnapshot({ root: "/tmp/next-project", name: "Next project" }),
    });
    await expectInvoked("papers_awaiting_formula_repair", { projectRoot: ROOT });
    await chooseProjectMenuItem("Guided tutorial");
    await expectInvoked("papers_awaiting_formula_repair", { projectRoot: "/tmp/next-project" });
    scan.resolve([ID]);
    await pause(50);
    expect(repairs()).toEqual([]);
  });

  it("reads again what was read before the repair rewrote the Paper", async () => {
    const scan = deferred<string[]>();
    const first = deferred<string>();
    let reads = 0;
    renderPaper({
      papers_awaiting_formula_repair: () => scan.promise,
      repair_paper_formulas_unasked: true,
      // Opened for the first time: this read is on its way when the repair lands.
      read_paper: () => (++reads === 1 ? first.promise : "# Repaired body"),
    });
    await openPaper("Formula paper");
    await waitFor(() => expect(reads).toBe(1));
    scan.resolve([ID]);
    await expectInvoked("repair_paper_formulas_unasked", { arxivId: ID, projectRoot: ROOT });
    await act(async () => first.resolve("# Doubled body"));
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Doubled body" })).toBeNull();
  });
});
