// The pre-commit tasks .husky/pre-commit runs (CONTRIBUTING.md).
//
// The GPUI rustfmt task is a function so lint-staged appends no staged paths:
// gpui/script/fmt checks the whole workspace and its e2e modules, as CI does,
// because a per-file rustfmt would rewrite the generated files `cargo fmt`
// skips. It checks rather than formats, since lint-staged stages every file a
// task changed, so a formatter would commit unstaged work in other files.
// `bash` runs the script on Windows too, which cannot execute it by itself.
export default {
  "*": "node scripts/check-file-size.mjs",
  ".oxlintrc.json": "node scripts/check-use-state-allowlist.mjs",
  // Oxlint itself, not scripts/lint.mjs: that wrapper also fails when the
  // warning count is below the cap, which a subset of the files always is.
  "{src,tools,scripts}/**/*.{ts,tsx,js,jsx,mjs,cjs}": "oxlint",
  // Only the staged files, against the pins react-compiler-guard.test.ts holds
  // the whole tree to.
  "src/**/*.{ts,tsx}": "node scripts/react-compiler-guard.mjs",
  // A function, to run the whole test rather than name the staged files: its
  // comparisons span the Rust sources, the error catalog and the translations.
  "{src-tauri/src/**/*.rs,src-tauri/lattice-core/src/**/*.rs,src/platform/host-error*.ts,src/locales/**/*.po}": () =>
    "vitest run src/platform/host-error-catalog.test.ts",
  // The whole tree: a TeX launch is judged by the folder it sits in.
  "{src-tauri,gpui/crates}/**/*.rs": () => "node scripts/check-tex-launch.mjs",
  "gpui/{{crates,compat}/**/*.rs,rust-toolchain.toml,script/fmt}": () => "bash gpui/script/fmt --check",
};
