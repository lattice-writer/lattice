import { msg } from "@lingui/core/macro";
import { i18n } from "../i18n";

/**
 * A message the Rust host wrote itself, as a stable `code` with `params`,
 * beside its English `message`. The English stays the source of truth for
 * logs, copied reports, fingerprints and the agent; only the display is
 * translated.
 */
export type CodedMessage = {
  message: string;
  code?: string;
  params?: Record<string, string>;
};

/** Under a latexmkrc, which outranks any choice: what failed, and where to look. */
function underRc(fact: string): string {
  return `${fact} ${i18n._(msg`The project's latexmkrc may override the choice; check its engine setting.`)}`;
}

/**
 * The display text of a compile diagnostic: Lattice's own build advice in the
 * interface language, and the TeX engine's messages unchanged.
 */
export function compileDiagnosticText(diagnostic: CodedMessage): string {
  const params = diagnostic.params ?? {};
  const file = params.file ?? "";
  switch (diagnostic.code) {
    // `distribution` is the TeX the build ran (latex/missing_tex.rs), when the host could tell.
    case "latex-tool-missing": {
      const { tool = "", distribution } = params;
      return distribution
        ? i18n._(msg`The LaTeX tool ''${tool}'' was not found. Add it to your ${distribution}, then restart Lattice.`)
        : i18n._(msg`The LaTeX tool ''${tool}'' was not found. Install MacTeX or TeX Live, then restart Lattice.`);
    }
    case "tex-dependency-missing": {
      const { distribution, packages = "" } = params;
      return distribution
        ? i18n._(msg`Missing LaTeX dependency \`${file}\`. Your ${distribution} does not include every package available on Overleaf. Use Install missing package to find and install its ${packages} package.`)
        : i18n._(msg`Missing LaTeX dependency \`${file}\`. Your TeX distribution does not include every package available on Overleaf. Use Install missing package to find and install the package that provides it.`);
    }
    case "conference-style-missing": {
      const venue = params.venue ?? "";
      return i18n._(msg`Missing style file \`${file}\`. It is part of the ${venue} template and belongs next to main.tex — TeX Live cannot install it. Sync or copy it back from another copy of the project.`);
    }
    case "latexmkrc-failed": {
      const reason = params.reason ?? "";
      return reason
        ? i18n._(msg`latexmk stopped before LaTeX ran because ${file} failed: ${reason}. The Log tab shows the output of the command it runs.`)
        : i18n._(msg`latexmk stopped before LaTeX ran because ${file} failed. The Log tab shows the output of the command it runs.`);
    }
    case "latexmkrc-not-run":
      return i18n._(msg`The project's ${file} did not run, because it can run any program on this computer.`);
    case "latexmkrc-not-copied": {
      const error = params.error ?? "";
      return i18n._(msg`The project's ${file} did not run: Lattice could not make the copy latexmk reads. ${error}`);
    }
    case "playwright-chromium-missing": {
      const command = params.command ?? "";
      return i18n._(msg`The project's .latexmkrc runs Playwright, and the Chromium this Playwright version needs is not downloaded, so latexmk stopped before LaTeX ran. Run \`${command}\` in Terminal, then build again.`);
    }
    case "pdftex-only-command": {
      const { command = "", engine = "" } = params;
      if (params.rc) return underRc(i18n._(msg`\`${command}\` only works in pdfLaTeX, but this document was built with ${engine}.`));
      if (!params.document) return i18n._(msg`\`${command}\` only works in pdfLaTeX, but this document was built with ${engine}. Switch the project to pdfLaTeX to build it.`);
      return i18n._(msg`\`${command}\` only works in pdfLaTeX, but this document was built with ${engine}. Switch this document to pdfLaTeX to build it.`);
    }
    case "xecjk-needs-xetex":
      if (params.rc) return underRc(i18n._(msg`The xeCJK package needs XeLaTeX.`));
      return i18n._(msg`The xeCJK package needs XeLaTeX. Build this document with XeLaTeX.`);
    case "fontspec-needs-unicode-engine":
      if (params.rc) return underRc(i18n._(msg`The fontspec package needs XeLaTeX or LuaLaTeX.`));
      return i18n._(msg`The fontspec package needs XeLaTeX or LuaLaTeX. Choose an engine for this document.`);
    case "engine-overridden-by-rc": {
      const { chosen = "", used = "" } = params;
      return i18n._(msg`This build used ${used}, not the ${chosen} chosen for this document: the project's latexmkrc picks the engine.`);
    }
    case "engine-choice-unmatched": {
      const { document = "", engine = "" } = params;
      return i18n._(msg`${engine} was chosen for the file that was at ${document}. If that document was renamed, choose its engine again from the engine menu.`);
    }
    case "engine-switched": {
      const { command = "", from = "" } = params;
      return i18n._(msg`Switched this project from ${from} to pdfLaTeX: the document uses \`${command}\`, which only works in pdfLaTeX, and loads nothing that needs ${from}.`);
    }
    case "built-beside":
      return i18n._(msg`This document builds beside itself rather than in the hidden build folder: it uses a package that ignores TeX's output directory, such as minted 2.x, imakeidx, glossaries or pythontex.`);
    case "cjk-glyphs-missing":
    case "cjk-needs-unicode-engine":
      return cjkTextAdvice(diagnostic.code, params);
    case "stale-build":
      return i18n._(msg`Stale failed build. Use Clean rebuild (Shift-click Build), or delete aux files and build again.`);
    case "build-cancelled": {
      const seconds = params.seconds ?? "";
      return i18n._(msg`Build stopped after ${seconds} s. The log below is how far it got.`);
    }
    case "build-stalled": {
      const seconds = params.seconds ?? "";
      const place = params.place ?? "";
      if (!place) return i18n._(msg`TeX stopped making progress, so the build was stopped after ${seconds} s. Look for an unfinished command.`);
      return i18n._(msg`TeX stopped making progress, so the build was stopped after ${seconds} s. Look for an unfinished command just before ${place}.`);
    }
    case "lineno-outdated":
      return i18n._(msg`Line numbers may be drawn over the text: your TeX has lineno 5.7, which has a known bug. Update TeX packages to fix it.`);
    case "arydshln-after-colortbl": {
      // The LaTeX goes in as a parameter: its braces would read as placeholders.
      const command = "\\usepackage{arydshln}";
      return i18n._(msg`These table errors come from loading arydshln after colortbl, which LaTeX 2026-11 broke: the tables are fine. Load arydshln before colortbl, or remove ${command} if no table draws dashed rules.`);
    }
    case "diagnostics-capped": {
      const { shown = "", total = "" } = params;
      return i18n._(msg`Only the first ${shown} of ${total} errors and warnings are listed. The raw build log has the rest.`);
    }
    case "pdf-fonts-not-times":
      return pdfFontsText(params, params.upToDate === "true");
    default:
      return diagnostic.message;
  }
}

