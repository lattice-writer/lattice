//! Reading latexmk's log: diagnostics for the editor, and a trimmed copy for
//! the Log tab.

use super::missing_tex::{missing_dependency, missing_tool};
use super::rc_failure::rc_file_failure;
use crate::models::{Diagnostic, MessageParams};
use regex::{Captures, Regex};

/// Warnings every multi-pass build prints on its way to converging, or that
/// are never actionable. Matched case-insensitively anywhere in the message.
const PASS_NOISE: [&str; 7] = [
    "rerun to get",
    "may have changed",
    "there were undefined citations",
    "there were undefined references",
    // Fresh / empty projects always trip this; not actionable until a .bib entry exists.
    "empty `thebibliography'",
    "empty thebibliography",
    // hyperref fires this for every \section without a label. Nothing to act
    // on, and a normal paper produces one per heading.
    "ignoring empty anchor",
];

/// Conference template styles by file-name prefix. They are not on CTAN —
/// `tlmgr install` can never provide them — because their author kits ship
/// them in the project folder.
const CONFERENCE_STYLES: [(&str, &str); 5] = [
    ("neurips", "NeurIPS"),
    ("nips", "NeurIPS"),
    ("icml", "ICML"),
    ("iclr", "ICLR"),
    ("cvpr", "CVPR"),
];

pub(super) fn diagnostic(
    file: Option<String>, line: Option<u32>, level: &str, message: String,
) -> Diagnostic {
    let level = level.to_string();
    let (column, end_line, end_column, code, params) =
        (None, None, None, None, MessageParams::new());
    Diagnostic { file, line, column, end_line, end_column, level, message, code, params }
}

/// Lattice's own explanation of a failed build: `message` in English, and
/// `code` with `params` for the interface to translate
/// (src/build/build-log-messages.ts).
pub(super) fn advice(
    level: &str, code: &'static str, params: &[(&'static str, &str)], message: String,
) -> Diagnostic {
    let mut advice = diagnostic(None, None, level, message);
    advice.code = Some(code);
    advice.params = params.iter().map(|(name, value)| (*name, value.to_string())).collect();
    advice
}

/// latexmk's answer when the PDF is already current.
pub(super) fn skipped_recompile(log: &str) -> bool {
    let lower = log.to_ascii_lowercase();
    // latexmk ends a run that did typeset with "All targets … are up-to-date"
    // too; only a run that applied no rule skipped.
    !lower.contains("applying rule")
        && (lower.contains("nothing to do") || lower.contains("up-to-date"))
}

pub(super) fn is_stale_previous_invocation_log(log: &str) -> bool {
    let lower = log.to_ascii_lowercase();
    lower.contains("error in previous invocation")
        || (lower.contains("nothing to do") && lower.contains("gave an error in previous"))
}

pub(crate) fn is_pass_noise_warning(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    PASS_NOISE.iter().any(|phrase| lower.contains(phrase))
}

/// The conference whose template this build loaded, by its display name.
///
/// The log names every style it reads, so the document that was actually
/// typeset answers this — the project manifest cannot. A project created as
/// NeurIPS holds whatever its author later writes in it, including documents
/// that are not submissions at all.
pub(super) fn log_conference_template(log: &str) -> Option<&'static str> {
    Regex::new(r"[A-Za-z0-9_\-]+\.sty")
        .unwrap()
        .find_iter(&unwrap_log_lines(log))
        .find_map(|style| conference_template_venue(style.as_str()))
}

/// TeX breaks every log line at 79 characters, mid-path included, so
/// `(./iclr2027/iclr2027_conference.sty` can reach the log as `…confe` and
/// `rence.sty`. Rejoin each full-width line with the next.
pub(crate) fn unwrap_log_lines(log: &str) -> String {
    let mut joined = String::with_capacity(log.len());
    for line in log.lines() {
        joined.push_str(line);
        if line.len() != 79 {
            joined.push('\n');
        }
    }
    joined
}

