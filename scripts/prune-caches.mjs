#!/usr/bin/env node
// Deletes the main branch's superseded Actions caches (cache-prune.yml).
//
// A cache keyed by a lockfile or a day is replaced under a new key, and the old
// one keeps its gigabytes until GitHub evicts it. The repository holds 10 GB;
// past that GitHub evicts by last access, and that took the MiKTeX tree, which
// sent Windows jobs to the network for it.
//
//   node scripts/prune-caches.mjs [--dry-run]
//
// Needs GH_TOKEN with `actions: write` and GITHUB_REPOSITORY (owner/name).
import { execFileSync } from "node:child_process";
import { parseArgs } from "node:util";
import { isMain } from "./lib/util.mjs";

const MAIN = "refs/heads/main";

// Each captures a family: the part of the key that stays when its lockfile or
// day changes. A key that matches none (sccache, MiKTeX, bun) is never
// deleted. rust-cache ends a key with an environment hash (toolchain, flags)
// and a lockfile hash; both go, or a toolchain update would leave its
// predecessor behind.
const FAMILIES = [
  /^(v0-rust-.+)-[0-9a-f]{8}-[0-9a-f]{8}$/,
  /^(pnpm-store-.+)-[0-9a-f]{64}$/,
  /^(vitest-fs-\d+)-[0-9a-f]{64}-\d{4}-\d{2}-\d{2}$/,
  /^(synara-runtime-.+)-[0-9a-f]{64}$/,
];
const PREFIXES = ["v0-rust-", "pnpm-store-", "vitest-fs-", "synara-runtime-"];

/**
 * The entries of a cache listing that a newer one of the same family on main
 * replaces. Other refs' caches are left alone: nothing later restores them
 * from here, and they expire on their own.
 *
 * @param {{ id: number, ref: string, key: string, created_at: string }[]} caches
 */
export function superseded(caches) {
  const newest = new Map();
  const old = [];
  for (const cache of caches) {
    if (cache.ref !== MAIN) continue;
    const family = FAMILIES.map((pattern) => pattern.exec(cache.key)?.[1]).find(Boolean);
    if (!family) continue;
    const kept = newest.get(family);
    if (!kept) {
      newest.set(family, cache);
      continue;
    }
    const newer = Date.parse(cache.created_at) > Date.parse(kept.created_at);
    old.push(newer ? kept : cache);
    if (newer) newest.set(family, cache);
  }
  return old;
}

function gh(...args) {
  return execFileSync("gh", ["api", ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], maxBuffer: 64 * 1024 * 1024 });
}

// By prefix, because the whole listing is thousands of sccache entries and
// every page counts against the job token's hourly limit.
function list(repo, prefix) {
  const out = gh("--paginate", `repos/${repo}/actions/caches?ref=${MAIN}&key=${prefix}&per_page=100`, "--jq", ".actions_caches[]");
  return out.split("\n").filter(Boolean).map((line) => JSON.parse(line));
}

function main() {
  const { values } = parseArgs({ options: { "dry-run": { type: "boolean", default: false } } });
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo) throw new Error("GITHUB_REPOSITORY is not set");
  const old = superseded(PREFIXES.flatMap((prefix) => list(repo, prefix)));
  for (const cache of old) {
    console.log(`${values["dry-run"] ? "would delete" : "delete"} ${cache.key} (${Math.round(cache.size_in_bytes / 1e6)} MB)`);
    if (values["dry-run"]) continue;
    try {
      gh("--method", "DELETE", `repos/${repo}/actions/caches/${cache.id}`);
    } catch (error) {
      // GitHub may evict an entry between the listing and here.
      if (!String(error.stderr).includes("HTTP 404")) throw error;
    }
  }
  console.log(`${old.length} superseded cache(s)`);
}

if (isMain(import.meta.url)) main();
