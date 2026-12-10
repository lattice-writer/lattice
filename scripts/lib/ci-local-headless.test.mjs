// Intent: LATT-111 split-ci-local: --windowed runs only on a tree --headless passed, on the binary it built.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { fileDigest, readRecord, recordFile, windowedAllowed, writeRecord } from "./ci-local-headless.mjs";

const TRAILER = "CI-local: macos 0123456789ab rust gpui e2e=smoke+pdf";
let dir;
let env;
beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "ci-local-headless-"));
  env = { LATTICE_GPUI_BUILD_DIR: dir };
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

describe("headless record", () => {
  it("is keyed by tree and reads back what was written", () => {
    const record = { tree: "0123456789ab", head: "f".repeat(40), trailer: TRAILER, binary: "d".repeat(64) };
    writeRecord(record, env);
    expect(recordFile("0123456789ab", env)).toBe(path.join(dir, "ci-local-headless", "0123456789ab.json"));
    expect(readRecord("0123456789ab", env)).toEqual(record);
    expect(readRecord("ba9876543210", env)).toBeNull();
  });

  it("digests a binary and reports a missing one as null", async () => {
    const binary = path.join(dir, "lattice-gpui");
    writeFileSync(binary, "abc");
    // sha256("abc")
    expect(await fileDigest(binary)).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    expect(await fileDigest(path.join(dir, "nope"))).toBeNull();
  });
});

describe("windowedAllowed", () => {
  const record = { trailer: TRAILER, binary: "a".repeat(64) };
  const base = { record, tree: "0123456789ab", trailer: TRAILER, binary: "a".repeat(64), needsBinary: true };

  it("allows a recorded tree with the binary it built", () => {
    expect(windowedAllowed(base)).toEqual({ ok: true });
  });
  it("refuses a tree with no headless record", () => {
    expect(windowedAllowed({ ...base, record: null }).reason).toMatch(/no headless pass is recorded for tree 0123456789ab/);
  });
  it("refuses a record made for other stages or modules", () => {
    expect(windowedAllowed({ ...base, trailer: "CI-local: macos 0123456789ab rust gpui e2e=full" }).reason).toMatch(/same options/);
  });
  it("refuses a binary another build replaced, or none", () => {
    expect(windowedAllowed({ ...base, binary: "b".repeat(64) }).reason).toMatch(/not the binary/);
    expect(windowedAllowed({ ...base, binary: null }).reason).toMatch(/missing/);
  });
  it("does not ask for a binary when the change runs no GPUI e2e", () => {
    expect(windowedAllowed({ ...base, binary: null, needsBinary: false }).ok).toBe(true);
  });
});
