#!/usr/bin/env node
/**
 * The user guide (docs/guide/): English pages at its root, the same pages in
 * Simplified Chinese under zh-CN/, and the screenshots and diagrams both use
 * in images/. The Markdown reads as it is on GitHub; this script also renders
 * it to the static pages the website serves at
 * https://lattice-writer.github.io/lattice/guide/
 * (published by .github/workflows/user-guide.yml), which Help ▸ User Guide
 * opens in both apps.
 *
 * Usage:
 *   node scripts/user-guide.mjs --check
 *       Every English page has its Chinese page and the other way round, and
 *       every link and image a page names exists. scripts/user-guide.test.ts
 *       runs the same check.
 *   node scripts/user-guide.mjs --out DIR
 *       Check, then render the site into DIR: README.md becomes index.html,
 *       every other page NAME.md becomes NAME.html, each language gets its
 *       search-index.js, and search.js and images/ are copied beside them.
 */
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, posix, relative, sep } from "node:path";
import { Marked } from "marked";
import { isMain, projectRoot } from "./lib/util.mjs";
import { BRAND_MARK, CALLOUT_ICONS, SEARCH_SCRIPT, STYLE, THEME_ICON } from "./lib/user-guide-assets.mjs";

export const GUIDE_DIR = join(projectRoot, "docs/guide");
const LANGUAGES = [
  {
    code: "en",
    dir: "",
    name: "English",
    title: "Lattice User Guide",
    search: "Search the guide",
    noResults: "No pages match.",
    contents: "Contents",
    onThisPage: "On this page",
    previous: "Previous",
    next: "Next",
    copy: "Copy",
    copied: "Copied",
    themeToggle: "Toggle light or dark theme",
    callouts: { note: "Note", tip: "Tip", important: "Important", warning: "Warning", caution: "Caution" },
  },
  {
    code: "zh-CN",
    dir: "zh-CN",
    name: "简体中文",
    title: "Lattice 使用指南",
    search: "搜索指南",
    noResults: "没有匹配的页面。",
    contents: "目录",
    onThisPage: "本页目录",
    previous: "上一页",
    next: "下一页",
    copy: "复制",
    copied: "已复制",
    themeToggle: "切换浅色或深色主题",
    callouts: { note: "说明", tip: "提示", important: "重要", warning: "注意", caution: "警告" },
  },
];
const EXTERNAL = /^[a-z][a-z0-9+.-]*:/i;

const pagesIn = (dir) => readdirSync(join(GUIDE_DIR, dir)).filter((name) => name.endsWith(".md")).sort();

/** The file a page path becomes on the website: README.md is the folder's index. */
const htmlName = (path) => path.replace(/(^|\/)README\.md$/, "$1index.html").replace(/\.md$/, ".html");

/** Relative link and image targets as written, anchors dropped. */
function localTargets(markdown) {
  const targets = [];
  for (const match of markdown.matchAll(/!?\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
    const target = match[1];
    if (EXTERNAL.test(target) || target.startsWith("#")) continue;
    targets.push(target.split("#")[0]);
  }
  return targets;
}

/** What would break the guide on GitHub or on the website; empty when nothing would. */
export function checkGuide() {
  const problems = [];
  const [english, chinese] = LANGUAGES.map((language) => pagesIn(language.dir));
  for (const page of english) if (!chinese.includes(page)) problems.push(`zh-CN/${page} is missing (the Chinese page of ${page})`);
  for (const page of chinese) if (!english.includes(page)) problems.push(`${page} is missing (the English page of zh-CN/${page})`);
  const usedImages = new Set();
  for (const language of LANGUAGES) {
    for (const page of pagesIn(language.dir)) {
      const path = posix.join(language.dir, page);
      for (const target of localTargets(readFileSync(join(GUIDE_DIR, path), "utf8"))) {
        const resolved = join(GUIDE_DIR, language.dir, target);
        const inGuide = relative(GUIDE_DIR, resolved).split(sep).join("/");
        if (inGuide.startsWith("..")) problems.push(`${path} links to ${target}, outside the guide, which the website does not carry`);
        else if (!existsSync(resolved)) problems.push(`${path} links to ${target}, which does not exist`);
        else if (inGuide.startsWith("images/")) usedImages.add(inGuide);
      }
    }
  }
  for (const image of readdirSync(join(GUIDE_DIR, "images"))) {
    if (!usedImages.has(`images/${image}`)) problems.push(`images/${image} is not used by any page`);
  }
  return problems;
}

const escapeHtml = (text) => text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

/** GitHub's heading anchors, so a link to page.md#section works in both places. */
const slug = (html) => html.replace(/<[^>]+>/g, "").toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s/g, "-");

