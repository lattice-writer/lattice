import assert from "node:assert/strict";
import test from "node:test";
import { isMutationRoute, matchesRoutePrefix } from "./route-match.mjs";

test("matches a prefix the way Vite's connect router does", () => {
  for (const [path, prefix] of [
    ["/__slides", "/__slides"],
    ["/__slides/", "/__slides"],
    ["/__slides/a/b", "/__slides"],
    ["/__Slides/x", "/__slides"],
    ["/__NOTES", "/__notes"],
    ["/__notes.", "/__notes"],
    ["/__notes.json", "/__notes"],
    ["/__lattice/Rename-Asset", "/__lattice/rename-asset"],
  ]) {
    assert.equal(matchesRoutePrefix(path, prefix), true, path);
  }
});

test("does not match a longer sibling segment or another route", () => {
  for (const [path, prefix] of [
    ["/__slidesx", "/__slides"],
    ["/__slides-old/a", "/__slides"],
    ["/__note", "/__notes"],
    ["/x/__slides", "/__slides"],
    ["/", "/__slides"],
  ]) {
    assert.equal(matchesRoutePrefix(path, prefix), false, path);
  }
});

test("the read-only gate covers every spelling of each write route", () => {
  for (const path of ["/__Slides/x/y", "/__NOTES", "/__comments.", "/__Assets/a", "/__EDIT", "/__design/", "/__Folders", "/__lattice/rename-asset"]) {
    assert.equal(isMutationRoute(path), true, path);
  }
  for (const path of ["/", "/__slidesx", "/__update-check", "/slides"]) {
    assert.equal(isMutationRoute(path), false, path);
  }
});
