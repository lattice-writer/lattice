/**
 * Where this machine's shared build trees live: `$LATTICE_GPUI_BUILD_DIR`, else
 * `~/Library/Caches/lattice-gpui-build` on macOS and `~/.cache/lattice-gpui-build`
 * elsewhere. `scripts/gpui-build.mjs` keeps the macOS tree in `lattice/` under
 * it and `scripts/windows-clippy.mjs` the Windows one in `windows/`; each has
 * its own mirror, manifest and lock, so the two never write one another's
 * files. Everything under it is a cache: delete the directory to start over.
 */
import os from "node:os";
import path from "node:path";

export function sharedBuildRoot(env = process.env, platform = process.platform, home = os.homedir()) {
  if (env.LATTICE_GPUI_BUILD_DIR) return path.resolve(env.LATTICE_GPUI_BUILD_DIR);
  const cache = platform === "darwin" ? path.join(home, "Library", "Caches") : (env.XDG_CACHE_HOME ?? path.join(home, ".cache"));
  return path.join(cache, "lattice-gpui-build");
}