/// How many pages the last pass wrote: TeX ends its log with `Output written
/// on main.pdf (4 pages, 123456 bytes).` (a `.xdv` under XeLaTeX).
pub(super) fn pages_written(tex_log: &str) -> Option<u32> {
    let written = Regex::new(r"Output written on .+? \((\d+) pages?\b").unwrap();
    let log = unwrap_log_lines(tex_log);
    written.captures_iter(&log).last().and_then(|captures| captures[1].parse().ok())
}

pub(super) fn conference_template_venue(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    CONFERENCE_STYLES.iter().find(|(prefix, _)| lower.starts_with(prefix)).map(|(_, venue)| *venue)
}

/// How many `file:line:` diagnostics one build lists.
const LOCATED_CAP: usize = 40;

pub(super) fn parse_diagnostics(log: &str) -> Vec<Diagnostic> {
    // Latexmk concatenates every pass; first-pass "undefined citation/ref" noise
    // should not inflate the warning count after a successful final run.
    let log = last_typeset_pass(log);
    // Any file TeX reads can be where it stopped: a `.bbl` holding an
    // unescaped `&` from the `.bib`, a `.tikz`, a `.def`.
    let file_line = Regex::new(&format!(r"(?m)^{LOG_FILE}:(\d+):\s*(.+)$")).unwrap();
    let warning_on_line = Regex::new(&format!(
        r"(?m)^{LOG_FILE}:(\d+):\s*(?:Package|LaTeX|Class) .+? Warning:\s*(.+)$"
    ))
    .unwrap();
    let warning = Regex::new(r"(?m)^(?:LaTeX|Package .+?) Warning:\s*(.+)$").unwrap();
    let missing_command =
        Regex::new(r"(?m)^(?:sh:\s*)?([A-Za-z0-9_+.-]+): command not found$").unwrap();
    let missing_dependency = Regex::new(
        r"(?m)(?:!\s*)?LaTeX Error: File [`']([^`']+\.(?:sty|cls|bst|bbx|cbx))[`'] not found\.",
    )
    .unwrap();
    let located = |capture: &Captures, level: &str| {
        let file = Some(normalize_log_path(&capture[1]));
        let message = match level {
            "warning" => warning_message(log, capture),
            _ => capture[3].trim().to_string(),
        };
        diagnostic(file, capture[2].parse().ok(), level, message)
    };

    let mut located_lines = file_line
        .captures_iter(log)
        // A located package warning is read once, below, without its
        // `Package natbib Warning:` header.
        .filter(|capture| {
            !warning_on_line.is_match(&capture[0]) && !is_launcher_error(&capture[1])
        });
    let mut diagnostics: Vec<Diagnostic> = located_lines
        .by_ref()
        .take(LOCATED_CAP)
        .map(|capture| {
            let warns = capture[3].to_ascii_lowercase().contains("warning");
            located(&capture, if warns { "warning" } else { "error" })
        })
        .collect();
    // Past the cap the count would read as the whole story ("40 errors" when
    // TeX reported 300), so say the list stops here.
    let unlisted = located_lines.count();
    let capped = (unlisted > 0).then(|| {
        let total = (LOCATED_CAP + unlisted).to_string();
        let shown = LOCATED_CAP.to_string();
        let message = format!(
            "Only the first {shown} of {total} errors and warnings are listed. The raw build log has the rest."
        );
        advice("info", "diagnostics-capped", &[("shown", &shown), ("total", &total)], message)
    });
    for capture in warning_on_line.captures_iter(log).take(LOCATED_CAP) {
        push_unique(&mut diagnostics, located(&capture, "warning"));
    }
    for error in prompt_errors(log) {
        if !missing_dependency.is_match(&error.message) {
            push_unique(&mut diagnostics, error);
        }
    }
    let missing_tool = missing_command.captures(log).map(|capture| missing_tool(&capture[1]));
    let missing_file =
        missing_dependency.captures(log).map(|capture| missing_dependency_advice(&capture[1]));
    let stale = is_stale_previous_invocation_log(log).then(|| {
        let message = "Stale failed build. Use Clean rebuild (Shift-click Build), or delete aux files and build again.";
        advice("error", "stale-build", &[], message.to_string())
    });
    for advice in [missing_tool, missing_file, rc_file_failure(log), stale].into_iter().flatten() {
        push_unique(&mut diagnostics, advice);
    }
    for capture in warning.captures_iter(log).take(40) {
        let message = warning_message(log, &capture);
        if !is_pass_noise_warning(&message) {
            push_unique(&mut diagnostics, diagnostic(None, None, "warning", message));
        }
    }
    // The same noise warnings also arrive with a `file:line:` prefix through
    // the other two patterns, so filter once at the end to cover every
    // producer. LaTeX's terminal boilerplate goes too: the preceding error is
    // the actionable cause, while "Emergency stop" only says compilation ended.
    diagnostics.retain(|diagnostic| {
        let lower = diagnostic.message.trim().to_ascii_lowercase();
        let terminal_error = lower == "emergency stop."
            || ["fatal error occurred", "no output pdf file produced", "==> fatal error occurred"]
                .iter()
                .any(|boilerplate| lower.starts_with(boilerplate));
        !terminal_error
            && (diagnostic.level == "error" || !is_pass_noise_warning(&diagnostic.message))
    });
    diagnostics.extend(capped);
    super::cjk_text::explain_cjk_text(log, &mut diagnostics);
    super::engine_mismatch::explain_pdftex_only_commands(log, &mut diagnostics);
    diagnostics
}

