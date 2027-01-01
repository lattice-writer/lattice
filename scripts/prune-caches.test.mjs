// Intent: the repository's Actions caches stay under GitHub's 10 GB, so the
// MiKTeX tree and the sccache entries survive between main runs. Pruning may
// only take a cache that a newer one of its family replaces.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { superseded } from "./prune-caches.mjs";

const hex = (length) => fc.string({ unit: fc.constantFrom(..."0123456789abcdef"), minLength: length, maxLength: length });
const day = fc.integer({ min: 1, max: 28 }).map((d) => `2026-12-${String(d).padStart(2, "0")}`);

// Key shapes as the repository's listing showed them on 2026-12-31. Each entry
// is one family: the keys it takes as lockfiles, toolchains and days change.
const rust = (job) => fc.tuple(hex(8), hex(8)).map(([env, lock]) => `v0-rust-${job}-${env}-${lock}`);
const pnpm = (runner) => hex(64).map((lock) => `pnpm-store-${runner}-.-${lock}`);
const vitest = (shard) => fc.tuple(hex(64), day).map(([lock, d]) => `vitest-fs-${shard}-${lock}-${d}`);
const FAMILIES = [
  rust("rust-Darwin-arm64"),
  rust("rust-linux-Linux-x64"),
  rust("rust-windows-Windows_NT-x64"),
  rust("x86_64-pc-windows-msvc-installer-Windows_NT-x64"),
  pnpm("Linux-X64"),
  pnpm("Windows-X64"),
  pnpm("macOS-ARM64"),
  vitest(1),
  vitest(2),
  hex(64).map((hash) => `synara-runtime-macOS-ARM64-${hash}`),
];
const OTHERS = fc.oneof(
  hex(64).map((hash) => `sccache/${hash[0]}/${hash[1]}/${hash[2]}/${hash}`),
  fc.constantFrom("miktex-Windows-v3", "miktex-Windows-v2", "bun-WCIZkzNaVAqjKjn9kmK8w8T8JV4="),
);

const MAIN = "refs/heads/main";
const copy = (key) => fc.record({ key, created: fc.integer({ min: 0, max: 1_000_000 }) });

// One main branch's listing with what must go worked out as it is built: in
// each family, every copy but the latest.
const listing = fc
  .record({
    families: fc.tuple(...FAMILIES.map((key) => fc.uniqueArray(copy(key), { maxLength: 4, selector: (c) => c.created }))),
    others: fc.array(copy(OTHERS), { maxLength: 8 }),
    elsewhere: fc.array(
      fc.record({ ref: fc.constantFrom("refs/tags/v0.42.1", "refs/heads/tmp/check-windows"), entry: copy(fc.oneof(...FAMILIES)) }),
      { maxLength: 6 },
    ),
    order: fc.infiniteStream(fc.nat()),
  })
  .map(({ families, others, elsewhere, order }) => {
    const entries = [
      ...families.flatMap((copies) => {
        const latest = Math.max(...copies.map((c) => c.created));
        return copies.map((c) => ({ ...c, ref: MAIN, goes: c.created < latest }));
      }),
      ...others.map((c) => ({ ...c, ref: MAIN, goes: false })),
      ...elsewhere.map(({ ref, entry }) => ({ ...entry, ref, goes: false })),
    ];
    return entries
      .map((entry) => [order.next().value, entry])
      .sort(([a], [b]) => a - b)
      .map(([, { key, ref, created, goes }], id) => ({
        goes,
        cache: { id, key, ref, created_at: new Date(Date.UTC(2026, 11, 1) + created * 1000).toISOString() },
      }));
  });

describe("superseded", () => {
  it("takes every copy but the latest of each family on main, and nothing else", () => {
    fc.assert(
      fc.property(listing, (entries) => {
        const taken = superseded(entries.map((e) => e.cache)).map((c) => c.id);
        expect(taken.sort((a, b) => a - b)).toEqual(entries.filter((e) => e.goes).map((e) => e.cache.id));
      }),
      { seed: 1265, numRuns: 500 },
    );
  });
});
