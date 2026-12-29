import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { resolveSelectionModule, transformOpenSlideTextSelection } from "./slide-selection-patch.mjs";

const root = fileURLToPath(new URL(".", import.meta.url));
const ID = "/runtime/node_modules/@open-slide/core/src/app/components/inspector/inline-text-editor.tsx?v=1";

// The ask: text selected while editing a slide is the PDF's rounded block. Read
// from the pinned upstream editor, so an upgrade that moves it fails here.
test("the pinned inline editor draws the selection shape and takes it down with the session", () => {
  const spec = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).dependencies["@open-slide/core"];
  const source = execFileSync(
    "tar",
    ["-xzOf", path.join(root, spec.replace(/^file:/, "")), "package/src/app/components/inspector/inline-text-editor.tsx"],
    { encoding: "utf8" },
  );
  const patched = transformOpenSlideTextSelection(source, ID);
  assert.match(patched, /const stopLatticeSelection = drawSlideSelection\(anchor, layerRef\.current\);/);
  assert.match(patched, /styleEl\.remove\(\);\n\s+stopLatticeSelection\(\);/);
  for (const [, id] of patched.matchAll(/from "(virtual:lattice[^"]+)"/g)) assert.ok(existsSync(resolveSelectionModule(id)), id);
});

test("every module the page script imports resolves to a file", () => {
  const script = readFileSync(path.join(root, "slide-selection.mjs"), "utf8");
  const ids = [...script.matchAll(/from "(virtual:[^"]+)"/g)].map((match) => match[1]);
  assert.equal(ids.length, 2);
  for (const id of ids) assert.ok(existsSync(resolveSelectionModule(id)), id);
});
