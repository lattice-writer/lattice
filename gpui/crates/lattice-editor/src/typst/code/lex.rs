//! The bytes a name, a string, a comment or raw text takes in Typst code,
//! and the spaces between tokens: what the scan (`super`) reads past.

use std::ops::Range;

/// Typst's names start with a letter or `_` and go on with letters, digits,
/// `_` and `-` (Unicode's identifier characters, which `char`'s alphabetic
/// and alphanumeric classes stand in for).
pub(crate) fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

pub(crate) fn is_name_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// Whether the name at `at` follows a lone `.`, as a field or a method
/// does (`..` spreads what follows it).
pub(crate) fn is_field(bytes: &[u8], at: usize) -> bool {
    at > 0 && bytes[at - 1] == b'.' && (at < 2 || bytes[at - 2] != b'.')
}

/// Just past the name that starts at `at`, if one does.
pub(super) fn name_end(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    if !is_name_start(first) {
        return None;
    }
    let length = chars
        .find(|(_, c)| !is_name_continue(*c))
        .map_or(rest.len(), |(index, _)| index);
    Some(at + length)
}

pub(super) fn skip_spaces(bytes: &[u8], at: usize) -> usize {
    at + bytes
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

pub(super) fn skip_blank(bytes: &[u8], at: usize) -> usize {
    at + bytes
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count()
}

/// The first `needle` in `bytes` at or after `from`.
pub(super) fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|found| from + found)
}

/// Just past the string whose opening quote is at `at`.
pub(super) fn string_end(bytes: &[u8], at: usize) -> usize {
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

/// The bytes between a string's quotes (to the end, when it is not closed).
pub(crate) fn content(bytes: &[u8], string: &Range<usize>) -> Range<usize> {
    let closed = string.end > string.start + 1 && bytes[string.end - 1] == b'"';
    string.start + 1..if closed { string.end - 1 } else { string.end }
}

/// Just past the block comment opening at `at`; Typst's nest.
pub(super) fn block_comment_end(bytes: &[u8], at: usize) -> usize {
    let mut depth = 0;
    let mut index = at;
    while index + 1 < bytes.len() {
        match (bytes[index], bytes[index + 1]) {
            (b'/', b'*') => {
                depth += 1;
                index += 2;
            }
            (b'*', b'/') => {
                depth -= 1;
                index += 2;
                if depth == 0 {
                    return index;
                }
            }
            _ => index += 1,
        }
    }
    bytes.len()
}

/// Just past the raw text whose first backtick is at `at`: it ends at the
/// next run of as many backticks as opened it (two alone are empty raw).
pub(super) fn raw_end(bytes: &[u8], at: usize) -> usize {
    let ticks = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
    if ticks == 2 {
        return at + 2;
    }
    let fence = vec![b'`'; ticks];
    find(bytes, at + ticks, &fence).map_or(bytes.len(), |close| close + ticks)
}
