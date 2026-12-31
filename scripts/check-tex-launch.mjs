#!/usr/bin/env node
/**
 * TeX starts only in `latex/tex_run.rs`, which refuses a project holding a
 * stand-in for a TeX tool, sets the shell escape and can stop the run. This
 * fails a Rust source that starts it any other way.
 *
 * Clippy's `disallowed-methods` cannot say this: it bans `Command` across the
 * whole workspace, and it never sees which program a command names.
 *
 * It reads source text, so a program named by a variable is caught only
 * inside `latex/`, where every command is refused.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const SOURCES = ["src-tauri/src", "src-tauri/lattice-core/src", "src-tauri/lattice-mcp/src", "gpui/crates"];
const LATEX = "src-tauri/lattice-core/src/latex";
const ENTRY = `${LATEX}/tex_run.rs`;
/** Names the shell escape flags the entry puts on latexmk. */
const ENGINE_ARGS = `${LATEX}/engine_args.rs`;

/** Commands that start no document's TeX, each as the source writes its program. */
const ALLOWED = [
  // Asks for latexmk's version.
  { file: "src-tauri/lattice-core/src/doctor.rs", program: '"latexmk"' },
  // Asks for LuaLaTeX's version.
  { file: "src-tauri/lattice-core/src/live_preview/install.rs", program: '"lualatex"' },
  // Reads a SyncTeX map.
  { file: `${LATEX}/synctex.rs`, program: '"synctex"' },
  // Turn figures into images with tools that are not TeX.
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: '"/usr/bin/osascript"' },
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: "gs" },
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: '"pdftoppm"' },
];

const TOOL = "(?:latex|pdflatex|xelatex|lualatex|latexmk|pdftex|xetex|luatex|bibtex|biber|latexdiff|repstopdf|epstopdf)";
/** A call that makes a command, and its first argument. */
const COMMAND = /(?:\bCommand::new|\bcommands::command|(?<![.\w:])command|\bwith_child_path)\s*\(\s*([^;]*?)\)(?=\s*[.;,)?])/g;
const TOOL_NAMED = new RegExp(`"(?:[^"]*[/\\\\])?${TOOL}(?:\\.exe)?"`);
const SHELL_FLAG = /"-{1,2}(?:no-)?shell-(?:escape|restricted)"/;

/** `source` with comments and `#[cfg(test)]` items blanked, lines kept. */
function shipped(source) {
  // The line that closes the test item, and the indent of an attribute still
  // waiting for its item: rustfmt closes a block at the indent that opened it.
  let closing = null;
  let gated = null;
  return source
    .split("\n")
    .map((line) => {
      if (closing !== null) {
        if (line === closing) closing = null;
        return "";
      }
      const attribute = /^(\s*)#\[cfg\(.*\btest\b.*\)\]\s*$/.exec(line);
      if (attribute) {
        gated = attribute[1];
        return "";
      }
      if (gated !== null) {
        if (/\{\s*$/.test(line)) closing = `${gated}}`;
        if (/[{;}]\s*$/.test(line)) gated = null;
        return "";
      }
      return /^\s*\/\//.test(line) ? "" : line;
    })
    .join("\n");
}

/** Each place `source`, at repo path `file`, starts TeX outside the entry. */
export function violations(file, source) {
  if (file === ENTRY) return [];
  const text = shipped(source);
  const at = (index) => `${file}:${text.slice(0, index).split("\n").length}`;
  const found = [];
  for (const match of text.matchAll(COMMAND)) {
    const program = match[1].trim();
    if (!file.startsWith(`${LATEX}/`) && !TOOL_NAMED.test(program)) continue;
    if (ALLOWED.some((allowed) => allowed.file === file && allowed.program === program)) continue;
    found.push(`${at(match.index)} starts ${program}; make a TexRun (latex/tex_run.rs) instead`);
  }
  const flag = file !== ENGINE_ARGS && SHELL_FLAG.exec(text);
  if (flag) found.push(`${at(flag.index)} names a shell escape flag; a TexRun sets it`);
  return found;
}

function rustFiles(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return entry.name === "tests" || entry.name === "target" ? [] : rustFiles(path);
    // A file the parent declares under `#[cfg(test)]`, by the repo's naming.
    return /\.rs$/.test(entry.name) && !/^(?:.*_)?tests\.rs$/.test(entry.name) ? [path] : [];
  });
}

export function check(root = ROOT) {
  return SOURCES.flatMap((folder) => rustFiles(join(root, folder))).flatMap((path) =>
    violations(relative(root, path).split(sep).join("/"), readFileSync(path, "utf8")),
  );
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const found = check();
  if (found.length) {
    console.error(found.join("\n"));
    process.exit(1);
  }
}
