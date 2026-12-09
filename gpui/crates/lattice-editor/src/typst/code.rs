//! Whether a place in a Typst source is markup, code or maths, as Typst
//! reads it: markup at a file's top level and in a content block `[…]`;
//! code after a `#` in markup, and inside the parentheses and braces code
//! opens; maths between `$`s. A word of prose is no name, so a ⌘-click on
//! one adds a cursor and a ⌘-hold leaves it plain (`super::identifier_span`).
//!
//! This is a scan, not a parse: it follows only what moves between those
//! modes (brackets, strings, comments, raw text and escapes), which is
//! enough to say what a name is. Every byte it acts on is ASCII, so a
//! multi-byte character is only ever stepped over.

/// What Typst reads the byte at an offset as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Markup,
    Code,
    Math,
    /// A string, a comment or raw text, where no name is.
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// The file's top level, or a content block (`block`, which `]` ends).
    Markup {
        block: bool,
    },
    /// Inside `(…)` or `{…}` in code, which `closer` ends.
    Group {
        closer: u8,
    },
    /// The expression a `#` embeds in markup or maths, at its own top level.
    /// A statement (`#let`, `#show`, …) runs to the end of its line; any
    /// other expression runs as far as `.name`, `(…)` and `[…]` go on with it.
    Embedded {
        statement: bool,
    },
    Math,
}

/// The keywords after a `#` that start a statement running to its line's end.
const STATEMENTS: &[&str] = &[
    "let", "set", "show", "import", "include", "if", "for", "while", "context", "return",
];

/// What the byte at `offset` in `text` is read as.
pub(crate) fn mode_at(text: &str, offset: usize) -> Mode {
    let bytes = text.as_bytes();
    let end = offset.min(bytes.len());
    let mut stack = vec![Frame::Markup { block: false }];
    let mut at = 0;
    while at < end {
        let frame = *stack.last().expect("the top level is never popped");
        // What no mode reads into: a comment, a string or raw text. A `//`
        // after a `:` in markup is a link's (`https://…`), not a comment.
        let skipped = match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'/')
                && !(matches!(frame, Frame::Markup { .. }) && at > 0 && bytes[at - 1] == b':') =>
            {
                Some(find(bytes, at, b"\n").unwrap_or(bytes.len()))
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                Some(find(bytes, at + 2, b"*/").map_or(bytes.len(), |close| close + 2))
            }
            b'"' if !matches!(frame, Frame::Markup { .. }) => Some(string_end(bytes, at)),
            b'`' if frame != Frame::Math => Some(raw_end(bytes, at)),
            _ => None,
        };
        if let Some(skipped) = skipped {
            if end < skipped {
                return Mode::Text;
            }
            at = skipped;
            continue;
        }
        let byte = bytes[at];
        match frame {
            Frame::Markup { block } => match byte {
                b'\\' => at += 2,
                b'$' => {
                    stack.push(Frame::Math);
                    at += 1;
                }
                b']' if block => {
                    stack.pop();
                    at += 1;
                }
                b'#' => {
                    stack.extend(embedded(bytes, at + 1));
                    at += 1;
                }
                _ => at += 1,
            },
            Frame::Math => match byte {
                b'\\' => at += 2,
                b'$' => {
                    stack.pop();
                    at += 1;
                }
                b'#' => {
                    stack.extend(embedded(bytes, at + 1));
                    at += 1;
                }
                _ => at += 1,
            },
            Frame::Group { closer } => {
                if byte == closer {
                    stack.pop();
                } else {
                    stack.extend(opened(byte));
                }
                at += 1;
            }
            Frame::Embedded { statement: true } => match byte {
                b'\n' | b';' => {
                    stack.pop();
                    at += 1;
                }
                // A closer it did not open ends the statement and closes
                // what holds it (`[#let x = 1]`).
                b')' | b'}' | b']' => {
                    stack.pop();
                }
                _ => {
                    stack.extend(opened(byte));
                    at += 1;
                }
            },
            Frame::Embedded { statement: false } => match byte {
                byte if is_name(byte) => at += 1,
                b'.' if bytes.get(at + 1).copied().is_some_and(is_name_start) => at += 1,
                b'(' | b'{' | b'[' => {
                    stack.extend(opened(byte));
                    at += 1;
                }
                // Anything else ends the expression: it is read again in
                // what holds it.
                _ => {
                    stack.pop();
                }
            },
        }
    }
    match stack.last() {
        Some(Frame::Group { .. } | Frame::Embedded { .. }) => Mode::Code,
        Some(Frame::Math) => Mode::Math,
        _ => Mode::Markup,
    }
}

/// What a `#` at `after - 1` embeds: an expression when a name or a
/// bracket follows it, else nothing (a `#` in prose).
fn embedded(bytes: &[u8], after: usize) -> Option<Frame> {
    match bytes.get(after).copied()? {
        b'(' | b'{' | b'[' => Some(Frame::Embedded { statement: false }),
        first if is_name_start(first) => {
            let word = bytes[after..]
                .iter()
                .take_while(|byte| is_name(**byte))
                .count();
            let word = std::str::from_utf8(&bytes[after..after + word]).unwrap_or_default();
            Some(Frame::Embedded {
                statement: STATEMENTS.contains(&word),
            })
        }
        _ => None,
    }
}

