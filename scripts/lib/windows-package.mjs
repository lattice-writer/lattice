import { readFileSync } from "node:fs";
import { join } from "node:path";
import { sha256 } from "./util.mjs";

export function windowsAssetNames(version) {
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) throw new Error("Invalid package version");
  const stem = `Lattice_${version}_windows-x64-experimental`;
  return { installer: `${stem}-setup.exe`, checksum: `${stem}.sha256`, metadata: `${stem}.build-info.json`, instructions: `${stem}.README.txt` };
}

// The repository's home in the lattice-writer organization, and its address
// before the move, so a release keeps publishing on either side of it.
const RELEASE_REPOSITORIES = ["lattice-writer/lattice", "leo1oel/lattice"];

// A run is privileged only when it is this repository's own tag push. Manual
// and PR builds are downloadable artifacts only. The Release workflow's result
// is not part of it: the attach job waits for the published release instead.
export function releaseSource(env, repository) {
  if (!RELEASE_REPOSITORIES.includes(repository) || env.GITHUB_REPOSITORY !== repository
    || env.GITHUB_EVENT_NAME !== "push" || env.GITHUB_REF_TYPE !== "tag"
    || !/^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(env.GITHUB_REF_NAME ?? "")
    || !/^[a-f0-9]{40}$/.test(env.GITHUB_SHA ?? "")) {
    throw new Error("Not an upstream release tag push");
  }
  return { tag: env.GITHUB_REF_NAME, sha: env.GITHUB_SHA, version: env.GITHUB_REF_NAME.slice(1) };
}

export function checkWindowsPackage(directory, expected) {
  const names = windowsAssetNames(expected.version);
  const info = JSON.parse(readFileSync(join(directory, names.metadata), "utf8"));
  if (info.version !== expected.version || info.sourceCommit !== expected.sha
    || info.target !== "x86_64-pc-windows-msvc" || info.experimental !== true
    || info.agentAvailable !== true || info.autoUpdate !== false || info.unsigned !== true) {
    throw new Error("Windows package provenance or feature policy does not match");
  }
  const bytes = readFileSync(join(directory, names.installer));
  if (bytes.subarray(0, 2).toString() !== "MZ") throw new Error("Installer is not a Windows executable");
  const digest = sha256(bytes);
  if (info.sha256 !== digest
    || readFileSync(join(directory, names.checksum), "utf8").trim() !== `${digest}  ${names.installer}`) {
    throw new Error("Windows installer checksum does not match");
  }
  const instructions = readFileSync(join(directory, names.instructions), "utf8");
  if (!instructions.includes("SmartScreen") || !instructions.includes("unsigned")) throw new Error("Missing unsigned-build instructions");
  return names;
}
