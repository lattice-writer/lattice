/**
 * Where a checkout's own build outputs go: under `LATTICE_BUILD_ROOT` when it
 * is set, else in the checkout as before (docs/agent-validation.md).
 *
 * The crew's Mac mini runs many worktrees on an internal disk that release CI
 * needs 20 GB free on, and one `pnpm ci:local` there left about 4 GB behind
 * in the worktree (`.tmp/windows-target`, the copied-back GPUI binaries) and
 * more in the session's TMPDIR (each scripted GPUI run's scratch). With the
 * root on an external disk, all of that lands there instead:
 *
 *   <root>/windows-target  cargo-xwin's build tree (scripts/windows-clippy.mjs),
 *                          unless LATTICE_WINDOWS_TARGET_DIR names another;
 *                          never the macOS build's, which Cargo would rebuild
 *                          from scratch on every switch of target
 *   <root>/gpui-target     what gpui/target links to, so the binaries
 *                          scripts/gpui-build.mjs copies back (and a plain
 *                          cargo build in gpui/) stay off the checkout's disk
 *   <root>/tmp             logs and verdicts (.tmp/ otherwise), and the TMPDIR
 *                          `pnpm ci:local` gives its stages
 *
 * One root per checkout: two checkouts sharing one would share gpui-target and
 * run each other's binaries. The machine-wide shared build tree is not under
 * it; it stays at LATTICE_GPUI_BUILD_DIR (scripts/gpui-build.mjs).
 */
import { existsSync, lstatSync, mkdirSync, readlinkSync, symlinkSync } from "node:fs";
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
    gpuiTarget: root ? path.join(root, "gpui-target") : path.join(repo, "gpui", "target"),
  };
}

/**
 * Points this checkout's gpui/target at `<root>/gpui-target` when a root is
 * set and gpui/target is not there yet. A link already there, from a run with
 * a root, gets its directory back when the root was cleaned away, with or
 * without the variable now, so copying into it never fails. A real
 * gpui/target is left alone (it may hold a build someone wants); the returned
 * note says to delete it to move it.
 */
export function linkGpuiTarget(repo, env = process.env) {
  const { root, gpuiTarget } = outputPaths(repo, env);
  const link = path.join(repo, "gpui", "target");
  let stat = null;
  try {
    stat = lstatSync(link);
  } catch {
    // Not there yet.
  }
  if (!root && !stat?.isSymbolicLink()) return null;
  if (stat && !stat.isSymbolicLink()) return `${link} is a directory, so it stays on this disk; delete it to move it under ${gpuiTarget}`;
  if (stat) {
    const target = path.resolve(path.dirname(link), readlinkSync(link));
    if (!existsSync(target)) mkdirSync(target, { recursive: true });
    return null;
  }
  mkdirSync(gpuiTarget, { recursive: true });
  symlinkSync(gpuiTarget, link);
  return null;
}
