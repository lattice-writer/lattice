// Stops a windowed e2e before it starts while the Mac's session holds a
// modifier key. A script that posted Shift+Option+→ to the HID tap and no
// modifier release left both down for hours, and a later run's wheel step
// failed as a ⇧ wheel.
//
//   node scripts/lib/held-modifiers.mjs guard <command name>   (for shell scripts: exits 1 while a modifier is down)
//
// LATTICE_E2E_MODIFIER_CHECK=0 skips the check for one process tree.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Each modifier's CGEventFlags bit and its keys' virtual key codes. Caps Lock
// and fn are left out: one is a toggle, the other rides on every arrow key.
const MODIFIERS = [
  { flag: 0x20000, name: "Shift", keys: { 56: "left Shift", 60: "right Shift" } },
  { flag: 0x40000, name: "Control", keys: { 59: "left Control", 62: "right Control" } },
  { flag: 0x80000, name: "Option", keys: { 58: "left Option", 61: "right Option" } },
  { flag: 0x100000, name: "Command", keys: { 55: "left Command", 54: "right Command" } },
];

// The combined session state (0) is what a CGEvent made with no source takes.
const READ_STATE = `ObjC.import("CoreGraphics");
const keys = [54, 55, 56, 58, 59, 60, 61, 62].filter((key) => $.CGEventSourceKeyState(0, key));
JSON.stringify({ flags: Number($.CGEventSourceFlagsState(0)), keys });`;

function run(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: "utf8" });
  return r.status === 0 ? r.stdout : "";
}

/** The refusal message while a modifier is down, else null (also off macOS, or when the state cannot be read). */
export function heldModifierRefusal(command, exec = run, platform = process.platform) {
  if (platform !== "darwin") return null;
  const text = exec("osascript", ["-l", "JavaScript", "-e", READ_STATE]).trim();
  if (!text) return null;
  const { flags, keys } = JSON.parse(text);
  const held = MODIFIERS.flatMap((modifier) => {
    const down = keys.filter((key) => key in modifier.keys).map((key) => modifier.keys[key]);
    if (down.length) return down;
    // A posted event can set the flag with no key down.
    return flags & modifier.flag ? [modifier.name] : [];
  });
  if (!held.length) return null;
  return `${command}: refused, environment error: this Mac's session holds ${held.join(" and ")} down, so native input in the run would arrive modified. Press and release each on this Mac's keyboard (or post its release), then run again.`;
}

/** Call first in a command that opens windows; exits 1 with the refusal while a modifier is down. */
function refuseWhenModifierHeld(command, env = process.env) {
  if (env.LATTICE_E2E_MODIFIER_CHECK === "0") return;
  const message = heldModifierRefusal(command);
  if (!message) return;
  console.error(message);
  process.exit(1);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, name] = process.argv.slice(2);
  if (command === "guard" && name) refuseWhenModifierHeld(name);
  else {
    console.error("usage: held-modifiers.mjs guard <command>");
    process.exit(2);
  }
}
