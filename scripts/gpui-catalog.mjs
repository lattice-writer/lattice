#!/usr/bin/env node
// The one writer for the GPUI app's own translation catalogs
// (`gpui/crates/lattice-i18n/locales/zh-CN/*.po`), and the read-only check
// that holds them to the same rules.
//
// The rules, from `lattice-i18n`'s own tests: each file is sorted by
// (msgid, msgctxt) in byte order; a key is in one file only; and a key the
// Tauri app's Lingui catalog (`src/locales/zh-CN/messages.po`) already
// translates is not repeated, because the app reads both and the shared
// translation must stay the single source. Placing entries by hand broke the
// sort order four times in one week, so people add through this script:
//
//   node scripts/gpui-catalog.mjs add <area> --msgid "Build" --msgstr "编译" --ref lattice-gpui/src/a.rs [--msgctxt tab]
//   node scripts/gpui-catalog.mjs add <area> --entries entries.json    a JSON array of { msgid, msgstr, ref?, msgctxt? }
//   node scripts/gpui-catalog.mjs sort [<area>...]                     rewrite files in order
//   node scripts/gpui-catalog.mjs --check                              read-only; exits 1 with every violation
//
// `add` never overwrites a translation. A key Lingui already translates is
// not written; it is reported as shared, and as a conflict (exit 1) when the
// wanted msgstr differs from Lingui's. A key already in a GPUI file is
// reported the same way. `<area>` is the file's name without `.po`; a new
// name creates the file.

import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  compareKeys, isHeader, keyOf, parseBlocks, renderBlocks, renderEntry, sortBlocks,
} from "./lib/po-blocks.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const GPUI_DIR = join(ROOT, "gpui/crates/lattice-i18n/locales/zh-CN");

const describe = ({ msgid, msgctxt }) => (msgctxt ? `${JSON.stringify(msgid)} (context ${JSON.stringify(msgctxt)})` : JSON.stringify(msgid));

function loadLingui(root) {
  const catalog = new Map();
  for (const block of parseBlocks(readFileSync(join(root, "src/locales/zh-CN/messages.po"), "utf8"))) {
    if (!isHeader(block)) catalog.set(keyOf(block), block);
  }
  return catalog;
}

function loadGpui(dir) {
  const files = new Map();
  for (const name of readdirSync(dir).filter((file) => file.endsWith(".po")).sort()) {
    files.set(name.slice(0, -3), parseBlocks(readFileSync(join(dir, name), "utf8")));
  }
  return files;
}

/** Every violation of the catalog rules, as sentences naming file and key. */
export function checkCatalogs({ gpui, lingui }) {
  const problems = [];
  const seen = new Map();
  for (const [area, blocks] of gpui) {
    const entries = blocks.filter((block) => !isHeader(block));
    entries.forEach((entry, index) => {
      if (index > 0 && compareKeys(entries[index - 1], entry) > 0) {
        problems.push(`${area}.po: ${describe(entry)} is out of order, after ${describe(entries[index - 1])}; run \`node scripts/gpui-catalog.mjs sort ${area}\``);
      }
      const other = seen.get(keyOf(entry));
      if (other !== undefined) problems.push(`${describe(entry)} is in both ${other}.po and ${area}.po`);
      else seen.set(keyOf(entry), area);
      const shared = lingui.get(keyOf(entry));
      if (shared) {
        problems.push(entry.msgstr === shared.msgstr
          ? `${area}.po: ${describe(entry)} repeats the shared Lingui translation; remove it from ${area}.po`
          : `${area}.po: ${describe(entry)} is translated differently here (${JSON.stringify(entry.msgstr)}) and in Lingui (${JSON.stringify(shared.msgstr)}); the shared one is the app's, so remove this entry or change the source string`);
      }
    });
  }
  return problems;
}

/**
 * Place `wanted` entries into the area's catalog. Returns the new file's
 * blocks and a report of what each entry became: `added`, `shared`
 * (Lingui already has it, same text), or `conflict`.
 */
