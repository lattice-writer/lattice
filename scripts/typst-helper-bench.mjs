#!/usr/bin/env node
/**
 * `node scripts/typst-helper-bench.mjs <helper> [<helper> ...] [--rounds N]`:
 * times the live-preview recompile of the Typst helper (`lattice-typst`), the
 * request the app sends on every keystroke. Each helper is started on a scratch
 * project holding one 120-page document of paragraphs, headings, math and
 * a table. One compile warms it (fonts, the first world), then each round sends
 * a compile with the editor's overlay changed by one character and times the
 * reply. Rounds alternate between the helpers, so a busy machine hits all of
 * them alike. Prints each helper's median and range in milliseconds.
 */
import { spawn } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";

const args = process.argv.slice(2);
const roundsAt = args.indexOf("--rounds");
const rounds = roundsAt >= 0 ? Number(args.splice(roundsAt, 2)[1]) : 30;
if (args.length === 0 || !(rounds >= 3)) {
  console.error("usage: node scripts/typst-helper-bench.mjs <helper> [<helper> ...] [--rounds N>=3]");
  process.exit(1);
}

function document(edit) {
  const parts = ['#set page(width: 14cm, height: 20cm)', '#set text(size: 10pt)'];
  for (let chapter = 0; chapter < 120; chapter++) {
    parts.push(`= Chapter ${chapter}`, "");
    for (let paragraph = 0; paragraph < 3; paragraph++) {
      parts.push(`Paragraph ${paragraph} of chapter ${chapter}: ${"the quick brown fox jumps over the lazy dog ".repeat(14)}$ sum_(k=1)^n k^2 = (n(n+1)(2n+1))/6 $.`, "");
    }
    parts.push(`#table(columns: 3, [a], [b], [c], [${chapter}], [${chapter * 2}], [${chapter * 3}])`, "#pagebreak()");
  }
  parts.push(`Edit ${edit}`);
  return parts.join("\n");
}

const root = mkdtempSync(path.join(process.env.BENCH_TMP ?? os.tmpdir(), "typst-bench-"));
mkdirSync(root, { recursive: true });
writeFileSync(path.join(root, "main.typ"), document(0));

function start(binary) {
  const child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = readline.createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  return {
    child,
    async next() {
      const { value, done } = await lines.next();
      if (done) throw new Error(`${binary} closed its output`);
      return JSON.parse(value);
    },
    send(request) { child.stdin.write(`${JSON.stringify(request)}\n`); },
  };
}

async function compile(helper, edit) {
  const started = performance.now();
  helper.send({ compile: { root, document: "main.typ", overlay: { "main.typ": document(edit) } } });
  const reply = await helper.next();
  const ms = performance.now() - started;
  if (JSON.stringify(reply).includes('"success":false')) throw new Error(`a compile failed: ${JSON.stringify(reply).slice(0, 300)}`);
  return ms;
}

const helpers = [];
for (const binary of args) {
  const helper = start(binary);
  await helper.next();
  await compile(helper, 0);
  helpers.push({ binary, helper, times: [] });
}
for (let round = 1; round <= rounds; round++) {
  for (const entry of round % 2 ? helpers : [...helpers].reverse()) {
    entry.times.push(await compile(entry.helper, round));
  }
}
for (const { binary, helper, times } of helpers) {
  helper.child.stdin.end();
  const sorted = [...times].sort((a, b) => a - b);
  const median = sorted[Math.floor(sorted.length / 2)];
  console.log(`${binary}: median ${median.toFixed(0)} ms, range ${sorted[0].toFixed(0)}-${sorted.at(-1).toFixed(0)} ms over ${rounds} compiles`);
}
rmSync(root, { recursive: true, force: true });
