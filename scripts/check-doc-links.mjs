#!/usr/bin/env node
/**
 * `node scripts/check-doc-links.mjs`: every relative link in the repository's
 * Markdown documents (README*, CONTRIBUTING, CLAUDE, docs/, gpui/, .github/),
 * written as Markdown links or as HTML src, href and srcset attributes, must point at a file or folder that exists, and a `#fragment` into a
 * Markdown file must name one of its headings. External links are not
 * fetched. Exits 1 and lists each broken link.
 */
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOTS = ["README.md", "README.tr.md", "README.zh-CN.md", "CONTRIBUTING.md", "CLAUDE.md", "CODING_STANDARDS.md", "docs", "gpui", ".github"];
// Vendored trees keep upstream's links; release notes are frozen history whose links may name paths that have since moved.
const SKIP = new Set(["node_modules", "target", "vendor", "patches", "release-notes"]);

/** GitHub's heading slug: lowercase, punctuation dropped, spaces to hyphens. */
function slug(heading) {
  return heading
    .toLowerCase()
    .replace(/<[^>]+>/g, "")
    .replace(/[`*_~]/g, "")
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .trim()
    .replace(/\s/g, "-");
}

export function headingSlugs(markdown) {
  const seen = new Map();
  const out = new Set();
  let fenced = false;
  for (const line of markdown.split("\n")) {
    if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;
    const match = !fenced && line.match(/^#{1,6}\s+(.*?)\s*#*\s*$/);
    if (!match) continue;
    const base = slug(match[1]);
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    out.add(n === 0 ? base : `${base}-${n}`);
  }
  return out;
}

/** Relative link targets in one Markdown text, outside code fences and spans. */
export function linkTargets(markdown) {
  const targets = [];
  let fenced = false;
  for (const raw of markdown.split("\n")) {
    if (/^\s*(```|~~~)/.test(raw)) {
      fenced = !fenced;
      continue;
    }
    if (fenced) continue;
    const line = raw.replace(/`[^`]*`/g, "");
    for (const m of line.matchAll(/!?\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) targets.push(m[1]);
    for (const m of line.matchAll(/^\[[^\]]+\]:\s*(\S+)/g)) targets.push(m[1]);
    for (const m of line.matchAll(/\b(?:src|href)=["']([^"']+)["']/g)) targets.push(m[1]);
    for (const m of line.matchAll(/\bsrcset=["']([^"']+)["']/g)) for (const candidate of m[1].split(",")) targets.push(candidate.trim().split(/\s+/)[0]);
  }
  return targets.filter((t) => !/^([a-z][a-z0-9+.-]*:|\/\/)/i.test(t));
}

function* markdownFiles(path) {
  if (!existsSync(path)) return;
  const stat = statSync(path);
  if (stat.isFile()) {
    if (path.endsWith(".md")) yield path;
    return;
  }
  for (const name of readdirSync(path)) if (!SKIP.has(name)) yield* markdownFiles(join(path, name));
}

export function brokenLinks(root, roots = ROOTS) {
  const broken = [];
  const slugCache = new Map();
  const slugsOf = (file) => {
    if (!slugCache.has(file)) slugCache.set(file, headingSlugs(readFileSync(file, "utf8")));
    return slugCache.get(file);
  };
  for (const entry of roots) {
    for (const file of markdownFiles(resolve(root, entry))) {
      for (const target of linkTargets(readFileSync(file, "utf8"))) {
        const [pathPart, fragment] = target.split("#");
        const dest = pathPart === "" ? file : resolve(dirname(file), decodeURI(pathPart));
        const problem = !existsSync(dest)
          ? "missing"
          : fragment && dest.endsWith(".md") && !slugsOf(dest).has(decodeURI(fragment).toLowerCase())
            ? `no heading #${fragment}`
            : null;
        if (problem) broken.push({ file: relative(root, file), target, problem });
      }
    }
  }
  return broken;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const broken = brokenLinks(root);
  for (const b of broken) console.error(`${b.file}: ${b.target} (${b.problem})`);
  if (broken.length) {
    console.error(`${broken.length} broken documentation link(s).`);
    process.exit(1);
  }
  console.log("Documentation links resolve.");
}
