#!/usr/bin/env node
/**
 * TeX starts only in `latex/tex_run.rs`, which refuses a project holding a
 * stand-in for a TeX tool, sets the shell escape and can stop the run. This
 * fails a Rust source that starts it any other way.
 *
 * Clippy's `disallowed-methods` cannot say this: it bans `Command` across the
 * whole workspace, and it never sees which program a command names.
 *
 * It reads source text, so outside `latex.rs` and `latex/` (where every
 * command is refused) it catches only a program written as a literal in the
 * call, and nowhere a command made through an alias or a function passed by
 * name.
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
  // Version probes, allowed only as such.
  { file: "src-tauri/lattice-core/src/doctor.rs", program: '"latexmk"', then: /^\s*\.arg\("-v"\)/ },
  { file: "src-tauri/lattice-core/src/live_preview/install.rs", program: '"lualatex"', then: /^\s*\.arg\("--version"\)/ },
  // Reads a SyncTeX map.
  { file: `${LATEX}/synctex.rs`, program: '"synctex"' },
  // Turn figures into images with tools that are not TeX.
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: '"/usr/bin/osascript"' },
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: "gs" },
  { file: `${LATEX}/arxiv/journal/figures.rs`, program: '"pdftoppm"' },
];

const TOOL = "(?:latex|pdflatex|xelatex|lualatex|latexmk|pdftex|xetex|luatex|bibtex|biber|latexdiff|repstopdf|epstopdf)";
/** The opening of a call that makes a command. */
const COMMAND = /(?:\bCommand::new|\bcommands::command|(?<![.\w:])command|\bwith_child_path)\s*\(/g;
const TOOL_NAMED = new RegExp(`"(?:[^"]*[/\\\\])?${TOOL}(?:\\.exe)?"`);
const SHELL_FLAG = /"-{1,2}(?:no-)?shell-(?:escape|restricted)"/;
/**
 * A comment, or a raw, plain or character literal. Matched in one pass, so a
 * quote inside one of them never opens another.
 */
const TOKEN = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|\b[bc]?r(#*)"[\s\S]*?"\1|"(?:\\[\s\S]|[^"\\])*"|'(?:\\.|[^'\\\n])'/g;

const fill = (text, mark) => text.replace(/[^\n]/g, mark);
const uncommented = (source) => source.replace(TOKEN, (token) => (token[0] === "/" ? fill(token, " ") : token));
/** `source` with only its code left: literals hold brackets and commas that are not. */
const blankLiterals = (source) => source.replace(TOKEN, (token) => fill(token, token[0] === "/" ? " " : "_"));

/** Splits `list` at the commas outside its brackets and strings. */
function parts(list) {
  const code = blankLiterals(list);
  const found = [];
  let depth = 0;
  let start = 0;
  for (let at = 0; at < code.length; at += 1) {
    if (code[at] === "(") depth += 1;
    else if (code[at] === ")") depth -= 1;
    else if (code[at] === "," && depth === 0) {
      found.push(list.slice(start, at).trim());
      start = at + 1;
    }
  }
  return [...found, list.slice(start).trim()];
}

/** Whether a `cfg` predicate holds in test builds only. */
function testOnly(predicate) {
  if (predicate === "test") return true;
  const all = /^all\(([\s\S]*)\)$/.exec(predicate);
  return all !== null && parts(all[1]).some(testOnly);
}

/** `source` with comments and test-only items blanked, lines kept. */
function shipped(source) {
  // The line that closes the test item; the indent of an attribute still
  // waiting for its item; and the brackets that item has open so far.
  let closing = null;
  let gated = null;
  let open = 0;
  const text = uncommented(source).split("\n");
  return blankLiterals(source)
    .split("\n")
    .map((line, index) => {
      if (closing !== null) {
        if (line.startsWith(closing) && /^[\])},;]*$/.test(line.slice(closing.length).trimEnd())) closing = null;
        return "";
      }
      const attribute = /^(\s*)#\[cfg\((.*)\)\]\s*$/.exec(line);
      if (attribute && testOnly(attribute[2])) {
        gated = attribute[1];
        open = 0;
        return "";
      }
      if (gated !== null) {
        open += (line.match(/[([]/g)?.length ?? 0) - (line.match(/[)\]]/g)?.length ?? 0);
        if (/\{\s*$/.test(line)) {
          closing = `${gated}}`;
          gated = null;
        } else if (open <= 0 && /[;,}]\s*$/.test(line)) gated = null;
        return "";
      }
      return text[index];
    })
    .join("\n");
}

/** The calls in `text` that make a command: where, their argument and what follows. */
function commandCalls(text) {
  const code = blankLiterals(text);
  return [...code.matchAll(COMMAND)].flatMap((match) => {
    if (/\bfn\s+$/.test(code.slice(0, match.index))) return [];
    const from = match.index + match[0].length;
    let at = from;
    for (let depth = 1; at < code.length; at += 1) {
      if (code[at] === "(") depth += 1;
      else if (code[at] === ")") {
        depth -= 1;
        if (depth === 0) break;
      }
    }
    const program = text.slice(from, at).trim();
    // The command inside is judged by itself.
    if (match[0].startsWith("with_child_path") && program.startsWith("Command::new")) return [];
    return [{ index: match.index, program, after: text.slice(at + 1) }];
  });
}

/** Each place `source`, at repo path `file`, starts TeX outside the entry. */
export function violations(file, source) {
  if (file === ENTRY) return [];
  const text = shipped(source);
  const at = (index) => `${file}:${text.slice(0, index).split("\n").length}`;
  const inLatex = file === `${LATEX}.rs` || file.startsWith(`${LATEX}/`);
  const found = [];
  for (const { index, program, after } of commandCalls(text)) {
    if (!inLatex && !TOOL_NAMED.test(program)) continue;
    const allowed = ALLOWED.some(
      (entry) => entry.file === file && entry.program === program && (entry.then?.test(after) ?? true),
    );
    if (!allowed) found.push(`${at(index)} starts ${program}; make a TexRun (latex/tex_run.rs) instead`);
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