/// The frame a bracket opens in code.
fn opened(byte: u8) -> Option<Frame> {
    match byte {
        b'(' => Some(Frame::Group { closer: b')' }),
        b'{' => Some(Frame::Group { closer: b'}' }),
        b'[' => Some(Frame::Markup { block: true }),
        b'$' => Some(Frame::Math),
        _ => None,
    }
}

fn is_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// The first `needle` in `bytes` at or after `from`.
fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|found| from + found)
}

/// Just past the string whose opening quote is at `at`.
fn string_end(bytes: &[u8], at: usize) -> usize {
    let mut index = at + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

/// Just past the raw text whose first backtick is at `at`: it ends at the
/// next run of as many backticks as opened it (two alone are empty raw).
fn raw_end(bytes: &[u8], at: usize) -> usize {
    let ticks = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
    if ticks == 2 {
        return at + 2;
    }
    let fence = vec![b'`'; ticks];
    find(bytes, at + ticks, &fence).map_or(bytes.len(), |close| close + ticks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mode at the first character of the `nth` (from 0) `needle`.
    fn mode(source: &str, needle: &str, nth: usize) -> Mode {
        let at = source
            .match_indices(needle)
            .nth(nth)
            .expect("the needle is in the source")
            .0;
        mode_at(source, at)
    }

    #[test]
    fn prose_is_markup_and_a_name_after_a_hash_is_code() {
        let source = "#let entry = [x]\nThe entry the journal includes.\n#entry\n";
        assert_eq!(mode(source, "entry", 0), Mode::Code);
        assert_eq!(mode(source, "entry", 1), Mode::Markup);
        assert_eq!(mode(source, "entry", 2), Mode::Code);
    }

    #[test]
    fn a_statement_runs_to_the_end_of_its_line() {
        let source = "#show: journal-entry\njournal-entry in prose\n";
        assert_eq!(mode(source, "journal-entry", 0), Mode::Code);
        assert_eq!(mode(source, "journal-entry", 1), Mode::Markup);
    }

    #[test]
    fn an_expression_runs_as_far_as_its_fields_and_arguments() {
        let source = "#entry.title(full: true) and the title, #entry, entry\n";
        assert_eq!(mode(source, "title", 0), Mode::Code);
        assert_eq!(mode(source, "full", 0), Mode::Code);
        assert_eq!(mode(source, "title", 1), Mode::Markup);
        assert_eq!(mode(source, "entry", 1), Mode::Code);
        assert_eq!(mode(source, "entry", 2), Mode::Markup);
    }

    #[test]
    fn a_content_block_in_code_is_markup_again() {
        let source = "#figure(\n  image(\"plot.png\", width: 95%),\n  caption: [A plot of the entry.],\n)\nentry\n";
        assert_eq!(mode(source, "image", 0), Mode::Code);
        assert_eq!(mode(source, "caption", 0), Mode::Code);
        assert_eq!(mode(source, "entry", 0), Mode::Markup);
        assert_eq!(mode(source, "entry", 1), Mode::Markup);
    }

    #[test]
    fn a_code_block_is_code_over_its_lines() {
        let source =
            "#let journal-entry(body) = {\n  set text(size: 11pt)\n  helper(body)\n}\nhelper\n";
        assert_eq!(mode(source, "helper", 0), Mode::Code);
        assert_eq!(mode(source, "helper", 1), Mode::Markup);
    }

    #[test]
    fn strings_comments_and_raw_text_hold_no_names() {
        let source = "#let s = \"a [ helper\"\nhelper\n// #helper\n/* #helper */ `#helper` https://example.com #helper\n";
        assert_eq!(mode(source, "helper", 0), Mode::Text);
        assert_eq!(mode(source, "helper", 1), Mode::Markup);
        assert_eq!(mode(source, "helper", 2), Mode::Text);
        assert_eq!(mode(source, "helper", 3), Mode::Text);
        assert_eq!(mode(source, "helper", 4), Mode::Text);
        // The link's `//` starts no comment, so the `#` after it embeds.
        assert_eq!(mode(source, "helper", 5), Mode::Code);
    }

    #[test]
    fn maths_is_its_own_mode() {
        let source = "$ alpha + #entry $ entry\n";
        assert_eq!(mode(source, "alpha", 0), Mode::Math);
        assert_eq!(mode(source, "entry", 0), Mode::Code);
        assert_eq!(mode(source, "entry", 1), Mode::Markup);
    }

    #[test]
    fn a_statement_in_a_content_block_ends_with_it() {
        let source = "#box[#let y = 1] y\n";
        assert_eq!(mode(source, "y", 0), Mode::Code);
        assert_eq!(mode(source, "y", 1), Mode::Markup);
    }
}
