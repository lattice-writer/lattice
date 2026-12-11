import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { brokenLinks, headingSlugs, linkTargets } from "./check-doc-links.mjs";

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
        '<img src="images/gone.webp" alt="x" />',
        "`[code](not-a-link.md)`",
        "```",
        "[fenced](also-not.md)",
        "```",
      ].join("\n"),
    );
    expect(brokenLinks(root, ["docs"])).toEqual([
      { file: join("docs", "README.md"), target: "project-history-architecture.md", problem: "missing" },
      { file: join("docs", "README.md"), target: "adr/0001-history.md#nope", problem: "no heading #nope" },
      { file: join("docs", "README.md"), target: "images/gone.webp", problem: "missing" },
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
  it("reads HTML src, href and srcset attributes, as the READMEs' pictures use them", () => {
    const html = '<picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.webp 1x, docs/images/dark@2x.webp 2x" /><img src="docs/images/light.webp" alt="x" /></picture> <a href="docs/README.md#x">d</a> <img src="https://e.com/a.png">';
    expect(new Set(linkTargets(html))).toEqual(new Set(["docs/images/light.webp", "docs/images/dark.webp", "docs/images/dark@2x.webp", "docs/README.md#x"]));
  });
});
