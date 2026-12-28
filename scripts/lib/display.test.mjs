// Intent (LATT-976, the captain's "不再因锁屏误报"): a full run on a Mac whose
// screen stays locked stops before it builds, instead of failing an hour
// later. The reading is `ioreg -n Root -d1` on a Mac mini with a locked
// screen, cut to the keys that matter and with the names replaced.
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterAll, afterEach, describe, expect, it, vi } from "vitest";
import { screenLocked } from "./display.mjs";

const scratch = mkdtempSync(path.join(os.tmpdir(), "display-test-"));
afterAll(() => rmSync(scratch, { recursive: true, force: true }));
afterEach(() => vi.unstubAllEnvs());

function ioregSays(...sessions) {
  const file = path.join(scratch, "ioreg");
  writeFileSync(file, `#!/bin/sh\ncat <<'END'\n+-o Root  <class IORegistryEntry, id 0x100000100>\n    {\n      "IOConsoleLocked" = Yes\n      "IOConsoleUsers" = (${sessions.join(",")})\n    }\nEND\n`);
  chmodSync(file, 0o755);
  vi.stubEnv("PATH", `${scratch}:${process.env.PATH}`);
}

const session = (uid, locked) => `{"kCGSSessionOnConsoleKey"=Yes,"kCGSSessionUserNameKey"="someone","CGSSessionScreenLockedTime"=3945950280,${locked ? '"CGSSessionScreenIsLocked"=Yes,' : ""}"kCGSSessionUserIDKey"=${uid}}`;

describe.skipIf(process.platform !== "darwin")("screenLocked", () => {
  const me = process.getuid?.();

  it("is true while this user's session is locked", () => {
    ioregSays(session(me, true));
    expect(screenLocked()).toBe(true);
  });

  it("is false once the session is unlocked", () => {
    ioregSays(session(me, false));
    expect(screenLocked()).toBe(false);
  });

  it("does not count another user's locked session", () => {
    ioregSays(session(me + 1, true), session(me, false));
    expect(screenLocked()).toBe(false);
  });
});
