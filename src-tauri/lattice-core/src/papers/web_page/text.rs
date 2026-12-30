//! Words and lines as Markdown.

use super::regex;

/// Words as Markdown: only what would otherwise be read as markup is escaped.
/// `before` is the character the words follow.
pub(super) fn escape(text: &str, before: Option<char>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut previous = before;
    for (i, &original) in chars.iter().enumerate() {
        if matches!(original, '\u{200b}' | '\u{ad}' | '\u{feff}' | '\u{1}') {
            continue;
        }
        let next = chars.get(i + 1).copied();
        // \u{2} is a line break the page asked for.
        let c = if original != '\u{2}' && original.is_whitespace() {
            if matches!(previous, Some(' ' | '\u{2}' | '\u{1}')) {
                continue;
            }
            ' '
        } else {
            original
        };
        let at_line_start = out.trim_end().is_empty();
        let task_box = next == Some(' ') || next == Some('x') && chars.get(i + 2) == Some(&']');
        // Character references rather than backslashes wherever `\[`, `\(`
        // and their closers would be read as the delimiters of a formula.
        let reference = match c {
            '[' if next == Some('^') || at_line_start && task_box => Some("&#91;"),
            ']' if matches!(next, Some('(' | ':')) => Some("&#93;"),
            '\\' if matches!(next, Some('[' | ']' | '(' | ')')) => Some("&#92;"),
            _ => None,
        };
        previous = Some(c);
        if let Some(reference) = reference {
            out.push_str(reference);
            continue;
        }
        let escaped = match c {
            '*' | '`' | '$' | '<' => true,
            '_' => {
                !(i > 0
                    && chars[i - 1].is_alphanumeric()
                    && next.is_some_and(char::is_alphanumeric))
            }
            '\\' => next.is_some_and(|n| n.is_ascii_punctuation()),
            '~' => next == Some('~') || i > 0 && chars[i - 1] == '~',
            '&' => next.is_some_and(|n| n.is_ascii_alphanumeric() || n == '#'),
            _ => false,
        };
        if escaped {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Inline Markdown split into paragraphs at its display formulas, each made
/// safe from being read as a heading, list or quotation.
pub(super) fn paragraphs(inline: &str) -> Vec<String> {
    inline
        .split('\u{1}')
        .filter_map(|part| {
            if part.starts_with("$$\n") {
                return Some(part.to_string());
            }
            let part = part.trim().trim_end_matches("  \n").trim();
            if part.is_empty() {
                return None;
            }
            let lines = regex!(r" *\n\s*").replace_all(part, "  \n");
            let opener = regex!(r"^(#{1,6} |[-+] |>|\d+[.)] )");
            let safe = opener.replace(&lines, |found: &regex::Captures| {
                let marker = &found[1];
                match marker.find(['.', ')']) {
                    Some(at) if marker.starts_with(|c: char| c.is_ascii_digit()) => {
                        format!("{}\\{}", &marker[..at], &marker[at..])
                    }
                    _ => format!("\\{marker}"),
                }
            });
            Some(safe.into_owned())
        })
        .collect()
}

pub(super) fn indent(text: &str, width: usize) -> String {
    let margin = " ".repeat(width);
    text.lines()
        .map(|line| if line.is_empty() { String::new() } else { format!("{margin}{line}") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The words of a heading's Markdown, as the reader sees them.
pub(super) fn strip_markup(markdown: &str) -> String {
    let marks = regex!(r"\[\^\d+\]|<[^>]*>|[*`\\]|\]\([^)]*\)|\[");
    marks.replace_all(markdown, "").into_owned()
}

/// The anchor the reader gives a heading.
pub(super) fn slug(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else {
                c.is_whitespace().then_some('-')
            }
        })
        .collect()
}

pub(super) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// A `<summary>` is HTML, where Markdown's marks would show as they are. Its
/// formulas are still read, so they are left alone.
pub(super) fn summary_html(markdown: &str) -> String {
    let linked = regex!(r"\[([^\]]*)\]\([^)]*\)").replace_all(markdown, "$1");
    let strong = regex!(r"\*\*([^*]+)\*\*").replace_all(&linked, "<strong>$1</strong>");
    let emphasis = regex!(r"(^|[^\\*])\*([^*]+)\*").replace_all(&strong, "$1<em>$2</em>");
    let mut out = String::new();
    let mut math = false;
    let mut chars = emphasis.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => {
                let next = chars.next().unwrap_or_default();
                if math {
                    out.push('\\');
                    out.push(next);
                } else {
                    match next {
                        '<' => out.push_str("&lt;"),
                        '&' => out.push_str("&amp;"),
                        _ => out.push(next),
                    }
                }
            }
            '$' => {
                math = !math;
                out.push('$');
            }
            _ => out.push(c),
        }
    }
    out
}