/** Transform GitHub/Obsidian-style callout blockquotes (`> [!TIP]`) into styled cards. */
function transformCallouts(html, language) {
  return html.replace(
    /<blockquote>\s*<p>\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\](?:<br\s*\/?>|\s+)([\s\S]*?)<\/blockquote>/gi,
    (_, rawKind, rest) => {
      const kind = rawKind.toLowerCase();
      const label = language.callouts[kind] ?? rawKind;
      return `<div class="callout callout-${kind}" role="note"><div class="callout-title">${CALLOUT_ICONS[kind] ?? ""}<span>${escapeHtml(label)}</span></div><div class="callout-body"><p>${rest}</div></div>`;
    },
  );
}

/** Inline local `images/diagram-*.svg` figures so they follow the page's light/dark theme toggle. */
function inlineDiagrams(html) {
  return html.replace(
    /<p><img src="(?:\.\.\/)?(images\/diagram-[a-z0-9-]+\.svg)" alt="([^"]*)"(?:\s*\/)?><\/p>/gi,
    (match, relPath, alt) => {
      const fullPath = join(GUIDE_DIR, relPath);
      if (!existsSync(fullPath)) return match;
      const svg = readFileSync(fullPath, "utf8").trim();
      const caption = alt ? `<figcaption>${alt}</figcaption>` : "";
      return `<figure class="diagram">${svg}${caption}</figure>`;
    },
  );
}

function renderer() {
  const marked = new Marked({ gfm: true });
  marked.use({
    walkTokens(token) {
      if ((token.type === "link" || token.type === "image") && !EXTERNAL.test(token.href) && !token.href.startsWith("#")) {
        const [path, hash] = token.href.split("#");
        token.href = htmlName(path) + (hash ? `#${hash}` : "");
      }
    },
    renderer: {
      heading({ tokens, depth }) {
        const inner = this.parser.parseInline(tokens);
        const id = slug(inner);
        const anchor = depth >= 2 && depth <= 3 ? `<a class="anchor" href="#${id}" aria-hidden="true">#</a>` : "";
        return `<h${depth} id="${id}">${inner}${anchor}</h${depth}>\n`;
      },
      code({ text, lang }) {
        const cleanLang = (lang ?? "").trim().split(/\s+/)[0] ?? "";
        const dataLang = cleanLang ? ` data-lang="${escapeHtml(cleanLang)}"` : "";
        return `<pre${dataLang}><code>${escapeHtml(text)}</code></pre>\n`;
      },
    },
  });
  return marked;
}

/**
 * The contents page's links in order, grouped by the README's `## ` headings
 * (Getting started, Writing, …): the sidebar every page in that language
 * shows. Links above the first heading form a group with no title.
 */
