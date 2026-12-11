// @vitest-environment node
// Intent: pnpm ci:local --windowed --from accepts another Mac's handover folder only for the same tree, a clean
// worktree, the same trailer, rustc and target triple, and the same three binaries (the captain's brief for LATT-199 part 1).
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { BINARIES, handoverAllowed, handoverDigests, handoverRecordFile, installHandover, readHandover, writeHandover } from "./ci-local-handover.mjs";

const TREE = "0123456789abcdef0123456789abcdef01234567";
const OTHER_TREE = "fedcba9876543210fedcba9876543210fedcba98";
const TRAILER = "CI-local: macos 0123456789ab rust gpui e2e=smoke+pdf";
const D = { gpui: "a".repeat(64), typst: "b".repeat(64), bridge: "d".repeat(64) };
// Agrees with TREE in the 12 digits the trailer names and differs after them.
const SAME_PREFIX_TREE = `${TREE.slice(0, 12)}${"0".repeat(28)}`;
const record = { version: 1, tree: TREE, trailer: TRAILER, stages: [{ name: "gpui-build", state: "passed" }], rustc: "rustc 1.95.0 (abc 2026-01-01)", triple: "aarch64-apple-darwin", gpui: D.gpui, typst: D.typst, bridge: D.bridge };
const local = { tree: TREE, clean: true, trailer: TRAILER, rustc: record.rustc, triple: record.triple };

// Every way each input can differ, tried in every combination.
const AXES = {
  record: ["valid", "unreadable"],
  tree: ["same", "other", "same-first-12"],
  clean: ["clean", "dirty"],
  trailer: ["same", "other"],
  rustc: ["same", "other"],
  triple: ["same", "other"],
  gpui: ["same", "other", "absent-in-folder", "absent-in-record"],
  typst: ["same", "other", "absent-in-folder", "absent-in-record"],
  bridge: ["same", "other", "absent-in-folder", "absent-in-record"],
  needsBinary: [true, false],
};

function* combinations(axes, keys = Object.keys(axes), chosen = {}) {
  if (!keys.length) {
    yield chosen;
    return;
  }
  const [key, ...rest] = keys;
  for (const value of axes[key]) yield* combinations(axes, rest, { ...chosen, [key]: value });
}

function inputsFor(c) {
  const digest = (key) => ({ same: D[key], other: "c".repeat(64), "absent-in-folder": null, "absent-in-record": D[key] })[c[key]];
  return {
    record: c.record === "unreadable" ? null : { ...record, tree: { same: TREE, other: OTHER_TREE, "same-first-12": SAME_PREFIX_TREE }[c.tree], gpui: c.gpui === "absent-in-record" ? null : record.gpui, typst: c.typst === "absent-in-record" ? null : record.typst, bridge: c.bridge === "absent-in-record" ? null : record.bridge, trailer: c.trailer === "same" ? TRAILER : "CI-local: other", rustc: c.rustc === "same" ? local.rustc : "rustc 1.94.0", triple: c.triple === "same" ? local.triple : "x86_64-apple-darwin" },
    local: { ...local, clean: c.clean === "clean" },
    digests: { gpui: digest("gpui"), typst: digest("typst"), bridge: digest("bridge") },
    needsBinary: c.needsBinary,
  };
}

// The rule, written from the brief and not from the function under test.
function expected(c) {
  const binaryOk = (key) => c[key] === "same";
  const failing = [
    ["record", c.record !== "valid"],
    ["tree", c.tree !== "same"],
    ["clean", c.clean !== "clean"],
    ["trailer", c.trailer !== "same"],
    ["rustc", c.rustc !== "same"],
    ["triple", c.triple !== "same"],
    ["gpui", c.needsBinary && !binaryOk("gpui")],
    ["typst", c.needsBinary && !binaryOk("typst")],
    ["bridge", c.needsBinary && !binaryOk("bridge")],
  ]
    .filter(([, bad]) => bad)
    .map(([field]) => field);
  return failing;
}

describe("handoverAllowed, every combination", () => {
  const cases = [...combinations(AXES)];

  it("covers every combination of the ten inputs", () => {
    expect(cases).toHaveLength(2 * 3 * 2 * 2 * 2 * 2 * 4 * 4 * 4 * 2);
  });

  it("accepts exactly the combinations where nothing differs, and names a field that differs otherwise", () => {
    let accepted = 0;
    for (const c of cases) {
      const failing = expected(c);
      const verdict = handoverAllowed(inputsFor(c));
      const label = JSON.stringify(c);
      expect({ label, ok: verdict.ok }).toEqual({ label, ok: failing.length === 0 });
      if (verdict.ok) accepted += 1;
      else expect({ label, field: failing.includes(verdict.field) }).toEqual({ label, field: true });
    }
    // All six identity fields match, and either the three digests match (one
    // combination) or no binary runs, so their 4 x 4 x 4 states do not matter.
    expect(accepted).toBe(1 + 4 * 4 * 4);
  });
});

