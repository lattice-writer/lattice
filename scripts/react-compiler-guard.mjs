#!/usr/bin/env node
/**
 * React Compiler bailout guard.
 *
 * The compiler silently skips any function it cannot prove safe, and for a
 * long time it skipped App, DocumentCanvas, and the visual markdown editor —
 * the components whose re-render cost dominates typing latency — without
 * anyone noticing. This runs scripts/react-compiler-report.mjs (the same
 * Babel plugin the build uses) against a per-file ceiling, so a new
 * try/finally, render-phase ref write, or inline import() cannot silently
 * grow the skipped set. Every other source file is held to BASELINE, or to
 * zero when it is not listed there. A file below its pin fails too, so a
 * cleared bailout lowers the pin in the same change; never raise one without
 * a comment explaining why.
 *
 * The commit hook passes the staged files; react-compiler-guard.test.ts
 * passes none, which checks every source file.
 *
 * Current ceilings (2026-10): App.tsx and DocumentCanvas now compile whole;
 * the rest are a staged cleanup — the remaining files have render-phase ref
 * writes and other blockers pending a case-by-case audit. See
 * docs/performance.md.
 *
 * Usage: node scripts/react-compiler-guard.mjs [files...]
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { projectRoot } from "./lib/util.mjs";
import { compileErrors } from "./react-compiler-report.mjs";

const PINS_FILE = "scripts/react-compiler-guard.mjs";

/** @type {Record<string, number>} */
const CEILINGS = {
  // 22 after the build pipeline, reference import, editor comments and TeX
  // setup moved into src/app hooks, which carry the rest below; 17 once the
  // Lattice Shares branches went. The open documents, the project lifecycle,
  // the project tree, SyncTeX navigation and the LaTeX structure then moved
  // into the hooks below, taking every try/finally and inline import() with
  // them, so the compiler got as far as App's manual memoization: 11 reports
  // of dependency lists it could not preserve. Those went once the actions
  // whose identity is a contract moved into App's stable handler map, the
  // last three try/catch bodies moved to src/app action helpers, and the
  // history list into its own hook; App now compiles whole.
  "src/App.tsx": 0,
  "src/app/use-project-history-items.ts": 0,
  "src/app/project-spelling-action.ts": 0,
  "src/app/symbol-rename-action.ts": 0,
  "src/app/remove-reference-action.ts": 0,
  // Extracted out of App.tsx. They inherit its try/finally bailouts rather than
  // adding new ones, but they need their own ceilings or those bailouts leave
  // the guard's field of view entirely.
  "src/app/use-overleaf-workspace.ts": 1,
  "src/app/use-build-pipeline.ts": 2,
  "src/app/use-reference-import.ts": 2,
  "src/app/use-editor-comments.ts": 0,
  "src/app/use-tex-setup.ts": 1,
  // The store behind every editor surface, and the project lifecycle around
  // it: both compile fully, so App's typing renders run one memo cache for
  // them rather than a hook per command.
  "src/app/use-open-documents.ts": 0,
  "src/app/use-project-lifecycle.ts": 0,
  "src/app/use-project-tree.ts": 0,
  "src/app/use-synctex-navigation.ts": 0,
  "src/app/use-latex-structure.ts": 0,
  "src/app/use-canvas-requests.ts": 0,
  "src/app/use-project-search.ts": 0,
  "src/app/use-tool-drawers.ts": 0,
  "src/app/app-overleaf-drawer.tsx": 0,
  "src/app/app-editor-panels.tsx": 0,
  "src/app/app-history-drawers.tsx": 0,
  "src/app/app-project-dialogs.tsx": 0,
  "src/app/app-search-dialogs.tsx": 0,
  "src/app/app-titlebar.tsx": 0,
  "src/trellis/trellis-panel-actions.tsx": 0,
  // Skipped wholesale until its source editor's extensions moved into a
  // session with a configuration identity of its own (use-source-session.ts),
  // which took the intentional-stability memo's exhaustive-deps disable with
  // it; the render-phase ref writes became committed refs.
  "src/canvas/document-canvas.tsx": 0,
  "src/canvas/use-source-session.ts": 0,
  "src/canvas/source-session.ts": 0,
  "src/canvas/saved-view-state.tsx": 0,
  // The compiled project PDF, split out of the canvas beside it.
  "src/canvas/project-pdf-panel.tsx": 0,
  // The clean-room engine's editor keeps its mutable session in effects and
  // editor storage, so it compiles fully; pinned so it stays that way.
  "src/editor/markdown/engine/lattice-visual-editor.tsx": 0,
  // Split out of the viewer, which had 5. Each remaining one is a tagged
  // template or a preserved memo, not a ref write; the viewer itself compiles.
  "src/pdf/pdf-viewer.tsx": 0,
  "src/pdf/use-pdf-document.ts": 0,
  "src/pdf/use-pdf-view.ts": 1,
  // Lists that scroll: the .bib reference list was skipped whole (a catch
  // binding in a closure) and re-rendered its toolbar on every scrolled
  // frame; the Papers list's rows rely on compiling to skip unchanged rows.
  "src/papers/bib-visual-editor.tsx": 0,
  "src/project/paper-library.tsx": 0,
  "src/project/paper-list-window.ts": 0,
  // Cleared August 2026 by moving render-phase ref writes into every-commit
  // layout effects (model: src/editor/codemirror-host.tsx). Pinned at 0 so the
  // pattern cannot creep back.
  "src/project/project-find-dialog.tsx": 0,
};

