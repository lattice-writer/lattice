// The display, for the runs that open windows: the nightly full gate
// (scripts/gpui-nightly.mjs) and `ci:local --full` (scripts/ci-local.mjs).
import { spawn, spawnSync } from "node:child_process";

/**
 * Wakes the display and holds it on until this process ends, however it ends.
 * A Mac that idles its display off locks the screen, and loginwindow then
 * keeps the front from the app: the selection toolbar, the idle guard's caret
 * and the typing guard fail as if the product had. `-u` dismisses a lock that
 * asks for no password, `-d` keeps the display from sleeping into one again; a
 * lock that asks for a password stays (screenLocked).
 */
export function keepDisplayOn() {
  if (process.platform !== "darwin") return;
  // The hold first: the display goes off again the moment -u expires, if nothing holds it by then.
  spawn("caffeinate", ["-d", "-i", "-w", String(process.pid)], { stdio: "ignore", detached: true }).unref();
  spawnSync("caffeinate", ["-u", "-t", "5"], { stdio: "inherit" });
}

/** Whether this user's session is still locked; ask after keepDisplayOn, which dismisses the locks that can be. */
export function screenLocked() {
  if (process.platform !== "darwin") return false;
  // One flat dictionary per logged-in user; another user's switched-out
  // session does not count.
  const sessions = spawnSync("ioreg", ["-n", "Root", "-d1"], { encoding: "utf8" }).stdout?.match(/\{[^{}]*\}/g) ?? [];
  const own = new RegExp(`"kCGSSessionUserIDKey"=${process.getuid()}[,}]`);
  return sessions.some((session) => own.test(session) && session.includes('"CGSSessionScreenIsLocked"=Yes'));
}
