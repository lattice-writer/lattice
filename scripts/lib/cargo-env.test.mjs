// @vitest-environment node
import { execFileSync } from "node:child_process";
import { statSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { cargoEnv } from "./cargo-env.mjs";

const stage = { TMPDIR: "/ssd/targets/checkout-1/tmp", PATH: "/ssd/targets/checkout-1/tmp/windows-clippy-shims:/usr/bin", CARGO_BUILD_JOBS: "4", SCCACHE_CACHE_SIZE: "20G" };

describe("cargoEnv", () => {
  it("swaps a build root's TMPDIR for the system's on a Mac and keeps everything else", () => {
    expect(cargoEnv(stage, { platform: "darwin", tmpdir: "/var/folders/xy/T/" })).toEqual({ ...stage, TMPDIR: "/var/folders/xy/T/" });
  });

  it("drops TMPDIR elsewhere on POSIX, so cargo and the server it starts use /tmp", () => {
    const env = cargoEnv(stage, { platform: "linux" });
    expect(env).not.toHaveProperty("TMPDIR");
    expect(env.PATH).toBe(stage.PATH);
  });

  it("leaves Windows alone: its programs read TMP and TEMP", () => {
    expect(cargoEnv(stage, { platform: "win32" })).toEqual(stage);
  });

  it("does not change the caller's environment", () => {
    const caller = { ...stage };
    cargoEnv(caller, { platform: "darwin", tmpdir: "/var/folders/xy/T/" });
    expect(caller).toEqual(stage);
  });

  it.runIf(process.platform === "darwin")("finds this Mac's per-user temp folder on its own", () => {
    const tmpdir = cargoEnv(stage).TMPDIR;
    expect(tmpdir).toBe(execFileSync("getconf", ["DARWIN_USER_TEMP_DIR"], { encoding: "utf8" }).trim());
    expect(statSync(tmpdir).isDirectory()).toBe(true);
  });
});
