//! A saved full text (`paper.md`) as words, punctuation and the formulas its
//! author wrote, in reading order.

use unicode_normalization::UnicodeNormalization as _;

#[derive(Debug, PartialEq)]
pub(super) enum Item {
    /// A run of letters or of digits, compatibility forms folded, lowercase.
    Word(String),
    Mark(char),
    Formula {
        tex: String,
        /// The equation numbers its `\tag`s set, as printed: "(3)".
        numbers: Vec<String>,
        display: bool,
    },
}

/// `ch` folded as words compare it: "ﬁ" is "fi", "A" is "a".
pub(super) fn folded(ch: char) -> impl Iterator<Item = char> {
    std::iter::once(ch).nfkd().flat_map(char::to_lowercase)
}

/// Whether a word goes on from a `held` character to `ch`: letters and digits
/// are words of their own, so that "dk2" reads alike however it is spaced.
pub(super) fn same_word(held: char, ch: char) -> bool {
    held.is_alphabetic() && ch.is_alphabetic() || held.is_numeric() && ch.is_numeric()
}

#[derive(Default)]
struct Items {
    items: Vec<Item>,
    word: String,
}

impl Items {
    fn end_word(&mut self) {
        if !self.word.is_empty() {
            self.items.push(Item::Word(std::mem::take(&mut self.word)));
        }
    }

    fn push(&mut self, ch: char) {
        if !ch.is_alphanumeric() {
            self.end_word();
            if !ch.is_whitespace() {
                self.items.push(Item::Mark(ch));
            }
            return;
        }
        for ch in folded(ch).filter(|ch| ch.is_alphanumeric()) {
            if self
                .word
                .chars()
                .next_back()
                .is_some_and(|held| !same_word(held, ch))
            {
                self.end_word();
            }
            self.word.push(ch);
        }
    }

    fn formula(&mut self, tex: &str, display: bool) {
        self.end_word();
        let (tex, numbers) = standard(tex);
        self.items.push(Item::Formula {
            tex,
            numbers,
            display,
        });
    }
}

/// Where `close` next stands in `text` without a backslash before it.
fn closing(text: &str, close: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find(close) {
        let at = from + at;
        let escapes = text[..at].bytes().rev().take_while(|&b| b == b'\\').count();
        if escapes % 2 == 0 {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// The words, marks and formulas of a full text's Markdown, without what no
/// page shows: its front matter, tags, link and image addresses.
pub(super) fn items(markdown: &str) -> Vec<Item> {
    let body = markdown
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(markdown, |(_, body)| body);
    let mut out = Items::default();
    let mut rest = body;
    while let Some(ch) = rest.chars().next() {
        let after = &rest[ch.len_utf8()..];
        match ch {
            '\\' => {
                let Some(next) = after.chars().next() else {
                    break;
                };
                out.push(next);
                rest = &after[next.len_utf8()..];
                continue;
            }
            '$' => {
                let display = after.starts_with('$');
                let dollars = if display { "$$" } else { "$" };
                let tex = &rest[dollars.len()..];
                // A formula of a line does not leave its paragraph.
                if let Some(end) = closing(tex, dollars)
                    .filter(|&end| end > 0 && (display || !tex[..end].contains("\n\n")))
                {
                    // A table's cell has its bars escaped for Markdown,
                    // where "\|" alone would be TeX's double bar.
                    let line = body[..body.len() - rest.len()].rsplit('\n').next();
                    let cell = line.is_some_and(|line| line.trim_start().starts_with('|'));
                    let written = tex[..end].trim();
                    match cell {
                        true => out.formula(&written.replace("\\|", "|"), display),
                        false => out.formula(written, display),
                    }
                    rest = &tex[end + dollars.len()..];
                    continue;
                }
                out.push(ch);
            }
            '<' if after.starts_with(|next: char| next.is_ascii_alphabetic() || next == '/') => {
                if let Some(end) = after
                    .find(['>', '\n'])
                    .filter(|&end| after[end..].starts_with('>'))
                {
                    out.end_word();
                    rest = &after[end + 1..];
                    continue;
                }
                out.push(ch);
            }
            ']' if after.starts_with('(') => {
                out.push(ch);
                if let Some(end) = after.find([')', ' ', '\n']) {
                    rest = &after[end + 1..];
                    continue;
                }
            }
            // Markdown's own, which no page shows: table bars, emphasis,
            // headings, code and footnote carets. Escaped, they are text.
            '|' | '*' | '`' | '#' | '^' => out.end_word(),
            _ => out.push(ch),
        }
        rest = after;
    }
    out.end_word();
    out.items
}

/// The end of the group `text` starts with, past its "}".
fn group(text: &str) -> Option<usize> {
    let mut depth = 0_i32;
    for (at, ch) in text.char_indices() {
        depth += match ch {
            '{' => 1,
            '}' => -1,
            _ if at == 0 => return None,
            _ => 0,
        };
        if depth == 0 {
            return Some(at + 1);
        }
    }
    None
}

/// `tex` as it compiles anywhere with amsmath and amssymb, without its
/// equation numbers, and those. An author's own commands that stay are
/// refused later (`commands.txt`), and the formula is read off the page.
pub(super) fn standard(tex: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(tex.len());
    let mut numbers = Vec::new();
    let mut rest = tex;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let end = after
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(after.len());
        // A command of one sign, as `\{` or `\\`.
        let end = if end == 0 {
            after.chars().next().map_or(0, char::len_utf8)
        } else {
            end
        };
        let (name, mut tail) = after.split_at(end);
        let written = match name {
            "bm" => "\\boldsymbol",
            "mathds" => "\\mathbb",
            "textsc" => "\\text",
            "coloneqq" => ":=",
            "eqqcolon" => "=:",
            "dotsc" | "dotso" => "\\dots",
            "dotsb" | "dotsm" => "\\cdots",
            "nicefrac" => "\\frac",
            "argmax" => "\\operatorname{arg\\,max}",
            "argmin" => "\\operatorname{arg\\,min}",
            "displaystyle" | "footnotesize" | "small" | "arxivbreak" | "nonumber" | "notag" => "",
            "color" => {
                if tail.starts_with('[') {
                    tail = tail.find(']').map_or(tail, |end| &tail[end + 1..]);
                }
                tail = group(tail).map_or(tail, |end| &tail[end..]);
                ""
            }
            "label" => {
                tail = group(tail).map_or(tail, |end| &tail[end..]);
                ""
            }
            "tag" => {
                let starred = tail.strip_prefix('*');
                let argument = starred.unwrap_or(tail);
                match group(argument) {
                    Some(end) => {
                        let number = &argument[1..end - 1];
                        numbers.push(match starred {
                            Some(_) => number.to_string(),
                            None => format!("({number})"),
                        });
                        tail = &argument[end..];
                        ""
                    }
                    None => "\\tag",
                }
            }
            _ => {
                out.push('\\');
                out.push_str(name);
                rest = tail;
                continue;
            }
        };
        out.push_str(written);
        // So that the next letter does not run into the command written.
        if tail.starts_with(|ch: char| ch.is_ascii_alphabetic())
            && written.ends_with(|ch: char| ch.is_ascii_alphabetic())
        {
            out.push(' ');
        }
        rest = tail;
    }
    out.push_str(rest);
    (out.trim().to_string(), numbers)
}