/**
 * A conference PDF typeset in the wrong fonts, and what in its build replaced
 * Times (`TimesCause` in pdf_fonts.rs). Shared with the TeX doctor's
 * `pdf-embedded-fonts` check, which carries the same code.
 */
export function pdfFontsText(params: Record<string, string>, upToDate = false): string {
  const { venue = "", fonts = "" } = params;
  const problem = fonts
    ? i18n._(msg`PDF fonts are not the Times that ${venue} requires (${fonts}).`)
    : i18n._(msg`PDF fonts are not the Times that ${venue} requires.`);
  const text = `${problem} ${timesFixText(params.cause)}`;
  return upToDate
    ? `${text} — ${i18n._(msg`latexmk did not recompile (Nothing to do / up-to-date). Hold Shift and click Build to force a rebuild with the installed Times fonts.`)}`
    : text;
}

function timesFixText(cause: string | undefined): string {
  // The LaTeX goes in as a parameter: its braces would read as placeholders.
  switch (cause) {
    case "lmodern": {
      const command = "\\usepackage{lmodern}";
      return i18n._(msg`The document loads lmodern after Times, which replaces it with Latin Modern: remove ${command}, then Build.`);
    }
    case "fontspec": {
      const command = "\\setmainfont{Times New Roman}";
      return i18n._(msg`The document loads fontspec, which makes Latin Modern the main font: add ${command} after it, or build with pdfLaTeX.`);
    }
    case "unicode-encoding": {
      const command = "\\usepackage[T1]{fontenc}";
      return i18n._(msg`XeLaTeX and LuaLaTeX have no Times in their default encoding, so LaTeX fell back to Latin Modern: add ${command} after the template, or build with pdfLaTeX.`);
    }
    case "fonts-missing":
      return i18n._(msg`Times is not installed, so LaTeX fell back to Computer Modern: click Install required tools in the TeX doctor, then Shift-click Build.`);
    case "not-loaded": {
      const command = "\\usepackage{times}";
      return i18n._(msg`The document never loads Times: add ${command} after the template, then Build.`);
    }
    default:
      return i18n._(msg`Expected NimbusRomNo9L-*.`);
  }
}

