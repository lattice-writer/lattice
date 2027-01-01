import { type Commands, refreshableProject, projectSnapshot, deferred, openPaper, papersList, expectInvoked, invokeCalls, visualEditorOf, chooseProjectMenuItem, pause, ROOT } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { documentCanvas } from "./app-test-canvas";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

/** Formulas written twice in an imported Paper: repaired on entry, or from its menu. */
const { renderApp } = appHarness({ documentCanvas });

const ID = "2407.06438";
const NOTED = "2103.00020";
const path = (arxivId: string) => `.research/papers/${arxivId}/paper.md`;
const note = (arxivId: string) => ({
  id: "n", path: path(arxivId), from: 2, to: 9, quote: "Doubled", body: "Keep", authorId: "a", authorName: "A",
  createdAt: "1", updatedAt: "1",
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

async function openRowMenu() {
  fireEvent.contextMenu(await (await papersList()).findByTitle("Formula paper"));
}

const repairs = () => invokeCalls("repair_paper_formulas_unasked").map(([, args]) => (args as { arxivId: string }).arxivId);

describe("paper formulas", () => {
  it("repairs on entry and re-reads the Paper in front", async () => {
    const repaired = deferred<boolean>();
    const paper = renderPaper({
      papers_awaiting_formula_repair: [ID],
      repair_paper_formulas_unasked: () => repaired.promise,
    });
    await openPaper("Formula paper");
    expect(await screen.findByRole("heading", { name: "Doubled body" })).toBeInTheDocument();
    await expectInvoked("repair_paper_formulas_unasked", { arxivId: ID, projectRoot: ROOT });
    paper.rewrite();
    repaired.resolve(true);
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
  });

  it("leaves a Paper edited or annotated since the scan, and tries the others after a failure", async () => {
    const scan = deferred<string[]>();
    renderPaper({
      papers_awaiting_formula_repair: () => scan.promise,
      repair_paper_formulas_unasked: (args) => {
        if ((args as { arxivId: string }).arxivId === "fails") throw new Error("Permission denied");
        return false;
      },
      list_annotations: { annotations: [note(NOTED)], rounds: [] },
      write_project_file: () => new Promise(() => {}),
    });
    await typeIntoPaper();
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

  it("saves edits before fixing from the menu, and moves the notes held here", async () => {
    const order: string[] = [];
    const paper = renderPaper({
      can_fix_paper_formulas: true,
      list_annotations: { annotations: [note(ID)], rounds: [] },
      write_project_file: () => { order.push("write"); },
      fix_paper_formulas: () => {
        order.push("fix");
        paper.rewrite();
        return [{ id: "n", from: 2, to: 10, quote: "Repaired", prefix: "# ", suffix: " body" }];
      },
    });
    await typeIntoPaper();
    await openRowMenu();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Fix formulas" }));
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
    expect(order.slice(0, 2)).toEqual(["write", "fix"]);
    await expectInvoked("fix_paper_formulas", { arxivId: ID, projectRoot: ROOT });
    await expectInvoked("save_annotations", expect.objectContaining({
      annotations: [expect.objectContaining({ id: "n", quote: "Repaired", to: 10 })],
    }));
  });

  it("offers no fix for a Paper with nothing to fix", async () => {
    renderPaper({ can_fix_paper_formulas: false });
    await openRowMenu();
    await expectInvoked("can_fix_paper_formulas", { arxivId: ID });
    expect(screen.queryByRole("menuitem", { name: "Fix formulas" })).toBeNull();
  });
});