describe("the folder on disk", () => {
  let dir;
  beforeEach(() => {
    dir = mkdtempSync(path.join(tmpdir(), "ci-local-handover-"));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  async function written() {
    const built = path.join(dir, "built");
    mkdirSync(built);
    writeFileSync(path.join(built, "lattice-gpui"), "gpui-binary");
    writeFileSync(path.join(built, "lattice-typst"), "typst-binary");
    writeFileSync(path.join(built, "lattice-mcp-bridge"), "bridge-binary");
    const rest = { tree: record.tree, trailer: record.trailer, stages: record.stages, rustc: record.rustc, triple: record.triple };
    const folder = await writeHandover({ dir: path.join(dir, "handover", "0123456789ab"), from: built, record: rest });
    return folder;
  }

  it("records the digests of the copied binaries and installs them again byte for byte", async () => {
    const folder = await written();
    const stored = readHandover(folder);
    expect(stored.gpui).toBe("da881f0b1309d023c3ee0cb0b210e2f96d8d8732962265515b44be1f79d33fd4"); // sha256 of "gpui-binary"
    expect(stored).toMatchObject({ version: 1, tree: TREE, trailer: TRAILER, rustc: record.rustc, triple: record.triple });
    const digests = await handoverDigests(folder);
    expect(digests).toEqual({ gpui: stored.gpui, typst: stored.typst, bridge: stored.bridge });
    expect(handoverAllowed({ record: stored, local, digests, needsBinary: true })).toEqual({ ok: true });
    const dest = path.join(dir, "install", "release");
    await installHandover({ dir: folder, record: stored, dest });
    for (const name of BINARIES) expect(readFileSync(path.join(dest, name), "utf8")).toBe({ "lattice-gpui": "gpui-binary", "lattice-typst": "typst-binary", "lattice-mcp-bridge": "bridge-binary" }[name]);
  });

  it("refuses a binary edited after the record was written, before and while installing", async () => {
    const folder = await written();
    const stored = readHandover(folder);
    writeFileSync(path.join(folder, "bin", "lattice-gpui"), "tampered");
    const verdict = handoverAllowed({ record: stored, local, digests: await handoverDigests(folder), needsBinary: true });
    expect(verdict).toMatchObject({ ok: false, field: "gpui" });
    // The check passed on an earlier read and the file changed since: the copy's own digest catches it.
    const dest = path.join(dir, "install", "release");
    await expect(installHandover({ dir: folder, record: stored, dest })).rejects.toThrow(/lattice-gpui changed while being installed/);
    expect(() => readFileSync(path.join(dest, "lattice-gpui"))).toThrow();
  });

  it("keeps only the newest tree's folder", async () => {
    const built = path.join(dir, "built");
    mkdirSync(built);
    for (const name of BINARIES) writeFileSync(path.join(built, name), name);
    const base = { tree: TREE, trailer: TRAILER, stages: [], rustc: record.rustc, triple: record.triple };
    await writeHandover({ dir: path.join(dir, "handover", "111111111111"), from: built, record: base });
    await writeHandover({ dir: path.join(dir, "handover", "222222222222"), from: built, record: base });
    expect(readHandover(path.join(dir, "handover", "111111111111"))).toBeNull();
    expect(readHandover(path.join(dir, "handover", "222222222222"))).not.toBeNull();
  });

  it("removes its staging folder when a copy fails, and clears one an earlier run left", async () => {
    const built = path.join(dir, "built");
    mkdirSync(built);
    // A directory where the binary should be makes the copy fail, as a full disk does.
    for (const name of BINARIES) mkdirSync(path.join(built, name));
    const base = { tree: TREE, trailer: TRAILER, stages: [], rustc: record.rustc, triple: record.triple };
    const target = path.join(dir, "handover", "333333333333");
    await expect(writeHandover({ dir: target, from: built, record: base })).rejects.toThrow();
    expect(readdirSync(path.join(dir, "handover"))).toEqual([]);
    mkdirSync(path.join(dir, "handover", "444444444444.9999", "bin"), { recursive: true });
    for (const name of BINARIES) {
      rmSync(path.join(built, name), { recursive: true });
      writeFileSync(path.join(built, name), name);
    }
    await writeHandover({ dir: target, from: built, record: base });
    expect(readdirSync(path.join(dir, "handover"))).toEqual(["333333333333"]);
  });

  it("reads a folder with no record.json as unreadable", () => {
    expect(readHandover(path.join(dir, "nothing"))).toBeNull();
    writeFileSync(handoverRecordFile(dir), "{not json");
    expect(readHandover(dir)).toBeNull();
  });
});