/// TeX Live starts latexmk on Windows through `runscript.tlu`, a Lua script
/// that reports latexmk's failure in the shape of a document error:
/// `…\runscript.tlu:933: command failed with exit code 12:`. Lua shortens a
/// long script path to `...` and its tail, which drops the drive colon that
/// otherwise keeps `LOG_FILE` from matching.
fn is_launcher_error(file: &str) -> bool {
    file.rsplit(['\\', '/']).next() == Some("runscript.tlu")
}

/// A warning's whole message. TeX writes a long one over several lines: a
/// package or class starts each further line with its name in parentheses,
/// `(hyperref)       removing …`, and LaTeX's own warnings indent it under
/// the text, so reading one line cut the message mid-sentence ("You have
/// requested package `neurips',"). `capture` is a warning pattern's match,
/// whose last group is the message's first line.
fn warning_message(log: &str, capture: &Captures) -> String {
    let whole = capture.get(0).expect("a match has group 0");
    let first = &capture[capture.len() - 1];
    let source = Regex::new(r"(?:Package|Class) (\S+) Warning:").unwrap();
    let continuation = match source.captures(whole.as_str()) {
        Some(source) => format!("({})", &source[1]),
        None => " ".repeat("LaTeX Warning: ".len()),
    };
    let mut message = first.trim().to_string();
    // The match ends at its line's end, so the first item is that line's rest.
    for line in log[whole.end()..].lines().skip(1) {
        let Some(rest) = line.strip_prefix(&continuation) else { break };
        let rest = rest.trim();
        if rest.is_empty() {
            break;
        }
        message.push(' ');
        message.push_str(rest);
    }
    message
}

/// A file TeX names in its log, `./main.tex` or `../shared/macros.tex`.
const LOG_FILE: &str = r"([^\n:]+\.[A-Za-z0-9]+)";

/// Errors TeX raises at its own prompt, such as an `\input` file that does not
/// exist: `! LaTeX Error: File `intro.tex' not found.` has no location even
/// under `-file-line-error`, so it was dropped, and with it the only error a
/// failed build had. Nonstop mode ends the run there, with an
/// `./main.tex:4: Emergency stop.` that names where it happened.
fn prompt_errors(log: &str) -> Vec<Diagnostic> {
    let prompt = Regex::new(r"(?m)^! (.+)$").unwrap();
    let stop = Regex::new(&format!(r"(?m)^{LOG_FILE}:(\d+): Emergency stop\.\r?$")).unwrap();
    let errors = prompt.captures_iter(log).filter_map(|capture| {
        let after = &log[capture.get(0)?.end()..];
        let before_next = prompt.find(after).map_or(after.len(), |next| next.start());
        let place = stop.captures(&after[..before_next])?;
        let file = Some(normalize_log_path(&place[1]));
        Some(diagnostic(file, place[2].parse().ok(), "error", capture[1].trim().to_string()))
    });
    errors.collect()
}

