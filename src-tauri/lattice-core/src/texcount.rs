use crate::{commands, latex, project};
use regex::Regex;
use serde::Serialize;
use std::{
    io::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
    sync::LazyLock,
};

pub fn count_project(root: &Path) -> Result<WordCount, String> {
    let manifest = project::read_manifest(root)?;
    let document =
        latex::default_root(&manifest).ok_or_else(|| "No root document configured.".to_string())?;
    let absolute = project::safe_path(root, &document.path)?;
    if !absolute.is_file() {
        return Err(format!("Root document not found: {}", document.path));
    }
    let content = std::fs::read_to_string(&absolute).unwrap_or_default();
    if commands::available("texcount") {
        if let Some(count) = run_texcount(root, &document.path, None) {
            // The body is TeXcount's count of the same document with its
            // abstract cut out, so both numbers follow TeXcount's own rules
            // (math, citations, %TC instructions) and add up to the total.
            let body = without_abstract(&content, Some(root))
                .and_then(|body| run_texcount(root, &document.path, Some(&body)));
            return Ok(with_abstract(count, body));
        }
    }
    Ok(estimate_with_abstract(&content))
}

/// The estimate of the root document, with its abstract's share. The
/// estimate reads only that file, so only an abstract there is split off.
/// It drops every macro with its arguments, so an `\abstract{…}` is opened
/// for the total, or its words would never be in it.
fn estimate_with_abstract(content: &str) -> WordCount {
    let body = without_abstract(content, None).map(|body| estimate_from_latex(&body));
    with_abstract(estimate_from_latex(&open_abstract_commands(content)), body)
}

