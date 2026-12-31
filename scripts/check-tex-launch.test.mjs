// @vitest-environment node
// TeX starts only through latex/tex_run.rs, so that a new feature cannot skip
// the check on programs a project holds.
//
// The check reads src-tauri/src, src-tauri/lattice-core/src and
// src-tauri/lattice-mcp/src: named here so `ci-tier.mjs` runs this test when
// they change.
import { describe, expect, it } from "vitest";
import { check, violations } from "./check-tex-launch.mjs";

const feature = "src-tauri/lattice-core/src/latex/feature.rs";
const elsewhere = "src-tauri/lattice-core/src/export.rs";

describe("check-tex-launch", () => {
  it("finds no TeX started outside the entry in the Rust sources", () => {
    expect(check()).toEqual([]);
  });

  it.each([
    [elsewhere, 'let c = commands::command("pdflatex");'],
    [elsewhere, 'let c = crate::commands::command(\n    "latexmk",\n);'],
    [elsewhere, 'let c = Command::new("/Library/TeX/texbin/xelatex");'],
    [elsewhere, 'let c = Command::new(commands::resolve("latexdiff"));'],
    ["gpui/crates/lattice-ui/src/lib.rs", 'std::process::Command::new("lualatex").output();'],
    [feature, "let c = commands::command(program);"],
    [feature, "let c = commands::with_child_path(Command::new(path));"],
    ["src-tauri/lattice-core/src/latex/synctex.rs", 'let c = commands::command("pdflatex");'],
    [elsewhere, 'args.push("-shell-escape");'],
  ])("refuses %s: %s", (file, line) => {
    expect(violations(file, `fn run() {\n${line}\n}\n`)).not.toEqual([]);
  });

  it("reads past a test module to the code after it", () => {
    const source = '#[cfg(test)]\nmod tests {\n    fn t() {\n        command("bibtex");\n    }\n}\n\nfn run() {\n    commands::command("biber");\n}\n';
    expect(violations(elsewhere, source)).toEqual([expect.stringContaining(`${elsewhere}:9 `)]);
  });

  it.each([
    'let c = commands::command("git");',
    "// commands::command(\"pdflatex\") was here",
    "let run = TexRun::engine(Engine::Pdf, root, document, Shell::Off)?;",
    'if !commands::available("latexdiff") {}',
  ])("allows %s", (line) => {
    expect(violations(elsewhere, line)).toEqual([]);
  });
});
