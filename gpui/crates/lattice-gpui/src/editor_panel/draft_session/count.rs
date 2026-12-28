//! The words one draft wrote, by the status bar's rule
//! (`lattice_core::texcount::count_words`). In LaTeX, commands, comments and
//! the keys they name are not writing, so they are taken out first.

use lattice_core::texcount::count_words;

/// Commands whose braced argument is a name, not prose.
const NAMES_AN_ARGUMENT: [&str; 12] = [
    "begin",
    "end",
    "label",
    "ref",
    "eqref",
    "cite",
    "citep",
    "citet",
    "usepackage",
    "documentclass",
    "input",
    "include",
];

pub(super) fn count(text: &str, latex: bool) -> usize {
    if latex {
        count_words(&prose(text))
    } else {
        count_words(text)
    }
}

/// `text` with a space where each command or comment was.
fn prose(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            while chars.next_if(|c| *c != '\n').is_some() {}
            kept.push(' ');
        } else if c == '\\' {
            kept.push(' ');
            let mut name = String::new();
            while let Some(c) = chars.next_if(char::is_ascii_alphabetic) {
                name.push(c);
            }
            if name.is_empty() {
                chars.next();
            } else if NAMES_AN_ARGUMENT.contains(&name.as_str()) {
                chars.next_if_eq(&'*');
                while let Some(open) = chars.next_if(|c| matches!(c, '[' | '{')) {
                    let close = if open == '[' { ']' } else { '}' };
                    while chars.next().is_some_and(|c| c != close) {}
                }
            }
        } else {
            kept.push(c);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::count;

    /// The plan's counting rule: LaTeX commands, comments and named keys are
    /// not words. What is one word belongs to `texcount`'s tests.
    #[test]
    fn latex_commands_comments_and_keys_are_not_words() {
        assert_eq!(
            count(
                "\\subsection{Data} see~\\cite{zhao2021heat} % note\n\\% 50\\%",
                true
            ),
            3
        );
        assert_eq!(
            count("\\begin{itemize}\n\\item 一\n\\end{itemize}", true),
            1
        );
    }
}
