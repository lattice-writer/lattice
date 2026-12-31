//! A pasted figure's `preamble` lines (docs/editable-figures.md), judged as
//! `editable-figure.ts` judges them: which of them a document lacks, and
//! whether those only define things or must be shown first. A paste comes
//! from anyone and TeX runs the preamble, so the two apps must agree on what
//! is added unasked; a change to one is a change to the other.

use std::sync::LazyLock;

use regex::Regex;

use super::editable_figure::{BEGIN_DOCUMENT, group_end};

/// JavaScript's `\s`, which the classic app reads these lines with: unlike
/// Rust's, it holds U+FEFF and not U+0085.
fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

macro_rules! pattern {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("pattern"));
    };
}

macro_rules! space {
    () => {
        r"[\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]*"
    };
}

pattern!(
    PACKAGE_LOAD,
    concat!(
        r"\\(?:usepackage|RequirePackage)",
        space!(),
        r"(?:\[[^\]]*\]",
        space!(),
        r")?\{([^}]*)\}"
    )
);
pattern!(
    PACKAGE_LINE,
    concat!(r"^\\usepackage", space!(), r"\{[^{}]*\}$")
);
pattern!(
    COMMAND_NAME,
    concat!(
        r"\\(?:providecommand|newcommand|renewcommand|DeclareRobustCommand|DeclareMathOperator|NewDocumentCommand|ProvideDocumentCommand|RenewDocumentCommand|DeclareDocumentCommand|def)\*?",
        space!(),
        r"\{?",
        space!(),
        r"(\\[A-Za-z@]+)"
    )
);
pattern!(
    COLOR_OR_COUNTER,
    concat!(r"\\(definecolor|newcounter)", space!(), r"\{([^{}]*)\}")
);
pattern!(INPUT, concat!(r"\\input", space!(), r"\{([^{}]+)\}"));
pattern!(
    PLAIN_COLOR,
    r"^\{[A-Za-z0-9_.,\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}-]*\}$"
);
pattern!(PLAIN_COUNTER, r"^\{[A-Za-z]+\}$");
pattern!(
    PLAIN_PACKAGES,
    concat!(
        r"^\{",
        space!(),
        r"[A-Za-z0-9-]+(?:",
        space!(),
        ",",
        space!(),
        r"[A-Za-z0-9-]+)*",
        space!(),
        r"\}$"
    )
);
// `@` is a letter only after `\makeatletter`, so each reading has its own.
pattern!(NAME, r"^\\[A-Za-z]+$");
pattern!(AT_NAME, r"^\\[A-Za-z@]+$");
pattern!(
    BRACED_NAME,
    concat!(r"^\{", space!(), r"\\[A-Za-z]+", space!(), r"\}$")
);
pattern!(
    AT_BRACED_NAME,
    concat!(r"^\{", space!(), r"\\[A-Za-z@]+", space!(), r"\}$")
);

/// Commented text blanked. A comment ends where TeX's line does, at a lone
/// carriage return too: what follows one runs.
fn blank_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut comment = false;
    let mut previous = None;
    for c in text.chars() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            comment = false;
        } else if c == '%' && previous != Some('\\') {
            comment = true;
        }
        if comment {
            // The classic app's count, or two lines it takes for one differ here.
            out.extend(std::iter::repeat_n(' ', c.len_utf16()));
        } else {
            out.push(c);
        }
        previous = Some(c);
    }
    out
}

/// A command a block may hold at its top level without being shown first, and
/// the arguments it takes: the name it defines (bare or braced), then its
/// brace groups, whose bodies run only if called. Where TeX reads a group's
/// text at once (a colour, a counter, a package), it must be `plain`. None
/// replaces a command the document has, as `\DeclareRobustCommand` would.
struct Definer {
    names: bool,
    groups: usize,
    options: bool,
    plain: Option<&'static LazyLock<Regex>>,
}

fn definer(name: &str) -> Option<Definer> {
    let command = |groups, options| Definer {
        names: true,
        groups,
        options,
        plain: None,
    };
    let data = |groups, plain| Definer {
        names: false,
        groups,
        options: false,
        plain: Some(plain),
    };
    Some(match name {
        "providecommand" | "newcommand" | "DeclareMathOperator" => command(1, true),
        "NewDocumentCommand" | "ProvideDocumentCommand" => command(2, false),
        "definecolor" => data(3, &PLAIN_COLOR),
        "newcounter" => data(1, &PLAIN_COUNTER),
        "usepackage" => data(1, &PLAIN_PACKAGES),
        _ => return None,
    })
}