/// TeXcount on the root document, or on `stdin` in its place: run from the
/// project root either way, so `-inc` finds the same included files.
fn run_texcount(root: &Path, document: &str, stdin: Option<&str>) -> Option<WordCount> {
    let mut command = commands::command("texcount");
    command.current_dir(root).args(["-inc", "-q", stdin.map_or(document, |_| "-")]);
    let output = match stdin {
        None => command.output().ok()?,
        Some(text) => {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let written = child.stdin.take()?.write_all(text.as_bytes());
            let output = child.wait_with_output().ok()?;
            written.ok()?;
            output
        }
    };
    output
        .status
        .success()
        .then(|| parse_texcount_output(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
}

/// `count` with its abstract's share: what `body`, the same count of the
/// document without its abstract, leaves out.
fn with_abstract(count: WordCount, body: Option<WordCount>) -> WordCount {
    let abstract_words = body.map(|body| count.total.saturating_sub(body.total));
    WordCount { abstract_words, ..count }
}

static BEGIN_ABSTRACT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\begin\s*\{abstract\}").unwrap());
static END_ABSTRACT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\end\s*\{abstract\}").unwrap());
static ABSTRACT_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\abstract\s*\{").unwrap());
static INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:input|include)\s*\{([^{}]+)\}").unwrap());
static BEGIN_DOCUMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\begin\s*\{document\}").unwrap());

/// `source` with every abstract cut out (`\begin{abstract}…\end{abstract}`
/// and the `\abstract{…}` some classes use), or `None` when it has none.
/// Only the document body is searched, since the counters skip the preamble,
/// and an abstract in a comment stays. With `root`, an `\input` or
/// `\include` whose file holds the abstract is inlined in its place, as
/// TeXcount's `-inc` would read it; every other include is left to `-inc`.
fn without_abstract(source: &str, root: Option<&Path>) -> Option<String> {
    cut_abstracts(source, root, body_start(source), &mut Vec::new())
}

/// Where the document body starts: past a live `\begin{document}`, else at
/// the top (an included file).
fn body_start(source: &str) -> usize {
    BEGIN_DOCUMENT
        .find_iter(source)
        .find(|found| !in_comment(source, found.start()))
        .map_or(0, |found| found.end())
}

/// `without_abstract` from `body_start` on; `seen` holds the included files
/// already read, so each is read once and a loop of includes ends.
fn cut_abstracts(
    source: &str, root: Option<&Path>, body_start: usize, seen: &mut Vec<PathBuf>,
) -> Option<String> {
    let mut cuts: Vec<(usize, usize, String)> = Vec::new();
    let live = |found: &regex::Match| !in_comment(source, found.start());
    let mut from = body_start;
    while let Some(begin) = BEGIN_ABSTRACT.find_at(source, from) {
        from = begin.end();
        if !live(&begin) {
            continue;
        }
        let Some(end) = END_ABSTRACT
            .find_iter(&source[from..])
            .find(|end| !in_comment(source, from + end.start()))
        else {
            break;
        };
        from += end.end();
        cuts.push((begin.start(), from, String::new()));
    }
    for found in ABSTRACT_COMMAND.find_iter(&source[body_start..]) {
        let start = body_start + found.start();
        if in_comment(source, start) || cuts.iter().any(|cut| (cut.0..cut.1).contains(&start)) {
            continue;
        }
        if let Some(end) = closing_brace(source, body_start + found.end()) {
            cuts.push((start, end, String::new()));
        }
    }
    if let Some(root) = root {
        for found in INCLUDE.captures_iter(&source[body_start..]) {
            let whole = found.get(0).unwrap();
            let (start, end) = (body_start + whole.start(), body_start + whole.end());
            if in_comment(source, start) || cuts.iter().any(|cut| (cut.0..cut.1).contains(&start)) {
                continue;
            }
            let name = found[1].trim();
            // TeX tries `name.tex` before `name`.
            let Some(child) = [format!("{name}.tex"), name.to_string()]
                .iter()
                .filter_map(|candidate| project::safe_path(root, candidate).ok())
                .find(|path| path.is_file())
            else {
                continue;
            };
            if seen.contains(&child) {
                continue;
            }
            seen.push(child.clone());
            let Ok(text) = std::fs::read_to_string(&child) else {
                continue;
            };
            if let Some(inlined) = cut_abstracts(&text, Some(root), 0, seen) {
                cuts.push((start, end, inlined));
            }
        }
    }
    if cuts.is_empty() {
        return None;
    }
    cuts.sort_by_key(|cut| cut.0);
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for (start, end, replacement) in cuts {
        if start < at {
            continue;
        }
        out.push_str(&source[at..start]);
        // A line break in its place, so no words join across the cut.
        out.push_str(if replacement.is_empty() { "\n" } else { &replacement });
        at = end;
    }
    out.push_str(&source[at..]);
    Some(out)
}

/// `source` with each live `\abstract{…}` in its body replaced by what its
/// braces hold.
fn open_abstract_commands(source: &str) -> String {
    let start = body_start(source);
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for found in ABSTRACT_COMMAND.find_iter(&source[start..]) {
        let (open, inner) = (start + found.start(), start + found.end());
        if open < at || in_comment(source, open) {
            continue;
        }
        let Some(end) = closing_brace(source, inner) else {
            continue;
        };
        out.push_str(&source[at..open]);
        out.push(' ');
        out.push_str(&source[inner..end - 1]);
        out.push(' ');
        at = end;
    }
    out.push_str(&source[at..]);
    out
}

/// Where `line`'s comment starts: its first unescaped `%`. `\%` is a
/// percent sign, while `\\%` is a line break and then a comment.
fn comment_start(line: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, character) in line.char_indices() {
        match character {
            '%' if !escaped => return Some(at),
            '\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }
    None
}

/// Whether `at` sits in the comment on its line.
fn in_comment(source: &str, at: usize) -> bool {
    let line = &source[source[..at].rfind('\n').map_or(0, |start| start + 1)..at];
    comment_start(line).is_some()
}

/// The end of the group opened just before `from`, past its closing brace;
/// braces in comments don't count.
fn closing_brace(source: &str, from: usize) -> Option<usize> {
    let mut depth = 1;
    let mut escaped = false;
    let mut comment = false;
    for (offset, character) in source[from..].char_indices() {
        if comment {
            comment = character != '\n';
            continue;
        }
        match character {
            '%' if !escaped => comment = true,
            '\\' => {
                escaped = !escaped;
                continue;
            }
            '{' if !escaped => depth += 1,
            '}' if !escaped => {
                depth -= 1;
                if depth == 0 {
                    return Some(from + offset + 1);
                }
            }
            _ => {}
        }
        escaped = false;
    }
    None
}

fn parse_texcount_output(stdout: &str) -> Option<WordCount> {
    const LABELS: [&str; 3] = ["words in text:", "words in headers:", "words outside text"];
    // Text, headers, and captions (texcount's "outside text"), in LABELS order.
    let mut counts = [0u32; 3];
    for line in stdout.lines() {
        let lower = line.to_ascii_lowercase();
        for (count, label) in counts.iter_mut().zip(LABELS) {
            if let Some(value) = labeled_count(&lower, label) {
                *count = value;
                break;
            }
        }
    }
    let [text, headers, captions] = if counts == [0; 3] {
        // Fallback: `-sum -1` style single integer
        [stdout.lines().find_map(|line| line.trim().parse::<u32>().ok())?, 0, 0]
    } else {
        counts
    };
    let total = text.saturating_add(headers).saturating_add(captions);
    Some(WordCount {
        text,
        headers,
        captions,
        total,
        abstract_words: None,
        source: "texcount".to_string(),
    })
}

fn labeled_count(line: &str, label: &str) -> Option<u32> {
    let rest = line.split_once(label)?.1;
    rest.split(|character: char| !character.is_ascii_digit())
        .rfind(|token| !token.is_empty())
        .and_then(|token| token.parse().ok())
}

/// One word: a number with its separators (`3.14`, `1,000`), one Chinese
/// character or Japanese kana, or a run of other letters and digits joined by
/// an apostrophe or a hyphen. TeXcount counts these alike, so a count without
/// it stays close to one with it. The classic app's `WORD_COUNT`
/// (`latex-edits.ts`) is the same rule.
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\p{N}+(?:[.,]\p{N}+)+",
        r"|[\p{Han}\p{Hiragana}\p{Katakana}]",
        r"|[[\p{L}\p{N}]--[\p{Han}\p{Hiragana}\p{Katakana}]]",
        r"[[\p{L}\p{M}\p{N}]--[\p{Han}\p{Hiragana}\p{Katakana}]]*",
        r"(?:['’-][[\p{L}\p{N}]--[\p{Han}\p{Hiragana}\p{Katakana}]]",
        r"[[\p{L}\p{M}\p{N}]--[\p{Han}\p{Hiragana}\p{Katakana}]]*)*",
    ))
    .expect("valid pattern")
});

