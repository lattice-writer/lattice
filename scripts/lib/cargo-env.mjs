/**
 * The environment a compiling cargo runs in: the caller's, with the system's
 * per-user temp folder as TMPDIR, whatever TMPDIR the caller set
 * (scripts/gpui-build.mjs, scripts/windows-clippy.mjs).
 *
 * On a Mac whose cargo uses sccache as its rustc wrapper, the first compile
 * that finds no sccache server running starts the machine-wide one, and the
 * server takes that compile's environment. sccache (0.19) makes a temp folder
 * in the server's TMPDIR for every Rust compile, has no setting to move it,
 * and keeps that TMPDIR until the server idles out (10 minutes without a
 * request; every build anywhere on the machine resets that clock).
 * `pnpm ci:local` gives its stages a TMPDIR inside the checkout's build root
 * (scripts/lib/build-root.mjs), so a server one of its builds started failed
 * every Rust compile on the machine, from every checkout, as soon as that
 * build root was deleted.
 *
 * TMPDIR is the only part of the server's environment that matters: sccache
 * runs each compile with the environment of the cargo that asked for it, so a
 * shim folder on PATH or cargo-xwin's variables never reach one. Cargo still
 * starts the server, rather than this starting it from a clean environment,
 * because only a server cargo starts gets the SCCACHE_* settings in cargo's
 * `[env]` config, such as the cache's size cap; a server started without them
 * falls back to sccache's own config and trims the cache to that.
 *
 * Everything cargo runs, test binaries included, gets the same TMPDIR; what
 * they leave there is small, unlike the scripted GPUI runs and e2e scratch
 * the build root's tmp/ is for.
 */
import { spawnSync } from "node:child_process";

/**
 * The folder macOS gives each user for temporary files, the TMPDIR of every
 * login session, or null elsewhere: a POSIX program without TMPDIR uses /tmp.
 */
function systemTmpdir(platform) {
  if (platform !== "darwin") return null;
  const answer = spawnSync("getconf", ["DARWIN_USER_TEMP_DIR"], { encoding: "utf8" });
  return (answer.status === 0 && answer.stdout.trim()) || null;
}

export function cargoEnv(env, { platform = process.platform, tmpdir = systemTmpdir(platform) } = {}) {
  const out = { ...env };
  // Windows programs, sccache's server among them, take their temp folder
  // from TMP and TEMP, which nothing in the gate moves.
  if (platform === "win32") return out;
  if (tmpdir) out.TMPDIR = tmpdir;
  else delete out.TMPDIR;
  return out;
}