/**
 * CJK text the build could not set (latex/cjk_text.rs): the fonts had no
 * glyphs for it, or pdfLaTeX refused it. `missingFile` is there when ctex is
 * not installed, and the panel offers to install it.
 */
function cjkTextAdvice(code: string, params: Record<string, string>): string {
  const { count = "", sample = "" } = params;
  // The LaTeX goes in as a parameter: its braces would read as placeholders.
  const command = "\\usepackage{ctex}";
  const chinese = params.script === "chinese";
  // A document with its own font setup is not told to add ctex.
  const { package: loaded } = params;
  if (loaded && code === "cjk-glyphs-missing") {
    const font = params.command ?? "";
    return chinese
      ? i18n._(msg`The PDF is missing ${count} Chinese characters (${sample}): this document's fonts have none. The document already loads ${loaded}: choose a font that has them with ${font}.`)
      : i18n._(msg`The PDF is missing ${count} Chinese, Japanese or Korean characters (${sample}): this document's fonts have none. The document already loads ${loaded}: choose a font that has them with ${font}.`);
  }
  if (loaded) {
    return chinese
      ? i18n._(msg`pdfLaTeX cannot typeset Chinese characters (${sample}). The document already loads ${loaded}, so build it with XeLaTeX; it needs no new package.`)
      : i18n._(msg`pdfLaTeX cannot typeset Chinese, Japanese or Korean characters (${sample}). The document already loads ${loaded}, so build it with XeLaTeX; it needs no new package.`);
  }
  const advice = code === "cjk-glyphs-missing"
    ? chinese
      ? i18n._(msg`The PDF is missing ${count} Chinese characters (${sample}): this document's fonts have none. Add ${command} to the preamble, or start from the Chinese article template.`)
      : i18n._(msg`The PDF is missing ${count} Chinese, Japanese or Korean characters (${sample}): this document's fonts have none. Add ${command} to the preamble, or start from the Chinese article template.`)
    : chinese
      ? i18n._(msg`pdfLaTeX cannot typeset Chinese characters (${sample}). Add ${command} to the preamble and switch the project to XeLaTeX, or start from the Chinese article template.`)
      : i18n._(msg`pdfLaTeX cannot typeset Chinese, Japanese or Korean characters (${sample}). Add ${command} to the preamble and switch the project to XeLaTeX, or start from the Chinese article template.`);
  return params.missingFile
    ? i18n._(msg`${advice} ctex is not installed yet: Install adds it with its Chinese fonts, about 90 MB.`)
    : advice;
}
