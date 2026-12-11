import { describe, expect, it } from "vitest";
import { UPSTREAM_ROOT, findUnusedUpstream } from "./upstream-licenses.mjs";

describe("findUnusedUpstream", () => {
  const ids = ["crates/foo@1.0.1", "crates/typst-assets@0.15.1", "npm/@scope/bar@2.0.0", "npm/baz@3.0.0"];
  const nothing = { used: new Set(), carriedOver: "", handWritten: "" };

  it("flags every text no scanned package, runtime section or hand-written notice names", () => {
    expect(findUnusedUpstream(ids, nothing)).toEqual(ids);
  });

  it("keeps a text a scanned package uses", () => {
    const used = new Set(["crates/foo@1.0.1", "npm/baz@3.0.0"]);
    expect(findUnusedUpstream(ids, { ...nothing, used })).toEqual(["crates/typst-assets@0.15.1", "npm/@scope/bar@2.0.0"]);
  });

  it("keeps an npm text a carried-over runtime section lists, but not a crate's", () => {
    const carriedOver = "- `@scope/bar@2.0.0` (sidecar) — declared MIT\n- `foo@1.0.1` (sidecar) — declared MIT";
    expect(findUnusedUpstream(ids, { ...nothing, carriedOver })).toEqual(["crates/foo@1.0.1", "crates/typst-assets@0.15.1", "npm/baz@3.0.0"]);
  });

  it("keeps a text whose folder the hand-written notices name", () => {
    const handWritten = `The crate's NOTICE is copied verbatim to \`${UPSTREAM_ROOT}/crates/typst-assets@0.15.1/NOTICE\`.`;
    expect(findUnusedUpstream(ids, { ...nothing, handWritten })).not.toContain("crates/typst-assets@0.15.1");
  });

  it("does not count a hand-written mention of the package without its folder", () => {
    const handWritten = "Bundled fonts (`typst-assets` 0.15.1, compiled into the helper).";
    expect(findUnusedUpstream(ids, { ...nothing, handWritten })).toContain("crates/typst-assets@0.15.1");
  });

  it("does not count a folder whose version only starts with the text's version", () => {
    const handWritten = `Its license text is at \`${UPSTREAM_ROOT}/crates/foo@1.0.10/LICENSE\`.`;
    expect(findUnusedUpstream(ids, { ...nothing, handWritten })).toContain("crates/foo@1.0.1");
  });
});
