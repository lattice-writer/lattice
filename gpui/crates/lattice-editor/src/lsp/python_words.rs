//! Python's keywords and dunder names, offered without the server.
//!
//! `ty` does list keywords, but it answers a bare prefix with up to 1000
//! names ranked by its own idea of relevance and marked incomplete: `__`
//! gets auto-import candidates from the standard library and not the dunder
//! names, and the answer to any prefix comes only after the server has
//! scanned the environment. These words need none of that, so the menu has
//! them at the keystroke; the server's own entry for the same word is then
//! left out by the menu's de-duplication.

use std::ops::Range;

use gpui::App;

use crate::completion::{CompletionItem, CompletionList, CompletionQuery, CompletionSource};

const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "case", "class",
    "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
    "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return",
    "try", "type", "while", "with", "yield",
];

const DUNDERS: &[&str] = &[
    "__abs__",
    "__add__",
    "__aenter__",
    "__aexit__",
    "__aiter__",
    "__all__",
    "__and__",
    "__anext__",
    "__annotations__",
    "__await__",
    "__bool__",
    "__builtins__",
    "__bytes__",
    "__call__",
    "__ceil__",
    "__class__",
    "__class_getitem__",
    "__complex__",
    "__contains__",
    "__copy__",
    "__debug__",
    "__deepcopy__",
    "__del__",
    "__delattr__",
    "__delete__",
    "__delitem__",
    "__dict__",
    "__dir__",
    "__divmod__",
    "__doc__",
    "__enter__",
    "__eq__",
    "__exit__",
    "__file__",
    "__float__",
    "__floor__",
    "__floordiv__",
    "__format__",
    "__fspath__",
    "__ge__",
    "__get__",
    "__getattr__",
    "__getattribute__",
    "__getitem__",
    "__getstate__",
    "__gt__",
    "__hash__",
    "__iadd__",
    "__import__",
    "__index__",
    "__init__",
    "__init_subclass__",
    "__int__",
    "__invert__",
    "__iter__",
    "__le__",
    "__len__",
    "__length_hint__",
    "__loader__",
    "__lshift__",
    "__lt__",
    "__main__",
    "__matmul__",
    "__missing__",
    "__mod__",
    "__module__",
    "__mul__",
    "__name__",
    "__ne__",
    "__neg__",
    "__new__",
    "__next__",
    "__or__",
    "__package__",
    "__pos__",
    "__post_init__",
    "__pow__",
    "__qualname__",
    "__reduce__",
    "__repr__",
    "__reversed__",
    "__round__",
    "__rshift__",
    "__set__",
    "__set_name__",
    "__setattr__",
    "__setitem__",
    "__setstate__",
    "__slots__",
    "__spec__",
    "__str__",
    "__sub__",
    "__truediv__",
    "__trunc__",
    "__xor__",
];

/// Where in `before` (the text up to the caret) a name is being typed, and
/// what is typed of it. `None` inside a comment or a string, after a `.`
/// (an attribute, which only the server knows) and for a word that starts
/// with a digit.
fn typed_word(before: &str) -> Option<&str> {
    let line = before.rsplit('\n').next().unwrap_or(before);
    let start = line
        .char_indices()
        .rev()
        .take_while(|(_, ch)| ch.is_alphanumeric() || *ch == '_')
        .last()
        .map_or(line.len(), |(at, _)| at);
    let (head, word) = line.split_at(start);
    if word.is_empty() || word.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    if head.trim_end().ends_with('.') {
        return None;
    }
    let mut quote: Option<char> = None;
    for ch in head.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => {}
            None if ch == '#' => return None,
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None => {}
        }
    }
    quote.is_none().then_some(word)
}

/// The words that start with `typed`: keywords for a plain prefix, dunder
/// names once it begins with `__`. A word equal to `typed` is already
/// written, so it is not offered again.
fn words_for(typed: &str) -> Vec<&'static str> {
    let pool = if typed.starts_with("__") {
        DUNDERS
    } else if typed.starts_with('_') {
        &[]
    } else {
        KEYWORDS
    };
    pool.iter()
        .copied()
        .filter(|word| word.starts_with(typed) && *word != typed)
        .collect()
}

pub struct PythonWords;

impl CompletionSource for PythonWords {
    fn complete(&self, query: &CompletionQuery, _: &App) -> Option<CompletionList> {
        let typed = typed_word(query.before)?;
        let words = words_for(typed);
        if words.is_empty() {
            return None;
        }
        let range: Range<usize> = query.offset - typed.len()..query.offset;
        let items = words
            .into_iter()
            .map(|word| CompletionItem {
                label: word.into(),
                insert: word.to_string(),
                caret: None,
                detail: None,
                kind: Default::default(),
                reopen: false,
                pick: None,
            })
            .collect();
        Some(CompletionList { range, items })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The captain's report: typing `de` offered no `def`, and `__` no dunders.
    #[test]
    fn de_offers_def_and_del() {
        let typed = typed_word("class A:\n    de").unwrap();
        assert_eq!(typed, "de");
        assert_eq!(words_for(typed), ["def", "del"]);
    }

    #[test]
    fn double_underscore_offers_dunders() {
        let words = words_for(typed_word("__").unwrap());
        assert!(words.contains(&"__init__") && words.contains(&"__name__"));
        assert!(words.iter().all(|word| word.starts_with("__")));
    }

    #[test]
    fn narrows_by_prefix() {
        assert_eq!(words_for("__ini"), ["__init__", "__init_subclass__"]);
    }

    #[test]
    fn nothing_after_a_dot_in_a_comment_or_in_a_string() {
        assert_eq!(typed_word("values.de"), None);
        assert_eq!(typed_word("x = 1  # de"), None);
        assert_eq!(typed_word("s = \"de"), None);
        assert_eq!(typed_word("s = 'a' + de"), Some("de"));
    }

    #[test]
    fn a_complete_word_is_not_offered_again() {
        assert_eq!(words_for("def"), Vec::<&str>::new());
    }
}