fn missing_dependency_advice(missing_file: &str) -> Diagnostic {
    match conference_template_venue(missing_file) {
        Some(venue) => advice(
            "error",
            "conference-style-missing",
            &[("file", missing_file), ("venue", venue)],
            format!(
                "Missing style file `{missing_file}`. It is part of the {venue} template and belongs next to main.tex — TeX Live cannot install it. Sync or copy it back from another copy of the project."
            ),
        ),
        None => missing_dependency(missing_file),
    }
}

/// The diagnostics of a build from the preamble format: what loading the
/// preamble reported when the format was made, then the build's own, in the
/// order one plain pass reports both.
pub(super) fn parse_format_diagnostics(preamble_output: &str, log: &str) -> Vec<Diagnostic> {
    let mut diagnostics = parse_diagnostics(preamble_output);
    for diagnostic in parse_diagnostics(log) {
        push_unique(&mut diagnostics, diagnostic);
    }
    diagnostics
}

/// From where the last engine run starts: latexmk's last `Running '…'`
/// header, unless it comes after the last of TeX's banners. latexmk before
/// 4.8x (Ubuntu 22.04's 4.76) prints its headers to stderr, which reaches the
/// combined output after all of TeX's, so slicing at the header there found
/// no TeX output at all, and a failed build reported no error; the banner
/// that opens each engine run marks the pass instead. A header before it
/// wins: a nested run (tikz external) prints banners inside the pass.
fn last_typeset_pass(log: &str) -> &str {
    static ENGINE_BANNER: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?m)^This is (?:pdf|Xe|LuaHB|Lua|e-u?p|e-|u?p)?TeX, Version").unwrap()
    });
    let header = ["pdflatex", "xelatex", "lualatex", "latex"]
        .iter()
        .filter_map(|engine| log.rfind(&format!("Running '{engine}")))
        .max();
    let banner = ENGINE_BANNER.find_iter(log).last().map(|banner| banner.start());
    let start = match (header, banner) {
        (Some(header), Some(banner)) if header > banner => banner,
        (None, Some(banner)) => banner,
        (header, _) => header.unwrap_or(0),
    };
    &log[start..]
}

fn push_unique(diagnostics: &mut Vec<Diagnostic>, candidate: Diagnostic) {
    let duplicate = diagnostics.iter().any(|item| {
        item.file == candidate.file
            && item.line == candidate.line
            && item.message == candidate.message
    });
    if !duplicate {
        diagnostics.push(candidate);
    }
}

pub(super) fn normalize_log_path(path: &str) -> String {
    let trimmed = path.trim().trim_matches('"').replace('\\', "/");
    let without_dot = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    match without_dot.rsplit_once("/./") {
        Some((_, relative)) => relative.to_string(),
        None => without_dot.to_string(),
    }
}

pub(super) fn trim_log(log: &str) -> String {
    const LIMIT: usize = 30_000;
    // Drop latexmk's startup banner ("Rc files read: NONE", version, initial setup).
    // It is not a Lattice warning and crowds the Log tab when something else is wrong.
    let trimmed = strip_latexmk_preamble(log);
    if trimmed.len() <= LIMIT {
        return trimmed;
    }
    // Byte offsets, and a latexmk log is full of accented text and of U+FFFD
    // from lossy decoding, so the cut has to be moved to a character boundary
    // — landing inside one panicked after the PDF had already been read,
    // losing a build that had in fact succeeded.
    let start = trimmed.ceil_char_boundary(trimmed.len() - LIMIT);
    format!("…\n{}", &trimmed[start..])
}

/// The log from the first engine banner on. A banner at the very start does
/// not count; with none after it, the log starts at latexmk's first run.
fn strip_latexmk_preamble(log: &str) -> String {
    let start = ["This is pdfTeX", "This is XeTeX", "This is LuaTeX", "This is TeX", "LaTeX2e"]
        .iter()
        .filter_map(|marker| log.find(marker))
        .filter(|index| *index > 0)
        .min()
        .or_else(|| log.find("Running '"))
        .unwrap_or(0);
    log[start..].trim_start().to_string()
}

#[cfg(test)]
mod tests;
