import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { brokenLinks, headingSlugs, linkTargets } from "./check-doc-links.mjs";

// Intent: the documentation-link check the 0.30 cleanup asked for, after docs moved into docs/adr/.
describe("brokenLinks", () => {
  it("flags a link to a moved-away file and a missing heading, and accepts the rest", () => {
    const root = mkdtempSync(join(tmpdir(), "doclinks-"));
    mkdirSync(join(root, "docs", "adr"), { recursive: true });
    writeFileSync(join(root, "docs", "adr", "0001-history.md"), "# History\n\n## Why it works\n");
    writeFileSync(
      join(root, "docs", "README.md"),
      [
        "[moved](adr/0001-history.md)",
        "[heading](adr/0001-history.md#why-it-works)",
        "[old path](project-history-architecture.md)",
        "[bad heading](adr/0001-history.md#nope)",
        "[web](https://example.com/x.md)",
        "`[code](not-a-link.md)`",
        "```",
        "[fenced](also-not.md)",
        "```",
      ].join("\n"),
    );
    expect(brokenLinks(root, ["docs"])).toEqual([
      { file: join("docs", "README.md"), target: "project-history-architecture.md", problem: "missing" },
      { file: join("docs", "README.md"), target: "adr/0001-history.md#nope", problem: "no heading #nope" },
    ]);
  });
});

describe("headingSlugs and linkTargets", () => {
  it("slugs headings as GitHub does, numbering repeats", () => {
    expect([...headingSlugs("## 1a. The native app (`gpui/`)\n## Notes\n## Notes\n")]).toEqual(["1a-the-native-app-gpui", "notes", "notes-1"]);
  });
  it("keeps relative targets only", () => {
    expect(linkTargets("[a](x.md) ![i](img/p.png) [w](http://h) [m](mailto:a@b)")).toEqual(["x.md", "img/p.png"]);
  });
});
