import { type Commands, refreshableProject, projectSnapshot, deferred, openPaper, papersList, expectInvoked, invokeCalls } from "./app-test-utils";
import { appHarness } from "./app-test-mount";
import { documentCanvas } from "./app-test-canvas";
import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

/** Formulas written twice in an imported Paper: repaired on entry, or from its menu. */
const { renderApp } = appHarness({ documentCanvas });

const ID = "2407.06438";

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

describe("paper formulas", () => {
  it("repairs on entry and re-reads the Paper in front", async () => {
    const repaired = deferred<boolean>();
    const paper = renderPaper({
      papers_awaiting_formula_repair: [ID],
      repair_paper_formulas_unasked: () => repaired.promise,
    });
    await openPaper("Formula paper");
    expect(await screen.findByRole("heading", { name: "Doubled body" })).toBeInTheDocument();
    await expectInvoked("repair_paper_formulas_unasked", { arxivId: ID });
    paper.rewrite();
    repaired.resolve(true);
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
  });

  it("fixes an edited Paper from its menu", async () => {
    const paper = renderPaper({
      can_fix_paper_formulas: true,
      fix_paper_formulas: () => { paper.rewrite(); return []; },
    });
    await openPaper("Formula paper");
    expect(await screen.findByRole("heading", { name: "Doubled body" })).toBeInTheDocument();
    fireEvent.contextMenu(await (await papersList()).findByTitle("Formula paper"));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Fix formulas" }));
    expect(await screen.findByRole("heading", { name: "Repaired body" })).toBeInTheDocument();
    expect(invokeCalls("fix_paper_formulas")).toHaveLength(1);
  });
});