fn is_mode(name: &str) -> bool {
    matches!(
        name,
        "makeatletter" | "makeatother" | "ExplSyntaxOn" | "ExplSyntaxOff"
    )
}

/// Whether `block` only defines things: nothing at its top level runs but a
/// definition (`isDefinitionsOnly`).
pub fn is_definitions_only<S: AsRef<str>>(block: &[S]) -> bool {
    let code = blank_comments(&join(block));
    let mut current: Option<Definer> = None;
    // Arguments `current` still takes, the command it defines first.
    let mut left = 0;
    let mut at_letter = false;
    let mut index = 0;
    while let Some(c) = code[index..].chars().next() {
        let naming = current
            .as_ref()
            .is_some_and(|d| d.names && left == d.groups + 1);
        if is_space(c) {
            index += c.len_utf8();
        } else if c == '\\' {
            let rest = &code[index + 1..];
            let letters = rest
                .find(|c: char| !(c.is_ascii_alphabetic() || (at_letter && c == '@')))
                .unwrap_or(rest.len());
            let length = if letters > 0 {
                letters
            } else {
                rest.chars().next().map_or(0, char::len_utf8)
            };
            let word = &code[index..index + 1 + length];
            index += word.len();
            let name = if at_letter { &AT_NAME } else { &NAME };
            if naming && name.is_match(word) {
                left -= 1;
                continue;
            }
            if left > 0 {
                return false;
            }
            current = definer(&word[1..]);
            if let Some(definer) = &current {
                left = definer.groups + usize::from(definer.names);
            } else if !is_mode(&word[1..]) {
                return false;
            } else if word == "\\makeatletter" || word == "\\makeatother" {
                at_letter = word == "\\makeatletter";
            }
        } else if c == '{' {
            let (Some(definer), Some(end)) = (&current, group_end(&code, index)) else {
                return false;
            };
            if left == 0 {
                return false;
            }
            let group = &code[index..end];
            let braced = if at_letter {
                &AT_BRACED_NAME
            } else {
                &BRACED_NAME
            };
            let fits = if naming {
                braced.is_match(group)
            } else {
                definer.plain.is_none_or(|plain| plain.is_match(group))
            };
            if !fits {
                return false;
            }
            left -= 1;
            index = end;
        } else if current.as_ref().is_some_and(|d| d.options)
            && left > 0
            && matches!(c, '*' | '[' | ']' | '0'..='9')
        {
            index += 1;
        } else {
            return false;
        }
    }
    left == 0
}

