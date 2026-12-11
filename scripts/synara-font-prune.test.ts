// Intent: the islands' KaTeX fonts keep no woff or ttf behind a woff2 source, including a woff2 that Vite inlined as a data URL (reviewer finding katex-inline-woff2).
import { mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { pruneFallbackFonts } from "./lib/synara-server-prune.mjs";

const roots: string[] = [];
function client(css: string, fonts: string[]) {
  const root = mkdtempSync(join(tmpdir(), "font-prune-"));
  roots.push(root);
  mkdirSync(join(root, "assets"));
  for (const font of fonts) writeFileSync(join(root, "assets", font), "x".repeat(10));
  writeFileSync(join(root, "assets", "katex.css"), css);
  return root;
}
afterEach(() => { for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true }); });

describe("pruneFallbackFonts", () => {
  it("removes the woff and ttf behind a file woff2 and behind an inlined woff2 data URL", () => {
    const css = [
      '@font-face{font-family:A;src:url(./A-Reg-hash1.woff2) format("woff2"),url(./A-Reg-hash2.woff) format("woff"),url(./A-Reg-hash3.ttf) format("truetype")}',
      '@font-face{font-family:S;src:url(data:font/woff2;base64,d09GMg/+AAEAAAAA==) format("woff2"),url(./S-Reg-hash4.woff) format("woff"),url(./S-Reg-hash5.ttf) format("truetype")}',
    ].join("\n");
    const root = client(css, ["A-Reg-hash1.woff2", "A-Reg-hash2.woff", "A-Reg-hash3.ttf", "S-Reg-hash4.woff", "S-Reg-hash5.ttf"]);
    expect(pruneFallbackFonts(root)).toBe(40);
    expect(existsSync(join(root, "assets", "A-Reg-hash1.woff2"))).toBe(true);
    for (const gone of ["A-Reg-hash2.woff", "A-Reg-hash3.ttf", "S-Reg-hash4.woff", "S-Reg-hash5.ttf"]) expect(existsSync(join(root, "assets", gone))).toBe(false);
  });

  it("keeps a face whose first source is not woff2", () => {
    const css = '@font-face{font-family:T;src:url(./T.woff) format("woff"),url(./T.ttf) format("truetype")}';
    const root = client(css, ["T.woff", "T.ttf"]);
    expect(pruneFallbackFonts(root)).toBe(0);
    expect(existsSync(join(root, "assets", "T.woff"))).toBe(true);
  });
});
