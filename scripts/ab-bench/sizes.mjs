// `ab-bench.mjs sizes`: installed size, DMG and update archive of a release's
// assets, or of a local folder of gpui-bundle output for an unreleased build.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import path from "node:path";

const REPO = "lattice-writer/lattice";
const sh = (cmd, args, options = {}) => execFileSync(cmd, args, { encoding: "utf8", ...options });

function folderBytes(dir) {
  // du counts allocated blocks, which is what Finder's Get Info reports as "on disk".
  return Number(sh("du", ["-sk", dir]).split(/\s+/)[0]) * 1024;
}

// `prefix` picks the asset family: a release carries both the classic app
// ("Lattice_<v>_aarch64...") and the native app ("Lattice-native_<v>_aarch64...").
// `local` is a folder of gpui-bundle output, for a build that is not released yet.
export function sizesFor(tag, dir, prefix, local) {
  const target = local ?? path.join(dir, tag, prefix);
  if (local && !existsSync(local)) throw new Error(`${local} does not exist`);
  mkdirSync(target, { recursive: true });
  const have = (suffix) => readdirSync(target).find((name) => name.startsWith(`${prefix}_`) && name.endsWith(suffix));
  if (!local && (!have("_aarch64.dmg") || !have("_aarch64.app.tar.gz"))) {
    const args = ["release", "download", tag, "-R", REPO, "--dir", target, "--clobber", "-p", `${prefix}_*_aarch64.dmg`, "-p", `${prefix}_*_aarch64.app.tar.gz`];
    sh("gh", args, { stdio: "inherit" });
  }
  if (!have("_aarch64.dmg") || !have("_aarch64.app.tar.gz")) throw new Error(`${target} lacks ${prefix}_*_aarch64.dmg or .app.tar.gz`);
  const dmg = path.join(target, have("_aarch64.dmg"));
  const archive = path.join(target, have("_aarch64.app.tar.gz"));
  const unpacked = path.join(path.join(dir, tag, prefix), "unpacked");
  rmSync(unpacked, { recursive: true, force: true });
  mkdirSync(unpacked, { recursive: true });
  sh("tar", ["-xzf", archive, "-C", unpacked]);
  const app = readdirSync(unpacked).find((name) => name.endsWith(".app"));
  return {
    tag,
    prefix,
    version: sh("/usr/libexec/PlistBuddy", ["-c", "Print :CFBundleShortVersionString", path.join(unpacked, app, "Contents/Info.plist")]).trim(),
    installedMiB: folderBytes(path.join(unpacked, app)) / 1048576,
    dmgMB: statSync(dmg).size / 1e6,
    updateMB: statSync(archive).size / 1e6,
    local: Boolean(local),
    files: { dmg: path.basename(dmg), archive: path.basename(archive) },
    // The unpacked app, which `run` takes as --a-app or --b-app.
    app: path.join(unpacked, app),
  };
}

export function resolveTag(tag) {
  return tag === "latest" ? JSON.parse(sh("gh", ["release", "view", "-R", REPO, "--json", "tagName"])).tagName : tag;
}
