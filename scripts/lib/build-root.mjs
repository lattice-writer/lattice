/**
 * Where a checkout's own build outputs go: under `LATTICE_BUILD_ROOT` when it
 * is set, else in the checkout as before (docs/agent-validation.md).
 *
 * The crew's Mac mini runs many worktrees on an internal disk that release CI
 * needs 20 GB free on, and one `pnpm ci:local` there left 3.3 GB of
 * `.tmp/windows-target` behind in the worktree, and 47 MB more in the
 * session's TMPDIR for every scripted GPUI run. With the root on an external
 * disk, those land there instead:
 *
 *   <root>/windows-target  cargo-xwin's build tree (scripts/windows-clippy.mjs),
 *                          unless LATTICE_WINDOWS_TARGET_DIR names another;
 *                          never the macOS build's, which Cargo would rebuild
 *                          from scratch on every switch of target
 *   <root>/tmp             logs and verdicts (.tmp/ otherwise), and the TMPDIR
 *                          `pnpm ci:local` gives its stages, though not the
 *                          cargo they run, which keeps the system's
 *                          (scripts/lib/cargo-env.mjs)
 *
 * gpui/target stays in the checkout: the app finds the checkout's island
 * pages, PDFium and runtimes from its own binary's real path
 * (gpui/crates/lattice-gpui/src/structured/resources.rs), so a binary linked
 * in from elsewhere runs without them. The machine-wide shared build tree is
 * not under the root either; it stays at LATTICE_GPUI_BUILD_DIR
 * (scripts/gpui-build.mjs).
 */
import path from "node:path";

// Absolute only: every stage runs from its own cwd, so a relative one would
// name a different directory in each.
function absolute(name, value) {
  if (!path.isAbsolute(value)) throw new Error(`${name} must be an absolute path, not ${value}`);
  return value;
}

export function outputPaths(repo, env = process.env) {
  const root = env.LATTICE_BUILD_ROOT ? absolute("LATTICE_BUILD_ROOT", env.LATTICE_BUILD_ROOT) : null;
  return {
    root,
    tmp: root ? path.join(root, "tmp") : path.join(repo, ".tmp"),
    windowsTarget: env.LATTICE_WINDOWS_TARGET_DIR ? absolute("LATTICE_WINDOWS_TARGET_DIR", env.LATTICE_WINDOWS_TARGET_DIR) : root ? path.join(root, "windows-target") : path.join(repo, ".tmp", "windows-target"),
  };
}
