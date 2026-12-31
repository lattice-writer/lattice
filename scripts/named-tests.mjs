#!/usr/bin/env node
/**
 * Runs only the tests a dispatch of ci.yml or gpui.yml names
 * (docs/agent-validation.md, "Run only named tests").
 *
 *   NAMED_TESTS=a,b node scripts/named-tests.mjs vitest
 *   NAMED_TESTS=a,b node scripts/named-tests.mjs cargo [cargo test options]
 *
 * The names are typed by hand into a dispatch, so they arrive in the
 * environment, never in a workflow's shell text, and reach vitest and cargo as
 * arguments without a shell. Both pass a run in which a name matched nothing
 * (cargo even when no name did), so each name must match a test that ran.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { isMain } from "./lib/util.mjs";

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

export function parseNames(text) {
  const names = (text ?? "").split(",").map((name) => name.trim()).filter(Boolean);
  if (!names.length) throw new Error("named-tests: no test names");
  // A leading dash would be read as an option of vitest or cargo.
  const bad = names.find((name) => !/^[\w./][\w./:-]*$/.test(name));
  if (bad !== undefined) throw new Error(`named-tests: not a test name: ${JSON.stringify(bad)}`);
  return names;
}

function exec(command, args, { cwd, capture = false } = {}) {
  const result = spawnSync(command, args, { cwd, encoding: "utf8", maxBuffer: 256 * 1024 * 1024, stdio: ["ignore", capture ? "pipe" : "inherit", "inherit"] });
  if (result.error) throw result.error;
  return { status: result.status ?? 1, stdout: result.stdout ?? "" };
}

/** Fails a run that passed while some name matched none of the tests that ran. */
function verdict(names, ran) {
  const unmatched = names.filter((name) => !ran.some((test) => test.includes(name)));
  if (!unmatched.length) return 0;
  console.error(`named-tests: no test ran for ${unmatched.join(", ")}`);
  return 1;
}

function vitest(names, run) {
  const scratch = mkdtempSync(path.join(tmpdir(), "named-tests-"));
  try {
    return reportedVitest(names, run, path.join(scratch, "vitest.json"));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

function reportedVitest(names, run, report) {
  const { status } = run(process.execPath, [path.join(repo, "node_modules/vitest/vitest.mjs"), "run", "--reporter=default", "--reporter=json", `--outputFile=${report}`, ...names], { cwd: repo });
  if (status) return status;
  const ran = JSON.parse(readFileSync(report, "utf8"))
    .testResults.filter((file) => file.assertionResults.some((test) => test.status === "passed" || test.status === "failed"))
    .map((file) => path.relative(repo, file.name).split(path.sep).join("/"));
  return verdict(names, ran);
}

function cargo(names, options, run) {
  const test = (rest, capture) => run("cargo", ["test", ...options, "--no-fail-fast", "--", ...rest], { capture });
  // Listed before running, to tell an ignored test, which a filter matches but
  // which does not run, from one that does.
  const listed = [];
  for (const which of [[], ["--ignored"]]) {
    const { status, stdout } = test([...which, "--list", "--format", "terse"], true);
    if (status) return status;
    listed.push([...stdout.matchAll(/^(.+): test\r?$/gm)].map((match) => match[1]));
  }
  const [all, ignored] = listed;
  const skipped = new Set(ignored);
  const missing = verdict(names, all.filter((name) => !skipped.has(name)));
  return missing || test(names).status;
}

/** The exit code of a named run. `run` stands in for the processes in tests. */
export function namedTests(kind, text, options = [], run = exec) {
  const names = parseNames(text);
  if (kind === "vitest") return vitest(names, run);
  if (kind === "cargo") return cargo(names, options, run);
  throw new Error(`named-tests: unknown kind ${kind}`);
}

if (isMain(import.meta.url)) {
  const [kind, ...options] = process.argv.slice(2);
  process.exit(namedTests(kind, process.env.NAMED_TESTS, options));
}
