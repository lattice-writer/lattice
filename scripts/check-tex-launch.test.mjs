// @vitest-environment node
// TeX starts only through latex/tex_run.rs, so that a new feature cannot skip
// the check on programs a project holds.
//
// The check reads src-tauri/src, src-tauri/lattice-core/src,
// src-tauri/lattice-mcp/src and gpui/crates: named here so `ci-tier.mjs` runs
// this test when they change.
import { describe, expect, it } from "vitest";
import { ciTier } from "./ci-tier.mjs";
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
    [feature, "commands::command(program)"],
    ["src-tauri/lattice-core/src/latex.rs", "let c = commands::command(program);"],
    [elsewhere, 'fn tex() -> Command {\n    commands::command("pdflatex")\n}'],
    [elsewhere, '#[cfg(not(test))]\nfn tex() {\n    command("bibtex");\n}'],
    [elsewhere, '#[cfg(any(target_os = "macos", test))]\nfn tex() {\n    command("bibtex");\n}'],
    ["src-tauri/lattice-core/src/doctor.rs", 'commands::command("latexmk").arg("main.tex").output();'],
  ])("refuses %s: %s", (file, line) => {
    expect(violations(file, `fn run() {\n${line}\n}\n`)).not.toEqual([]);
  });

  it.each([
    'let verbatim = r"\\\\?\\";',
    'let quoted = r#""([^"]*)""#;',
    'tidy(); // closes the " left open',
    'tidy(/* closes the " left open */);',
  ])("refuses a launch after %s", (before) => {
    const source = `fn run() {\n    ${before}\n    commands::command("pdflatex");\n    let after = "";\n}\n`;
    expect(violations(elsewhere, source)).toEqual([expect.stringContaining(`${elsewhere}:3 `)]);
  });

  it("reads past a test module to the code after it", () => {
    const source = '#[cfg(test)]\nmod tests {\n    fn t() {\n        command("bibtex");\n    }\n}\n\nfn run() {\n    commands::command("biber");\n}\n';
    expect(violations(elsewhere, source)).toEqual([expect.stringContaining(`${elsewhere}:9 `)]);
  });

  it.each([
    "#[cfg(test)]",
    "#[cfg(all(test, windows))]",
  ])("skips only the item under %s", (gate) => {
    const source = `struct S {\n    ${gate}\n    hook: u32,\n}\n${gate}\nfn t(\n    a: u32,\n    b: u32,\n) {\n    command("bibtex");\n}\nfn run() {\n    command("biber");\n}\n`;
    expect(violations(elsewhere, source)).toEqual([expect.stringContaining(`${elsewhere}:13 `)]);
  });

  it("is run by CI for a change to the native app's sources alone", () => {
    // Joined here: a path written out would select this test by itself.
    const source = ["gpui", "crates", "lattice-gpui", "src", "a-new-file.rs"].join("/");
    const { vitestFiles } = ciTier([source]);
    expect(vitestFiles).toContain("scripts/check-tex-launch.test.mjs");
  });

  it.each([
    'let c = commands::command("git");',
    "fn command(program: &str) -> Command {",
    "// commands::command(\"pdflatex\") was here",
    "let run = TexRun::engine(Engine::Pdf, root, document, Shell::Off)?;",
    'if !commands::available("latexdiff") {}',
  ])("allows %s", (line) => {
    expect(violations(elsewhere, line)).toEqual([]);
  });
});
