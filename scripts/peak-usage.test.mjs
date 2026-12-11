// @vitest-environment node
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { parsePs, summarize, treeUsage } from "./peak-usage.mjs";

const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "peak-usage.mjs");

// Rows as `ps -A -o pid=,ppid=,rss=,pcpu=` prints them: a build (100) running
// two compiles, one with a child of its own, beside an unrelated process (7).
const PS = `
  100     1   20480   5.0
  101   100  614400  98.5
  102   100  409600  97.0
  103   101  102400  50.0
    7     1 8388608 400.0
`;

describe("treeUsage", () => {
  it("sums the command and its descendants, never another process", () => {
    expect(treeUsage(parsePs(PS), 100)).toEqual({ rssMiB: (20480 + 614400 + 409600 + 102400) / 1024, cores: (5 + 98.5 + 97 + 50) / 100, processes: 4 });
  });

  it("is empty for a process that is gone", () => {
    expect(treeUsage(parsePs(PS), 999)).toEqual({ rssMiB: 0, cores: 0, processes: 0 });
  });
});

describe("summarize", () => {
  it("reports the peaks and the mean, not the last sample", () => {
    const samples = [{ rssMiB: 100, cores: 1 }, { rssMiB: 900.4, cores: 3.5 }, { rssMiB: 300, cores: 0.5 }];
    expect(summarize(samples, 3.2)).toEqual({ seconds: 3, samples: 3, peakRssMiB: 900, peakCores: 3.5, meanCores: 1.7 });
  });
});

describe.skipIf(process.platform === "win32")("peak-usage.mjs", () => {
  it("passes the command's exit status through and writes its summary", () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "peak-usage-"));
    try {
      const out = path.join(dir, "usage.json");
      const run = spawnSync(process.execPath, [script, "--interval", "0.1", "--out", out, "--", "sh", "-c", "sleep 1; exit 3"], { encoding: "utf8" });
      expect(run.status).toBe(3);
      expect(run.stderr).toMatch(/^peak-usage: peak \d+ MiB resident and [\d.]+ cores/m);
      const summary = JSON.parse(readFileSync(out, "utf8"));
      expect(summary.status).toBe(3);
      expect(summary.samples).toBeGreaterThan(2);
      expect(summary.peakRssMiB).toBeGreaterThan(0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
