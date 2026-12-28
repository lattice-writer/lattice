/**
 * What the native app's compile reads from the repository, for ci-tier.mjs.
 */
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const git = (...args) => execFileSync("git", args, { cwd: repo, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }).trim();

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
