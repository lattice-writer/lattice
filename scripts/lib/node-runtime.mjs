// One archive pin and checksum source for Synara's runtime.
import { chmodSync, cpSync, createWriteStream, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join, win32 } from 'node:path';
import { pipeline } from 'node:stream/promises';
import { Readable } from 'node:stream';
import { run, sha256 } from './util.mjs';
const fileSha256 = (path) => sha256(readFileSync(path));

export const NODE_RELEASES = {
  "aarch64-apple-darwin": {
    platform: "darwin-arm64",
    archive: "node-v24.24.0-darwin-arm64.tar.gz",
    sha256: "a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14",
  },
  "x86_64-apple-darwin": {
    platform: "darwin-x64",
    archive: "node-v24.24.0-darwin-x64.tar.gz",
    sha256: "584e8ea7a28ae61bd74d550c23883026b6febf7c0def35588a0ff62128875272",
  },
  "aarch64-unknown-linux-gnu": {
    platform: "linux-arm64",
    archive: "node-v24.24.0-linux-arm64.tar.gz",
    sha256: "b6f6681e3560e4d61ffbcd6686e25640624276f4b6b28015647bbeee0fb9a5a8",
  },
  "x86_64-unknown-linux-gnu": {
    platform: "linux-x64",
    archive: "node-v24.24.0-linux-x64.tar.gz",
    sha256: "dde10a3a9dc4b3a942ecd0aef322dd9ed3ad869eebe7988cfba8101efd6ea937",
  },
  "x86_64-pc-windows-msvc": {
    platform: "win32-x64",
    archive: "node-v24.24.0-win-x64.zip",
    sha256: "97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc",
  },
};

export function nodeRelease(target, version) {
  const release = NODE_RELEASES[target];
  if (!release || !release.archive.startsWith('node-v' + version + '-')) {
    throw new Error('No verified Node ' + version + ' archive for ' + target);
  }
  return release;
}

async function download(url, output) {
  mkdirSync(dirname(output), { recursive: true });
  const response = await fetch(url, { redirect: "follow" });
  if (!response.ok || !response.body) {
    throw new Error(`Could not download ${url}: HTTP ${response.status}.`);
  }
  await pipeline(Readable.fromWeb(response.body), createWriteStream(output));
}

/**
 * The bsdtar Windows ships (10 1803 and later), which reads zip archives.
 * A bare `tar` takes whichever is first on PATH, and from Git Bash that is
 * Git's GNU tar: it cannot read a zip, and it takes the `C:` of an absolute
 * path for a remote host, so staging failed there with status 128.
 */
export function windowsTar(env = process.env) {
  // `||`, not `??`: an empty SystemRoot would leave a relative System32\tar.exe.
  return win32.join(env.SystemRoot || env.windir || "C:\\Windows", "System32", "tar.exe");
}

/** Refuse early, by name, where Windows is too old to ship its tar, instead of a bare ENOENT. */
export function assertWindowsTar(tar, exists = existsSync) {
  if (!exists(tar)) {
    throw new Error(`Could not find ${tar}, which unpacks Node's zip archive. Windows 10 1803 and later include it.`);
  }
}

/** The command that unpacks a Node archive into `destination` on `platform`. */
export function extractCommand(archive, destination, platform = process.platform) {
  if (!archive.endsWith(".zip")) return ["tar", ["-xzf", archive, "-C", destination]];
  if (platform !== "win32") return ["unzip", ["-q", archive, "-d", destination]];
  return [windowsTar(), ["-xf", archive, "-C", destination]];
}

export async function prepareNodeRuntime(stageRoot, { cacheRoot, target, nodeVersion }) {
  const release = nodeRelease(target, nodeVersion);
  const nodeExecutable = target.includes('windows') ? 'node.exe' : 'node';
  const archive = join(cacheRoot, release.archive);
  if (!existsSync(archive) || fileSha256(archive) !== release.sha256) {
    rmSync(archive, { force: true });
    await download(`https://nodejs.org/dist/v${nodeVersion}/${release.archive}`, archive);
  }
  if (fileSha256(archive) !== release.sha256) {
    rmSync(archive, { force: true });
    throw new Error(`Node ${nodeVersion} failed its SHA-256 check.`);
  }

  const extractionRoot = mkdtempSync(join(cacheRoot, "node-extract-"));
  try {
    const [command, args] = extractCommand(archive, extractionRoot);
    if (command === windowsTar()) assertWindowsTar(command);
    run(command, args);
    const extractedRoot = join(extractionRoot, release.archive.replace(/\.tar\.gz$|\.zip$/g, ""));
    mkdirSync(join(stageRoot, "bin"), { recursive: true });
    cpSync(join(extractedRoot, nodeExecutable === "node.exe" ? "node.exe" : "bin/node"), join(stageRoot, "bin", nodeExecutable));
    chmodSync(join(stageRoot, "bin", nodeExecutable), 0o755);
    mkdirSync(join(stageRoot, "licenses"), { recursive: true });
    cpSync(join(extractedRoot, "LICENSE"), join(stageRoot, "licenses/Node-LICENSE.txt"));
  } finally {
    rmSync(extractionRoot, { recursive: true, force: true });
  }
}