fn join<S: AsRef<str>>(lines: &[S]) -> String {
    lines
        .iter()
        .map(AsRef::as_ref)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Code lines alone, trimmed: what two copies of a statement share.
fn code_lines(text: &str) -> String {
    blank_comments(text)
        .split('\n')
        .map(|line| line.trim_matches(is_space))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A block's lines as whole statements, so none is ever added in half: a line
/// runs on while a brace group is open or the next starts with an argument.
/// Comments above a statement go with it.
fn statements<S: AsRef<str>>(block: &[S]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut depth = 0isize;
    for line in join(block).split('\n') {
        let code = code_lines(line);
        if code.starts_with(['{', '['])
            && code_lines(&lines.join("\n")).is_empty()
            && let Some(last) = found.pop()
        {
            lines.insert(0, last);
        }
        let mut escaped = false;
        for c in code.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        lines.push(line.to_string());
        if !code.is_empty() && depth <= 0 {
            found.push(lines.join("\n"));
            lines.clear();
            depth = 0;
        }
    }
    // A group that never closes stays one statement, so it is shown whole.
    let rest = lines.join("\n");
    if !code_lines(&rest).is_empty() {
        found.push(rest);
    }
    found
}

/// The commands, colors and counters `code` defines.
fn defined_names(code: &str) -> Vec<String> {
    let commands = COMMAND_NAME
        .captures_iter(code)
        .map(|found| found[1].to_string());
    let others = COLOR_OR_COUNTER
        .captures_iter(code)
        .map(|found| format!("{} {}", &found[1], found[2].trim_matches(is_space)));
    commands.chain(others).collect()
}

fn loaded_packages(code: &str) -> Vec<String> {
    PACKAGE_LOAD
        .captures_iter(code)
        .flat_map(|found| {
            found[1]
                .split(',')
                .map(|name| name.trim_matches(is_space).to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `\DeclareRobustCommand` read as `\newcommand`: it is no definition to add
/// unasked, but is one to skip when its command exists.
fn robust_as_new(code: &str) -> String {
    let mut parts = code.split("\\DeclareRobustCommand");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let longer = part.starts_with(|c: char| c.is_ascii_alphabetic());
        out.push_str(if longer {
            "\\DeclareRobustCommand"
        } else {
            "\\newcommand"
        });
        out.push_str(part);
    }
    out
}

/// The lines of a figure's preamble block that `source` does not have yet
/// (`preambleLinesToAdd`). A definition is there once its name is defined
/// anywhere in the document or in `known`, the files its preamble loads (a
/// second `\newcommand` would not compile); any other statement, a setting
/// say, only once the preamble holds it as written. `packages` are loaded by
/// the figure's own lines already.
pub fn preamble_lines_to_add<S: AsRef<str>>(
    source: &str,
    known: &str,
    preamble: &[S],
    packages: &[String],
) -> Vec<String> {
    let end = BEGIN_DOCUMENT
        .find(source)
        .map_or(source.len(), |found| found.start());
    let before = format!("{}\n{known}", &source[..end]);
    let written = format!("\n{}\n", code_lines(&before));
    let names = defined_names(&blank_comments(&format!("{source}\n{known}")));
    let mut loaded = loaded_packages(&blank_comments(&before));
    loaded.extend_from_slice(packages);
    // `\makeatletter` and its kind are needed around missing lines even where
    // the document has them.
    let mode = |statement: &str| {
        let code = code_lines(statement);
        let mut chars = code.chars();
        chars.next();
        is_mode(chars.as_str())
    };
    let missing: Vec<String> = statements(preamble)
        .into_iter()
        .filter(|statement| {
            let code = code_lines(statement);
            if mode(statement) {
                return true;
            }
            if written.contains(&format!("\n{code}\n")) {
                return false;
            }
            if PACKAGE_LINE.is_match(&code) {
                return !loaded_packages(&code)
                    .iter()
                    .all(|name| loaded.contains(name));
            }
            let defines = defined_names(&code);
            let only_defines =
                is_definitions_only(&["\\makeatletter", robust_as_new(&code).as_str()]);
            !(only_defines
                && !defines.is_empty()
                && defines.iter().all(|name| names.contains(name)))
        })
        .collect();
    if missing.iter().all(|statement| mode(statement)) {
        return Vec::new();
    }
    missing
        .iter()
        .flat_map(|statement| statement.split('\n').map(str::to_string))
        .collect()
}

/// Whether adding `lines` needs a yes first (`preambleNeedsConfirmation`).
pub fn needs_confirmation(lines: &[String]) -> bool {
    !lines.is_empty() && !is_definitions_only(lines)
}

/// Project files a root document's preamble brings in, whose definitions
/// count as its own (`preambleFiles`).
pub fn preamble_files(source: &str) -> Vec<String> {
    let Some(begin) = BEGIN_DOCUMENT.find(source) else {
        return Vec::new();
    };
    loaded_files(&source[..begin.start()])
}

/// Project files `code` brings in with `\input` or as a package, comments
/// aside (`loadedFiles`).
pub fn loaded_files(code: &str) -> Vec<String> {
    let live = blank_comments(code);
    let has_extension = |name: &str| {
        name.rsplit_once('.').is_some_and(|(_, extension)| {
            !extension.is_empty() && extension.chars().all(|c| c.is_ascii_alphabetic())
        })
    };
    let inputs = INPUT.captures_iter(&live).map(|found| {
        let name = &found[1];
        if has_extension(name) {
            name.to_string()
        } else {
            format!("{name}.tex")
        }
    });
    let packages = loaded_packages(&live)
        .into_iter()
        .map(|name| format!("{name}.sty"));
    inputs.chain(packages).collect()
}

#[cfg(test)]
mod tests;