pub fn count_words(text: &str) -> usize {
    WORD.find_iter(text).count()
}

/// Rough body estimate when texcount is unavailable: strip common LaTeX noise.
fn estimate_from_latex(source: &str) -> WordCount {
    let mut text = source
        .lines()
        .map(|line| comment_start(line).map_or(line, |at| &line[..at]))
        .collect::<Vec<_>>()
        .join("\n");
    // Environments that are not body prose.
    for env in ["figure", "table", "equation", "align", "gather", "verbatim", "lstlisting"] {
        if let Ok(regex) = regex::Regex::new(&format!(r"(?s)\\begin\{{{env}\}}.*?\\end\{{{env}\}}"))
        {
            text = regex.replace_all(&text, " ").into_owned();
        }
    }
    // Keeping the braced text of \textbf and friends is hard; strip macros whole.
    if let Ok(regex) = regex::Regex::new(r"\\[A-Za-z]+\*?(\[[^\]]*\])?(\{[^}]*\})*") {
        text = regex.replace_all(&text, " ").into_owned();
    }
    text = text.replace(['{', '}', '$', '&', '#', '_', '~', '^'], " ");
    let words = count_words(&text) as u32;
    WordCount {
        text: words,
        headers: 0,
        captions: 0,
        total: words,
        abstract_words: None,
        source: "estimate".to_string(),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordCount {
    pub text: u32,
    pub headers: u32,
    pub captions: u32,
    pub total: u32,
    /// The abstract's words, part of `total`, when the document has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abstract_words: Option<u32>,
    pub source: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const PAPER: &str = r#"\documentclass{article}
\begin{document}
\begin{abstract}
We study $x^2$ effects \cite{foo} in one two three.
\end{abstract}
\section{Intro}
Body text has five words.
\end{document}
"#;

    /// The estimate's split of `source`, as `count_project` makes it
    /// without TeXcount.
    fn estimated(source: &str) -> WordCount {
        estimate_with_abstract(source)
    }

    #[test]
    fn an_abstract_environment_is_counted_apart_from_the_body() {
        let count = estimated(PAPER);
        // The estimate keeps the math's letters and drops \cite with its key:
        // "We study x 2 effects in one two three".
        assert_eq!(count.abstract_words, Some(9));
        let body = estimate_from_latex(&PAPER.replace(
            "\\begin{abstract}\nWe study $x^2$ effects \\cite{foo} in one two three.\n\\end{abstract}\n",
            "",
        ));
        assert_eq!(count.total - 9, body.total);
    }

    #[test]
    fn a_document_without_an_abstract_keeps_one_total() {
        let source = PAPER.replace("abstract", "quote");
        assert_eq!(without_abstract(&source, None), None);
        assert_eq!(estimated(&source).abstract_words, None);
    }

    #[test]
    fn a_commented_abstract_is_ignored() {
        let source = "\\begin{document}\n% \\begin{abstract}\nOld words.\n%\\end{abstract}\nPlain body text.\n\\end{document}\n";
        assert_eq!(without_abstract(source, None), None);
        // An escaped percent is no comment.
        let escaped = "\\begin{document}\n50\\% \\begin{abstract}Four words.\\end{abstract}\n\\end{document}\n";
        assert!(without_abstract(escaped, None).is_some());
        // A commented \begin before the real one doesn't swallow it.
        let both =
            PAPER.replace("\\begin{document}\n", "\\begin{document}\n% \\begin{abstract} draft\n");
        assert_eq!(estimated(&both).abstract_words, Some(9));
    }

    #[test]
    fn the_abstract_command_some_classes_use_counts_as_the_abstract() {
        let source = "\\begin{document}\n\\abstract{Short {\\em nested} abstract here.}\nBody of two.\n\\end{document}\n";
        let stripped = without_abstract(source, None).unwrap();
        assert!(!stripped.contains("Short") && stripped.contains("Body of two."));
        // The estimate drops macros with their arguments, so the command is
        // opened for its total: four words, nested braces and all.
        let count = estimated(source);
        assert_eq!((count.total, count.abstract_words), (7, Some(4)));
        // A brace in a comment does not close it.
        let commented =
            "\\begin{document}\n\\abstract{One two % note }\nthree.}\nBody.\n\\end{document}\n";
        assert_eq!(estimated(commented).abstract_words, Some(3));
        // An environment inside the command is one cut, not two.
        let nested = "\\begin{document}\n\\abstract{see \\begin{abstract}x\\end{abstract}}\nBody.\n\\end{document}\n";
        assert_eq!(
            without_abstract(nested, None).as_deref(),
            Some("\\begin{document}\n\n\nBody.\n\\end{document}\n")
        );
        // The preamble is not counted, so an abstract there is left alone.
        assert_eq!(
            without_abstract("\\abstract{Pre}\n\\begin{document}\nText\n\\end{document}", None),
            None
        );
    }

    #[test]
    fn an_abstract_in_an_included_file_is_inlined_without_it() {
        let root = TempDir::new("texcount-abstract-include");
        root.write(
            "front/abstract.tex",
            "\\begin{abstract}\nIncluded abstract words.\n\\end{abstract}\nAfter it.\n",
        );
        root.write("intro.tex", "Intro words.\n");
        // A loop of includes is read once.
        root.write("loop.tex", "\\input{loop}\n");
        let main = "\\begin{document}\n\\input{front/abstract}\n\\include{intro}\n% \\input{front/abstract}\n\\input{loop}\n\\end{document}\n";
        let body = without_abstract(main, Some(&root)).unwrap();
        assert_eq!(
            body,
            "\\begin{document}\n\n\nAfter it.\n\n\\include{intro}\n% \\input{front/abstract}\n\\input{loop}\n\\end{document}\n"
        );
        // Without the root, as the estimate reads, includes stay closed.
        assert_eq!(without_abstract(main, None), None);
    }

    /// TeXcount's own split, where it is installed: math and the citation
    /// are not words to it, and the abstract's heading goes with the abstract.
    #[test]
    fn texcount_splits_the_abstract_by_its_own_rules() {
        if !commands::available("texcount") {
            return;
        }
        let root = TempDir::new("texcount-abstract-project");
        project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
        root.write(
            "main.tex",
            PAPER.replace("\\section{Intro}", "\\section{Intro}\n\\input{more}"),
        );
        root.write("more.tex", "Three more words.\n");
        let count = count_project(&root).unwrap();
        assert_eq!(count.source, "texcount");
        assert_eq!(count.abstract_words, Some(8));
        assert_eq!(count.total, 17);
    }

    #[test]
    fn parses_verbose_texcount_output() {
        let sample = r#"
File: main.tex
Words in text: 412
Words in headers: 18
Words outside text (captions, etc.): 24
Number of headers: 6
"#;
        let count = parse_texcount_output(sample).unwrap();
        let summary = (count.text, count.headers, count.captions, count.total);
        assert_eq!((summary, count.source.as_str()), ((412, 18, 24, 454), "texcount"));
    }

    #[test]
    fn a_chinese_character_and_an_english_word_or_number_each_count_once() {
        assert_eq!(count_words("我们在桌面抓取任务上比较了三种方法。"), 17);
        assert_eq!(count_words("我们用Transformer编码"), 6);
        assert_eq!(count_words("第3章有12个GPT-4模型，准确率3.14"), 13);
        assert_eq!(count_words("It's a well-known fact — 1,000 times."), 6);
        assert_eq!(count_words("Gödel's naïve cafe\u{301}"), 3);
        assert_eq!(count_words("これはペンです"), 7);
        assert_eq!(count_words("，。！？ -- ❤\u{fe0f}"), 0);
        let count = estimate_from_latex("\\begin{document}\n我们提出一种方法。\n\\end{document}\n");
        assert_eq!(count.total, 8);
    }

    #[test]
    fn an_escaped_percent_does_not_start_a_comment() {
        let count = |line: &str| estimate_from_latex(line).total;
        assert_eq!(count(r"rose 5\% over the baseline % old note"), 5);
        assert_eq!(count(r"成功率提高了 5\%，超过基线。% 旧稿"), 11);
        // After a line break the percent is bare again.
        assert_eq!(count(r"one two \\% three"), 2);
        assert_eq!(count(r"one \\\% two % three"), 2);
    }

    #[test]
    fn estimates_without_commands() {
        let count = estimate_from_latex(
            r#"\documentclass{article}
\begin{document}
Hello world from a short paper.
% TODO ignore
\textbf{Bold words}
\end{document}
"#,
        );
        assert!(count.total >= 5);
        assert_eq!(count.source, "estimate");
    }
}