/**
 * The bailouts every other source file had when the guard widened to the
 * whole of src/ (2026-10). Not hot paths, so they are a pin rather than a
 * target: the list only shrinks, and a file missing from it must compile.
 */
const BASELINE = {
  "src/app/use-project-state.ts": 2,
  "src/build/tex-setup-wizard.tsx": 3,
  "src/canvas/codemirror-scrollbar.tsx": 1,
  "src/canvas/use-markdown-mode-handoff.ts": 1,
  "src/canvas/use-markdown-split-scroll.ts": 1,
  "src/canvas/use-paper-pdf.ts": 1,
  "src/components/ui/confirm-action-dialog.tsx": 1,
  "src/components/ui/exit-picture.ts": 1,
  "src/components/ui/fluid-hover-surface.tsx": 1,
  "src/components/ui/search-picker-dialog.tsx": 1,
  "src/components/ui/use-fluid-hover.ts": 1,
  "src/editor/codemirror-host.tsx": 1,
  "src/editor/markdown/document-heading-rail.tsx": 2,
  "src/editor/markdown/engine/chrome/block-controls.tsx": 1,
  "src/editor/markdown/engine/chrome/suggestion-menu.tsx": 2,
  "src/editor/markdown/engine/views/code-block-view.tsx": 2,
  "src/editor/markdown/engine/views/mermaid-preview.tsx": 1,
  "src/editor/presentation/open-slide-workspace.tsx": 3,
  "src/editor/spreadsheet/spreadsheet-editor.tsx": 6,
  "src/history/conflict-resolver.tsx": 1,
  "src/history/history-drawer.tsx": 1,
  "src/history/use-git-versions.ts": 2,
  "src/overleaf/overleaf-connect.tsx": 1,
  "src/overleaf/overleaf-review.tsx": 1,
  "src/overleaf/use-overleaf-chat.ts": 1,
  "src/overleaf/use-overleaf-history.ts": 1,
  "src/overleaf/use-overleaf-login.ts": 1,
  "src/overleaf/use-overleaf-project-snapshot.ts": 1,
  "src/overleaf/use-overleaf-realtime-connection.ts": 1,
  "src/overleaf/use-overleaf-realtime.ts": 1,
  "src/overleaf/use-overleaf-track-changes.ts": 1,
  "src/papers/bib-entry-dialog.tsx": 1,
  "src/papers/bibliography-audit.tsx": 1,
  "src/papers/literature-discovery-panel.tsx": 2,
  "src/project/project-file-tree.tsx": 2,
  "src/project/project-tree-files.ts": 1,
  "src/settings/literature-settings.tsx": 1,
  "src/settings/use-appearance.ts": 1,
  "src/trellis/trellis-header-tools.tsx": 1,
  // ReadOnlyMarkdown's bailout, moved here from trellis-workspace.tsx with it.
  "src/trellis/trellis-text-snapshot.tsx": 1,
};

/** Every source file the build hands the compiler: src/, minus tests and declarations. */
const isSource = (file) => /^src\/.*\.tsx?$/.test(file) && !/\.(test\.tsx?|d\.ts)$/.test(file);

const named = process.argv.slice(2).map((file) => path.relative(projectRoot, path.resolve(file)).replaceAll("\\", "/"));
const files = (named.length
  ? named
  : execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z", "src"], { cwd: projectRoot, encoding: "utf8" }).split("\0"))
  .filter(isSource);

const problems = [];
for (const file of files) {
  const errors = compileErrors(file);
  const pin = CEILINGS[file] ?? BASELINE[file] ?? 0;
  if (errors.length > pin) {
    problems.push([
      `${file}: the React Compiler skips ${errors.length} function(s) here, ${pin} allowed.`,
      ...new Set(errors.map((error) => `  line ${error.at || error.line}: ${error.reason}`)),
      "  Fix: rewrite the code at those lines so the compiler can optimize it (common causes: try/finally,",
      "  a ref written during render, an inline import()), then stage the file again.",
    ].join("\n"));
  } else if (errors.length < pin) {
    problems.push(`${file}: ${errors.length} bailout(s), pinned at ${pin}.\n  Fix: lower its pin in ${PINS_FILE} to ${errors.length} and stage that file too.`);
  }
}
// A full run also catches a pinned file that Git no longer lists.
for (const file of Object.keys({ ...CEILINGS, ...BASELINE })) {
  if (named.length ? !fs.existsSync(path.join(projectRoot, file)) : !files.includes(file)) {
    problems.push(`${file}: pinned in ${PINS_FILE} but no longer a source file.\n  Fix: remove its entry, or rename it to the file's new path.`);
  }
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exitCode = 1;
}
