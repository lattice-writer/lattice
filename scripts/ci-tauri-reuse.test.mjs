import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { decide, mainHistory, reuseBase } from "./ci-tauri-reuse.mjs";

const commit = (sha, ...files) => ({ sha, parents: ["p"], files });
const scan = (history, extra = {}) => ({ history, sources: [], includes: [], ...extra });
const editor = commit("head", "src/editor/a.ts", "src/editor/b/c.tsx", "docs/visual-editor-spec.md");
const rust = commit("base", "src-tauri/src/lib.rs");

describe("which push to main may reuse the Tauri checks", () => {
  it("runs the checks for anything else, missing history or an uncertain input", () => {
    for (const file of ["src/App.tsx", "src/editor/a.css", "src/editor/a.json", "docs/spec.md", "src-tauri/src/lib.rs", ".github/workflows/ci.yml"]) {
      expect(reuseBase(scan([commit("head", "src/editor/a.ts", file), rust])).base, file).toBe("");
    }
    for (const include of [{ target: "src/editor/a.ts", prefix: false }, { target: "src/editor/b/", prefix: true }]) {
      expect(reuseBase(scan([editor, rust], { includes: [include] })).reason).toMatch(/compiles in/);
    }
    for (const source of ['include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/x"));', 'include!(concat!(env!("OUT_DIR"), "/x.rs"));', 'let path = "../../src/editor/a.ts";']) {
      expect(reuseBase(scan([editor, rust], { sources: [["src-tauri/a.rs", source]] })).base, source).toBe("");
    }
    const harmless = '//! Contract with `src/editor/a.ts`.\nconst A: &str = include_str!(\n    "../a.json"\n);';
    expect(reuseBase(scan([editor, rust], { sources: [["src-tauri/a.rs", harmless]] })).base).toBe("base");
  });

  it("reads main's first-parent history, and no base from the repository as it is when a scan fails", () => {
    const dir = mkdtempSync(path.join(tmpdir(), "tauri-reuse-"));
    const git = (...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...args], { cwd: dir, encoding: "utf8" }).trim();
    const add = (file) => {
      mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
      writeFileSync(path.join(dir, file), file);
      git("add", file);
      git("commit", "-qm", file);
    };
    try {
      git("init", "-qb", "main");
      add("README.md");
      add("src-tauri/lib.rs");
      git("checkout", "-qb", "side");
      add("src/editor/a.ts");
      add("src/editor/b.ts");
      git("checkout", "-q", "main");
      git("merge", "-q", "--no-ff", "-m", "merge", "side");
      const history = mainHistory(dir);
      // The merge stands for its whole branch, as its diff against main does.
      expect(history.map(({ files }) => files)).toEqual([["src/editor/a.ts", "src/editor/b.ts"], ["src-tauri/lib.rs"], ["README.md"]]);
      expect(reuseBase(scan(history)).base).toBe(history[1].sha);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
    expect(reuseBase({ history: null, sources: [], includes: [] })).toMatchObject({ base: "", reason: expect.stringContaining("the comparison failed") });
    // The sources as they are can be read.
    expect(reuseBase().reason).not.toMatch(/cannot be read|names an editor file|comparison failed/);
  });

  const passed = (name, test = "success", clippy = "success") => ({ name, steps: [{ name: "Run cargo test --manifest-path src-tauri/Cargo.toml", conclusion: test }, { name: "Run cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings", conclusion: clippy }] });
  const api = (...jobs) => async (route) => (route.includes("/workflows/") ? { workflow_runs: [{ id: 7 }] } : { jobs });
  const ask = (extra) => decide({ job: "rust-linux", base: "abc", baseReason: "editor only", cacheHit: "true", attempt: "1", get: api(passed("rust-linux")), ...extra });

  it("skips only when the same platform passed both steps at the base and the cache is complete", async () => {
    expect(await ask()).toMatchObject({ skip: true, why: expect.stringContaining("run 7") });
    for (const [what, extra] of Object.entries({
      "no run": { get: async () => ({ workflow_runs: [] }) },
      "an API error": { get: async () => Promise.reject(new Error("403")) },
    })) {
      expect((await ask(extra)).skip, what).toBe(false);
    }
  });

  // Every history of up to four commits of these kinds, newest first: a base
  // exists only when editor commits, and nothing unknown, lie on top of it.
  it("finds a base in every short history exactly when only editor commits lie on top of one", () => {
    const kinds = {
      editor: commit("editor", "src/editor/a.ts"),
      spec: commit("spec", "docs/visual-editor-spec.md"),
      empty: commit("empty"),
      input: commit("input", "src/editor/in.ts"),
      other: commit("other", "src/App.tsx"),
      mixed: commit("mixed", "src/editor/a.ts", "src-tauri/a.rs"),
      cut: { sha: "cut", parents: [], files: ["src-tauri/a.rs"] },
    };
    const includes = [{ target: "src/editor/in.ts", prefix: false }];
    let histories = [[]];
    for (let length = 1; length <= 4; length++) {
      histories = histories.flatMap((history) => Object.keys(kinds).map((kind) => [...history, kind]));
      for (const history of histories) {
        const at = history.findIndex((kind) => ["other", "mixed", "cut"].includes(kind));
        const sound = at > 0 && history[at] !== "cut" && !history.slice(0, at).includes("input");
        expect(reuseBase(scan(history.map((kind) => kinds[kind]), { includes })).base, history.join(" ")).toBe(sound ? history[at] : "");
      }
    }
  });

  // Every answer each input of the step can give, together.
  it("skips in exactly the one combination where a base, a first attempt, an exact cache hit and both passes meet", async () => {
    const conclusions = ["success", "failure", "cancelled", "skipped", null];
    for (const base of ["abc", ""])
      for (const attempt of ["1", "2", undefined])
        for (const cacheHit of ["true", "false", "", undefined])
          for (const name of ["rust-linux", "rust-windows"])
            for (const test of conclusions)
              for (const clippy of conclusions) {
                const { skip } = await ask({ base, attempt, cacheHit, get: api(passed(name, test, clippy)) });
                const all = base === "abc" && attempt === "1" && cacheHit === "true" && name === "rust-linux" && test === "success" && clippy === "success";
                expect(skip, JSON.stringify({ base, attempt, cacheHit, name, test, clippy })).toBe(all);
              }
  });

  it("matches the step names ci.yml's Rust jobs get, and guards both steps with the answer", () => {
    const text = readFileSync(path.join(import.meta.dirname, "../.github/workflows/ci.yml"), "utf8");
    for (const job of ["rust", "rust-linux", "rust-windows"]) {
      const block = text.split(`\n  ${job}:\n`)[1].split(/\n {2}(?=\S)/)[0];
      const steps = block.split(/\n {6}- /);
      expect(steps.findIndex((step) => new RegExp(`ci-tauri-reuse\\.mjs ${job}$`, "m").test(step)), job).toBeGreaterThan(steps.findIndex((step) => step.startsWith("uses: Swatinem/rust-cache")));
      for (const command of ["cargo test", "cargo clippy"]) {
        const step = steps.filter((each) => each.includes(`run: ${command} `));
        expect(step, `${job} ${command}`).toHaveLength(1);
        // Unnamed, so GitHub names it after the command.
        expect(step[0]).toMatch(/^if: .*steps\.reuse\.outputs\.skip != 'true'/);
      }
    }
  });
});