export function addEntries({ gpui, lingui, area, wanted }) {
  const blocks = [...(gpui.get(area) ?? [])];
  const report = [];
  const taken = new Map();
  for (const [name, list] of gpui) for (const block of list) taken.set(keyOf(block), { area: name, block });
  for (const entry of wanted) {
    const key = keyOf({ msgid: entry.msgid, msgctxt: entry.msgctxt ?? "" });
    const shared = lingui.get(key);
    const existing = taken.get(key);
    if (shared) {
      report.push(entry.msgstr === shared.msgstr || entry.msgstr === undefined
        ? { status: "shared", entry, note: "Lingui already translates it; not written" }
        : { status: "conflict", entry, note: `Lingui translates it as ${JSON.stringify(shared.msgstr)}, not ${JSON.stringify(entry.msgstr)}; not written` });
    } else if (existing) {
      report.push(existing.block.msgstr === entry.msgstr
        ? { status: "shared", entry, note: `already in ${existing.area}.po; not written` }
        : { status: "conflict", entry, note: `${existing.area}.po translates it as ${JSON.stringify(existing.block.msgstr)}, not ${JSON.stringify(entry.msgstr)}; not written` });
    } else if (!entry.msgstr) {
      report.push({ status: "conflict", entry, note: "no translation given and none shared; not written" });
    } else {
      const block = renderEntry(entry);
      blocks.push(block);
      taken.set(key, { area, block });
      report.push({ status: "added", entry, note: `placed in ${area}.po` });
    }
  }
  return { blocks: sortBlocks(blocks), report };
}

function parseArgs(argv) {
  const flags = {};
  const positional = [];
  for (let index = 0; index < argv.length; index++) {
    const arg = argv[index];
    if (arg.startsWith("--") && !["--check"].includes(arg)) flags[arg.slice(2)] = argv[++index];
    else if (arg === "--check") flags.check = true;
    else positional.push(arg);
  }
  return { flags, positional };
}

function main(argv) {
  const { flags, positional } = parseArgs(argv);
  const lingui = loadLingui(ROOT);
  const gpui = loadGpui(GPUI_DIR);
  if (flags.check) {
    const problems = checkCatalogs({ gpui, lingui });
    if (problems.length === 0) {
      console.log(`gpui-catalog: ${gpui.size} catalogs sorted, each string once, none repeating Lingui.`);
      return 0;
    }
    console.error(`gpui-catalog: ${problems.length} problem(s):`);
    for (const problem of problems) console.error(`  ${problem}`);
    return 1;
  }
  const [command, ...areas] = positional;
  if (command === "sort") {
    for (const area of areas.length ? areas : [...gpui.keys()]) {
      if (!gpui.has(area)) { console.error(`no catalog ${area}.po`); return 2; }
      const text = renderBlocks(sortBlocks(gpui.get(area)));
      writeFileSync(join(GPUI_DIR, `${area}.po`), text);
    }
    return 0;
  }
  if (command === "add" && areas.length === 1) {
    const [area] = areas;
    const wanted = flags.entries
      ? JSON.parse(readFileSync(resolve(flags.entries), "utf8"))
      : [{ msgid: flags.msgid, msgctxt: flags.msgctxt, msgstr: flags.msgstr, ref: flags.ref }];
    if (wanted.some((entry) => typeof entry.msgid !== "string" || entry.msgid === "")) {
      console.error("every entry needs a msgid");
      return 2;
    }
    const { blocks, report } = addEntries({ gpui, lingui, area, wanted });
    if (report.some((item) => item.status === "added") || !existsSync(join(GPUI_DIR, `${area}.po`))) {
      writeFileSync(join(GPUI_DIR, `${area}.po`), renderBlocks(blocks));
    }
    for (const { status, entry, note } of report) console.log(`${status}: ${describe({ msgid: entry.msgid, msgctxt: entry.msgctxt ?? "" })}: ${note}`);
    return report.some((item) => item.status === "conflict") ? 1 : 0;
  }
  console.error("usage: gpui-catalog.mjs add <area> (--msgid … --msgstr … [--ref …] [--msgctxt …] | --entries file.json) | sort [<area>…] | --check");
  return 2;
}

// Realpaths: a script reached through a symlinked folder (macOS /var) is still the entry point.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) process.exit(main(process.argv.slice(2)));
