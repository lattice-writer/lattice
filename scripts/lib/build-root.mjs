/**
 * Where a checkout's own build outputs go: under `LATTICE_BUILD_ROOT` when it
 * is set, else in the checkout as before (docs/agent-validation.md).
 *
 * The crew's Mac mini runs many worktrees on an internal disk that release CI
 * needs 20 GB free on, and one `pnpm ci:local` there left 47 MB in the
 * session's TMPDIR for every scripted GPUI run. With the root on an external
 * disk, those land there instead:
 *
 *   <root>/handover        the folders `pnpm ci:local --headless` leaves for
 *                          another Mac's `--windowed --from`
 *                          (scripts/lib/ci-local-handover.mjs), the newest tree's
 *   <root>/tmp             logs and verdicts (.tmp/ otherwise), and the TMPDIR
 *                          `pnpm ci:local` gives its stages, though not the
 *                          cargo they run, which keeps the system's
 *                          (scripts/lib/cargo-env.mjs)
 *
 * The Windows clippy tree is not under the root either: it is shared by every
 * checkout (scripts/windows-clippy.mjs, scripts/lib/shared-build-root.mjs).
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
  return { root, handover: root ? path.join(root, "handover") : path.join(repo, ".tmp", "handover"), tmp: root ? path.join(root, "tmp") : path.join(repo, ".tmp") };
}
