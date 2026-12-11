#!/usr/bin/env node
// Each example plugin that runs a process carries its own copy of
// lattice-plugin.mjs, and every example the SDK's licence, because a
// sandboxed plugin can read only its own folder. A panel-only example
// (`runtime = "none"`) has no process and carries no runtime copy.
// This copies them in; `--check` fails when a copy drifted instead.
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const examples = join(root, "examples/plugins");
const shared = ["lattice-plugin.mjs", "LICENSE"];

export function drifted() {
  const stale = [];
  for (const plugin of readdirSync(examples)) {
    // A plugin with no process (`runtime = "none"`) has no use for the runtime.
    const processless = /^runtime\s*=\s*"none"/m.test(
      readFileSync(join(examples, plugin, "lattice-plugin.toml"), "utf8"),
    );
    for (const file of shared) {
      if (processless && file === "lattice-plugin.mjs") {
        if (existsSync(join(examples, plugin, file))) stale.push({ path: join(examples, plugin, file), want: null });
        continue;
      }
      const want = readFileSync(join(root, "plugin-sdk", file), "utf8");
      let have = null;
      try {
        have = readFileSync(join(examples, plugin, file), "utf8");
      } catch {}
      if (have !== want) stale.push({ path: join(examples, plugin, file), want });
    }
  }
  return stale;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const stale = drifted();
  if (process.argv.includes("--check")) {
    for (const { path } of stale) console.error(`stale: ${path} (run node plugin-sdk/scripts/sync-examples.mjs)`);
    process.exit(stale.length ? 1 : 0);
  }
  for (const { path, want } of stale) {
    if (want === null) rmSync(path);
    else writeFileSync(path, want);
  }
}
