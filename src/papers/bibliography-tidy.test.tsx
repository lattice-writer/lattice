import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { BibliographyAudit } from "./bibliography-audit";

const repair = { path: "refs.bib", key: "doe2027", line: 1, fault: "code", before: "\\$x\\$", after: "{$x$}" };

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => ({ entries: [], issues: [], titleRepairs: [repair] })) }));
vi.mock("./bibliography-audit-storage", () => ({ loadAuditReport: vi.fn(async () => new Map()), saveAuditReport: vi.fn(async () => {}) }));
afterEach(cleanup);

it("writes a title repair only when asked, and takes it back with Undo", async () => {
  const onSetTitle = vi.fn(async () => "@misc{doe2027}");
  render(<BibliographyAudit open projectRoot="/project" onClose={() => {}} onPrepare={async () => true} onApply={async () => {}} onSetTitle={onSetTitle} />);
  const fix = await screen.findByRole("button", { name: "Fix title" });
  expect(onSetTitle).not.toHaveBeenCalled();
  fireEvent.click(fix);
  fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
  await screen.findByRole("button", { name: "Fix title" });
  expect(onSetTitle.mock.calls).toEqual([
    ["refs.bib", "doe2027", "\\$x\\$", "{$x$}"],
    ["refs.bib", "doe2027", "{$x$}", "\\$x\\$"],
  ]);
});
