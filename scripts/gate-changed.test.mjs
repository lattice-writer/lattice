// @vitest-environment node
import { describe, expect, it } from "vitest";
import { gateStages } from "./gate-changed.mjs";

const stage = (files, name) => gateStages(files).find((candidate) => candidate.name === name);

// gpui/ is a Cargo workspace of its own. When the gate's rustfmt read only
// src-tauri/, a GPUI-only change put an unformatted line in mcp_host_pane.rs on
// main, and every `pnpm ci:local` then failed at its gpui-fmt stage.
describe("gate:changed rustfmt", () => {
  it("checks the GPUI workspace's formatting when a branch changes its Rust", () => {
    const files = ["gpui/crates/lattice-gpui/src/settings/mcp_host_pane.rs"];
    const gpui = stage(files, "gpui-fmt");
    expect(gpui.skip).toBeUndefined();
    expect([gpui.cwd, gpui.command, ...gpui.args]).toEqual(["gpui", "script/fmt", "--check"]);
    expect(stage(files, "rustfmt").skip).toBe("no .rs file under src-tauri/ changed");
  });

  it("checks it for the e2e modules plain cargo fmt skips, the GPUI toolchain and the fmt script", () => {
    for (const file of ["gpui/crates/lattice-gpui/src/scenario/e2e/agent.rs", "gpui/rust-toolchain.toml", "gpui/script/fmt"]) {
      expect(stage([file], "gpui-fmt").skip, file).toBeUndefined();
    }
  });

  it("leaves a src-tauri/ change to the Tauri crates' rustfmt, and a GPUI document to neither", () => {
    expect(stage(["src-tauri/src/lib.rs"], "rustfmt").skip).toBeUndefined();
    expect(stage(["src-tauri/src/lib.rs"], "gpui-fmt").skip).toBe("no .rs file under gpui/ changed");
    expect(stage(["gpui/README.md"], "gpui-fmt").skip).toBe("no .rs file under gpui/ changed");
  });
});
