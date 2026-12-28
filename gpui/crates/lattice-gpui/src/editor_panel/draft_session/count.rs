//! The words one draft wrote: a Chinese character is one, so is an English
//! word or a number; punctuation is none, and in LaTeX neither are commands,
//! comments or the keys they name.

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
    let mut words = 0;
    let mut in_word = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if latex && c == '%' {
            while chars.next_if(|c| *c != '\n').is_some() {}
            in_word = false;
        } else if latex && c == '\\' {
            in_word = false;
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
        } else if is_cjk(c) {
            words += 1;
            in_word = false;
        } else if c.is_alphanumeric() {
            words += usize::from(!in_word);
            in_word = true;
        } else {
            // "don't", "well-known" and "3.14" stay one.
            in_word = in_word
                && matches!(c, '\'' | '’' | '-' | '.' | ',')
                && chars.peek().is_some_and(|next| {
                    next.is_alphanumeric()
                        && !is_cjk(*next)
                        && (!matches!(c, '.' | ',') || next.is_ascii_digit())
                });
        }
    }
    words
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}')
}

#[cfg(test)]
mod tests {
    use super::count;

    /// The plan's counting rule: one Chinese character is one, one English
    /// word or number is one, punctuation and LaTeX commands are none.
    #[test]
    fn counts_characters_words_and_numbers_but_not_latex() {
        assert_eq!(count("气温来自 42 个气象站。", false), 9);
        assert_eq!(count("We don't use a well-known 3.14, ever.", false), 7);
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