function contents(language) {
  const readme = readFileSync(join(GUIDE_DIR, language.dir, "README.md"), "utf8");
  const groups = [{ title: null, pages: [] }];
  for (const line of readme.split("\n")) {
    const heading = line.match(/^##\s+(.+?)\s*$/);
    if (heading) {
      groups.push({ title: heading[1], pages: [] });
      continue;
    }
    const link = line.match(/^\s*(?:\d+\.|-)\s+\[([^\]]+)\]\(([^)#\s]+\.md)\)/);
    if (link) groups.at(-1).pages.push({ title: link[1], page: link[2] });
  }
  return groups.filter((group) => group.pages.length > 0);
}

const stripTags = (html) =>
  html
    .replace(/<a class="anchor"[^>]*>#<\/a>/g, "")
    .replace(/<\/?(?:a|code|em|kbd|strong)\b[^>]*>/g, "")
    .replace(/<[^>]+>/g, " ")
    .replace(/&(amp|lt|gt|quot|#39);/g, (_, name) => ({ amp: "&", lt: "<", gt: ">", quot: '"', "#39": "'" })[name])
    .replace(/\s+/g, " ")
    .trim();

/**
 * A page's sections for the search: one entry per h1–h3 with the text up to
 * the next heading, so a hit links to its section rather than the page top.
 */
function sections(page, pageTitle, body) {
  const entries = [];
  let current = { href: htmlName(page), title: pageTitle, text: "" };
  for (const part of body.split(/(<h[1-3] id="[^"]*">[\s\S]*?<\/h[1-3]>)/)) {
    const heading = part.match(/^<h([1-3]) id="([^"]*)">([\s\S]*?)<\/h[1-3]>$/);
    if (!heading) {
      current.text += ` ${stripTags(part)}`;
      continue;
    }
    entries.push(current);
    const title = stripTags(heading[3]);
    current = heading[1] === "1"
      ? { href: htmlName(page), title, text: "" }
      : { href: `${htmlName(page)}#${heading[2]}`, title: `${pageTitle} › ${title}`, text: "" };
  }
  entries.push(current);
  return entries.filter((entry) => entry.text.trim()).map((entry) => ({ ...entry, text: entry.text.trim() }));
}

/** Extract h2 and h3 headings for the right-hand On this page rail. */
function pageToc(body) {
  const items = [];
  for (const match of body.matchAll(/<h([23]) id="([^"]*)">([\s\S]*?)<\/h[23]>/g)) {
    items.push({ depth: Number(match[1]), id: match[2], text: stripTags(match[3]) });
  }
  return items;
}

function pageHtml({ language, page, body, groups }) {
  const heading = stripTags(body.match(/<h1[^>]*>([\s\S]*?)<\/h1>/)?.[1] ?? language.title);
  const title = heading === language.title ? heading : `${heading} · ${language.title}`;
  const other = LANGUAGES.find((candidate) => candidate !== language);
  const toRoot = language.dir ? "../" : "";
  const otherHref = `${toRoot}${other.dir ? `${other.dir}/` : ""}${htmlName(page)}`;
  const link = (entry) => {
    const current = entry.page === page ? ' aria-current="page"' : "";
    return `<li><a href="${htmlName(entry.page)}"${current}>${escapeHtml(entry.title)}</a></li>`;
  };
  const nav = groups
    .map((group) => (group.title ? `<h2>${escapeHtml(group.title)}</h2>` : "") + `<ol>${group.pages.map(link).join("")}</ol>`)
    .join("");
  const tocItems = page === "README.md" ? [] : pageToc(body);
  const tocHtml = tocItems.length >= 2
    ? `<aside class="toc" aria-label="${escapeHtml(language.onThisPage)}"><div class="toc-title">${escapeHtml(language.onThisPage)}</div><ol>${tocItems.map((item) => `<li class="toc-h${item.depth}"><a href="#${item.id}">${escapeHtml(item.text)}</a></li>`).join("")}</ol></aside>\n`
    : `<aside class="toc toc-empty" aria-hidden="true"></aside>\n`;
  // Previous and next follow the sidebar, the contents page first.
  const order = [{ title: language.title, page: "README.md" }, ...groups.flatMap((group) => group.pages)];
  const at = order.findIndex((entry) => entry.page === page);
  const step = (entry, rel, label) =>
    entry ? `<a rel="${rel}" href="${htmlName(entry.page)}"><small>${label}</small><span>${escapeHtml(entry.title)}</span></a>` : "<span></span>";
  const pager = at < 0 ? "" : `<footer class="pager">${step(order[at - 1], "prev", language.previous)}${step(order[at + 1], "next", language.next)}</footer>\n`;
  const mainClass = page === "README.md" ? ' class="home-page"' : "";
  return `<!doctype html>
<html lang="${language.code}" data-copy="${escapeHtml(language.copy)}" data-copied="${escapeHtml(language.copied)}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)}</title>
<link rel="alternate" hreflang="${other.code}" href="${otherHref}">
<script>try{const t=localStorage.getItem("lattice-guide-theme");if(t==="dark"||t==="light")document.documentElement.dataset.theme=t;}catch{}</script>
<style>${STYLE}</style>
<script src="search-index.js" defer></script>
<script src="${toRoot}search.js" defer></script>
</head>
<body>
<header>
<a class="home" href="index.html">${BRAND_MARK}<span>${escapeHtml(language.title)}</span></a>
<div class="search" role="search">
<input type="search" id="search" placeholder="${escapeHtml(language.search)}" aria-label="${escapeHtml(language.search)}" autocomplete="off" spellcheck="false" data-empty="${escapeHtml(language.noResults)}">
<kbd class="search-hint" aria-hidden="true">⌘K</kbd>
<ol id="results" hidden></ol>
</div>
<div class="header-actions">
<button type="button" id="theme-toggle" class="icon-btn" aria-label="${escapeHtml(language.themeToggle)}" title="${escapeHtml(language.themeToggle)}">${THEME_ICON}</button>
<a class="language" href="${otherHref}" hreflang="${other.code}" lang="${other.code}">${other.name}</a>
</div>
</header>
<div class="layout">
<nav aria-label="${escapeHtml(language.contents)}">${nav}</nav>
<main${mainClass}>
${body}${pager}</main>
${tocHtml}</div>
</body>
</html>
`;
}

/**
 * Render the guide into `out`, replacing whatever is there: each language's
 * pages and search index (search-index.js), the search script and images/.
 */
export function renderGuide(out) {
  rmSync(out, { recursive: true, force: true });
  const marked = renderer();
  for (const language of LANGUAGES) {
    const groups = contents(language);
    const titles = new Map(groups.flatMap((group) => group.pages).map((entry) => [entry.page, entry.title]));
    const index = [];
    mkdirSync(join(out, language.dir), { recursive: true });
    for (const page of pagesIn(language.dir)) {
      const parsed = marked.parse(readFileSync(join(GUIDE_DIR, language.dir, page), "utf8"));
      const body = inlineDiagrams(transformCallouts(parsed, language));
      writeFileSync(join(out, language.dir, htmlName(page)), pageHtml({ language, page, body, groups }));
      index.push(...sections(page, titles.get(page) ?? language.title, body));
    }
    writeFileSync(join(out, language.dir, "search-index.js"), `window.LATTICE_GUIDE_INDEX = ${JSON.stringify(index)};\n`);
  }
  writeFileSync(join(out, "search.js"), SEARCH_SCRIPT);
  cpSync(join(GUIDE_DIR, "images"), join(out, "images"), { recursive: true });
}

if (isMain(import.meta.url)) {
  const args = process.argv.slice(2);
  const outIndex = args.indexOf("--out");
  if (outIndex < 0 && !args.includes("--check")) {
    console.error("Usage: node scripts/user-guide.mjs --check | --out DIR");
    process.exit(2);
  }
  const problems = checkGuide();
  if (problems.length > 0) {
    console.error(`The user guide has ${problems.length} problem(s):\n${problems.map((problem) => `  - ${problem}`).join("\n")}`);
    process.exit(1);
  }
  if (outIndex >= 0) {
    const out = args[outIndex + 1];
    if (!out) throw new Error("--out needs a directory");
    renderGuide(out);
    console.log(`Rendered the user guide into ${out}.`);
  } else {
    console.log("The user guide's pages, translations, links and images check out.");
  }
}
