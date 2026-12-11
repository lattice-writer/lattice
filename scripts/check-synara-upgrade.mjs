import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { isMain, projectRoot } from "./lib/util.mjs";

const pinPath = "scripts/synara-runtime.json";
const contractPath = "packages/contracts/src/wsCompatibility.ts";
const clientPath = "src-tauri/lattice-core/src/synara/live_turns.rs";

function git(cwd, args) {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

// The Rust client names its protocol version itself, and a service that no
// longer accepts it cannot say whether a turn is still running.
function checkProtocol(projectRoot, sourceRoot) {
  const read = (root, path, pattern) => {
    const found = readFileSync(resolve(root, path), "utf8").match(pattern);
    if (!found) throw new Error(`Could not read ${pattern} from ${path}; update this check.`);
    return Number(found[1]);
  };
  const spoken = (name) => read(projectRoot, clientPath, new RegExp(`"x-synara-protocol-${name}", "(\\d+)"`));
  const accepted = (name) => read(sourceRoot, contractPath, new RegExp(`WS_PROTOCOL_${name} = (\\d+);`));
  const [epoch, revision] = [spoken("epoch"), spoken("revision")];
  if (epoch !== accepted("EPOCH") || revision < accepted("MIN_REVISION") || revision > accepted("MAX_REVISION")) {
    throw new Error(`${clientPath} speaks protocol epoch ${epoch} revision ${revision}, which the new Synara pin does not accept (${contractPath}). Update it with the pin.`);
  }
}

// Run before publishing a new pin, while the previous source checkout is still
// available. An ancestor check preserves history, not behavior: browser tests
// must still catch changes lost while resolving a merge conflict.
export function checkSynaraUpgrade({ projectRoot, previousRef, sourceDirectory, previousSourceDirectory }) {
  const previous = JSON.parse(git(projectRoot, ["show", `${previousRef}:${pinPath}`]));
  const next = JSON.parse(readFileSync(resolve(projectRoot, pinPath), "utf8"));
  const sourceRoot = resolve(projectRoot, sourceDirectory || next.sourceDirectory);
  const previousSourceRoot = resolve(projectRoot, previousSourceDirectory || previous.sourceDirectory);

  for (const root of new Set([sourceRoot, previousSourceRoot])) {
    if (!existsSync(root)) {
      throw new Error(`Synara checkout is missing at ${root}; restore it to audit local patches before upgrading.`);
    }
    const dirty = git(root, ["status", "--short", "--untracked-files=all"]);
    if (dirty) {
      throw new Error(`Synara has uncommitted or untracked changes at ${root}:\n${dirty}\nPreserve intended patches and regression tests in the fork before changing the pin.`);
    }
  }

  if (git(sourceRoot, ["rev-parse", "HEAD"]) !== next.revision) {
    throw new Error("The new Synara checkout does not match scripts/synara-runtime.json.");
  }
  checkProtocol(projectRoot, sourceRoot);
  // Include local commits in the old checkout, not only its previously pinned
  // commit. Otherwise a committed-but-unpinned fix can also disappear silently.
  const previousHead = git(previousSourceRoot, ["rev-parse", "HEAD"]);
  for (const revision of new Set([previous.revision, previousHead])) {
    try {
      git(sourceRoot, ["merge-base", "--is-ancestor", revision, next.revision]);
    } catch {
      throw new Error(`The new Synara pin does not prove preservation of ${revision}. Fetch the fork's full history and merge the previous Lattice integration; do not replace it with a clean upstream checkout.`);
    }
  }
  return { previousRevision: previous.revision, revision: next.revision };
}

if (isMain(import.meta.url)) {
  const previousRef = process.argv[2];
  if (!previousRef || process.argv.length !== 3) {
    console.error("Usage: node scripts/check-synara-upgrade.mjs <previous-lattice-ref>");
    process.exitCode = 1;
  } else {
    try {
      checkSynaraUpgrade({
        projectRoot,
        previousRef,
        sourceDirectory: process.env.SYNARA_SOURCE_DIR?.trim(),
        previousSourceDirectory: process.env.SYNARA_PREVIOUS_SOURCE_DIR?.trim(),
      });
      console.log("Synara upgrade history and local-patch checks passed. Run the Lattice embed browser regressions before publishing the pin.");
    } catch (error) {
      console.error(error.message);
      process.exitCode = 1;
    }
  }
}
