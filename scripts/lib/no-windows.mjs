// A per-machine switch for a Mac that someone sits at (the captain's
// MacBook): while it is on, no dev script opens a Lattice window there, so a
// crewmate's gate run cannot take over the screen. The windowed work (the
// GPUI e2e, its main baseline, benchmarks, screenshots) goes to the Mac mini.
//
//   node scripts/lib/no-windows.mjs on|off|status
//   node scripts/lib/no-windows.mjs guard <command name>   (for shell scripts: exits 1 when on)
//
// The switch is a file in the user's config folder, not the checkout, so it
// holds for every worktree of the machine and survives deleting one.
// LATTICE_NO_WINDOWS=1|0 overrides the file for one process tree.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const MAC_MINI_HINT = "run it on the Mac mini, which may open windows";

export function switchFile(env = process.env) {
  return env.LATTICE_NO_WINDOWS_FILE || path.join(env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config"), "lattice-dev", "no-windows");
}

export function noWindows(env = process.env) {
  if (env.LATTICE_NO_WINDOWS === "1") return true;
  if (env.LATTICE_NO_WINDOWS === "0") return false;
  return existsSync(switchFile(env));
}

export function refusal(command) {
  return `${command}: refused, this computer's no-windows switch is on (node scripts/lib/no-windows.mjs off to clear it): it opens windows, so ${MAC_MINI_HINT}`;
}

/** Call first in a command that opens windows or measures them; exits 1 with the refusal while the switch is on. */
export function refuseWhenNoWindows(command, env = process.env) {
  if (!noWindows(env)) return;
  console.error(refusal(command));
  process.exit(1);
}

export function setNoWindows(on, env = process.env) {
  const file = switchFile(env);
  if (on) {
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, `on since ${new Date().toISOString()}\n`);
  } else rmSync(file, { force: true });
  return file;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, name] = process.argv.slice(2);
  if (command === "on" || command === "off") console.log(`no-windows: ${command}; ${setNoWindows(command === "on")}`);
  else if (command === "status") console.log(`no-windows: ${noWindows() ? "on" : "off"}${existsSync(switchFile()) ? `; ${readFileSync(switchFile(), "utf8").trim()}` : ""}`);
  else if (command === "guard" && name) refuseWhenNoWindows(name);
  else {
    console.error("usage: no-windows.mjs on|off|status|guard <command>");
    process.exit(2);
  }
}
