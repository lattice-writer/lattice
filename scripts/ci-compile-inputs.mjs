/**
 * What the native app's compile reads from the repository, for ci-tier.mjs's
 * `gpui` job and its narrower `gpui-compile` output.
 */
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).trim();

// What `cargo clippy` in gpui/ reads, apart from included files
// (compileIncludes): the workspace's and the shared crates' own folders, the
// manifests, lockfile, toolchain and tool configs, what a build.rs reads
// outside its crate (lattice-gpui's compiles in the release notes), and what
// the `check` jobs themselves run. Whole crate folders, so assets and catalogs
// need no list of their own. ci-compile-inputs.test.mjs holds this to the
// build scripts.
export const COMPILE_INPUTS = /^(gpui\/(crates|compat|patches)\/|gpui\/(Cargo\.(toml|lock)|rust-toolchain\.toml|script\/fetch-pdfium(\.ps1)?)$|(gpui\/)?(\.cargo\/|\.?clippy\.toml$)|src-tauri\/(Cargo\.toml$|lattice-(core|theme|mcp)\/)|src\/release-notes\/[^/]+\.json$|\.github\/workflows\/gpui\.yml$)/;

/**
 * The files one Rust source's `include!`, `include_str!` and `include_bytes!`
 * read, as repository paths. A `concat!` path with a variable part keeps its
 * literal start as a prefix. `unread` holds each call whose path this cannot
 * tell, which ci-compile-inputs.test.mjs fails on: a call it cannot read
 * would be an input the pull request's compile check misses.
 */
export function includedPaths(source, text) {
  const targets = [];
  const unread = [];
  const crate = () => {
    let dir = path.posix.dirname(source);
    while (dir !== "." && !existsSync(path.join(repo, dir, "Cargo.toml"))) dir = path.posix.dirname(dir);
    return dir;
  };
  for (const call of text.matchAll(/\binclude(?:_str|_bytes)?!\s*[([{]\s*/g)) {
    const argument = text.slice(call.index + call[0].length, call.index + call[0].length + 300);
    // Generated in the build directory, or a build script's format template.
    if (/^(concat!\(\s*env!\("OUT_DIR"\)|\{)/.test(argument)) continue;
    const match = argument.match(/^(?:concat!\(\s*(env!\("CARGO_MANIFEST_DIR"\)\s*,\s*)?)?"([^"]+)"(\s*,\s*[^\s)])?/);
    if (!match) {
      unread.push(argument.split("\n")[0]);
      continue;
    }
    const [, fromManifest, literal, more] = match;
    const joined = path.posix.join(fromManifest ? crate() : path.posix.dirname(source), literal);
    const prefix = Boolean(more) && argument.startsWith("concat!");
    targets.push({ target: path.posix.normalize(joined), prefix });
  }
  return { targets, unread };
}

/** The crates `cargo clippy` in gpui/ compiles whose sources may include a file elsewhere (the vendored patches' own stay inside them). */
export const COMPILED_SOURCES = ["gpui/crates/*.rs", "gpui/compat/*.rs", "src-tauri/lattice-core/*.rs", "src-tauri/lattice-theme/*.rs", "src-tauri/lattice-mcp/*.rs"];

export function compileIncludes() {
  return git("ls-files", "-z", ...COMPILED_SOURCES)
    .split("\0")
    .filter(Boolean)
    .flatMap((source) => includedPaths(source, readFileSync(path.join(repo, source), "utf8")).targets);
}

/** Files outside gpui/ that a GPUI .rs compiles in (THIRD_PARTY_NOTICES.md among them). */
export function gpuiIncludes() {
  const includes = [];
  for (const source of git("ls-files", "-z", "gpui/crates/*.rs").split("\0").filter(Boolean)) {
    const text = readFileSync(path.join(repo, source), "utf8");
    if (!text.includes("include_")) continue;
    for (const match of text.matchAll(/\binclude_(?:str|bytes)!\(\s*"([^"]+)"/g)) {
      const target = path.posix.normalize(path.posix.join(path.posix.dirname(source), match[1]));
      if (!target.startsWith("gpui/") && !target.startsWith("..")) includes.push(target);
    }
  }
  return includes;
}

/** Whether a changed file is one the compiler or clippy reads; `includes` is compileIncludes(). */
export function compileReads(file, includes) {
  return COMPILE_INPUTS.test(file) || includes.some(({ target, prefix }) => (prefix ? file.startsWith(target) : file === target));
}

/** The slide editor's runtime and what its staging copies in from the app (the selection shape it serves). */
export const SLIDE_RUNTIME_INPUTS = /^(tools\/open-slide-runtime\/|src\/lib\/selection-shape\/|scripts\/prepare-presentation-runtime\.mjs$)/;
