//! Pictures and HTML pages in Markdown, as a note on one of them finds it
//! again after its source changed. `src/editor/comments/drawn-blocks.ts` is
//! the same rules for the editor: the two must give the same answer on every
//! text, or an agent edits another picture than the one the writer sees marked.

use std::{collections::BTreeMap, ops::Range};

/// How much text on either side of a passage a note keeps (UTF-16 units in
/// the editor), and how much of it makes a place distinctive.
const CONTEXT_UNITS: usize = crate::notes::CONTEXT;

/// One picture or page, by the bytes it is written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnBlock {
    pub range: Range<usize>,
    /// An HTML page (`<iframe>`) rather than a picture.
    pub page: bool,
    /// What its source or `src` names.
    pub file: String,
    /// What it says besides its file, read rather than as written, so that the
    /// editor writing it anew under another file leaves it equal.
    pub rest: Vec<String>,
}

impl DrawnBlock {
    /// The file's name without its path; empty for a picture carried in the text.
    pub fn file_name(&self) -> &str {
        if self.file.starts_with("data:") {
            return "";
        }
        let path = self.file.split(['?', '#']).next().unwrap_or_default();
        path.split('/').rfind(|part| !part.is_empty()).unwrap_or_default()
    }
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn skip_space(text: &[u8], mut at: usize) -> usize {
    while text.get(at).is_some_and(|byte| is_space(*byte)) {
        at += 1;
    }
    at
}

fn find(text: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    text.get(from..)?.windows(needle.len()).position(|window| window == needle).map(|at| from + at)
}

fn decode_entities(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match entity(rest) {
            Some((ch, length)) => {
                out.push(ch);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The character reference `text` starts with, and how many bytes it takes.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(11).position(|byte| byte == b';')?;
    let name = &text[1..end];
    let number = |digits: &str, radix: u32, most: usize| {
        (!digits.is_empty() && digits.len() <= most && digits.chars().all(|ch| ch.is_digit(radix)))
            .then(|| u32::from_str_radix(digits, radix).ok())
            .flatten()
            .filter(|code| *code > 0)
            .and_then(char::from_u32)
    };
    let ch = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let digits = name.strip_prefix('#')?;
            match digits.strip_prefix(['x', 'X']) {
                Some(hex) => number(hex, 16, 6)?,
                None => number(digits, 10, 7)?,
            }
        }
    };
    Some((ch, end + 1))
}

/// `value` without the backslashes that escape punctuation.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        let escaped = (ch == '\\').then(|| chars.next_if(char::is_ascii_punctuation)).flatten();
        out.push(escaped.unwrap_or(ch));
    }
    out
}

fn unescaped(value: &str) -> String {
    decode_entities(&unescape(value))
}

/// Alt text without its inline marks: the editor keeps only the words of one, so
/// `*loss* $x^2$` comes back as `loss x^2` when it writes the picture anew.
fn words(alt: &str) -> String {
    let mut out = String::new();
    let mut rest = alt;
    while let Some(ch) = rest.chars().next() {
        if let Some(close) = rest.strip_prefix("](").and_then(|after| after.find(')')) {
            rest = &rest[close + 3..];
            continue;
        }
        if !"*_`~$[]".contains(ch) {
            out.push(ch);
        }
        rest = &rest[ch.len_utf8()..];
    }
    out
}

/// What a picture can say besides its file, in every way it is written.
const PICTURE_SAYS: [&str; 4] = ["alt", "title", "width", "align"];

/// `![alt](destination "title")` at `from`.
fn markdown_image(source: &str, from: usize) -> Option<DrawnBlock> {
    let text = source.as_bytes();
    let mut at = from + 2;
    let mut depth = 0;
    loop {
        match *text.get(at)? {
            b'\n' if text.get(at + 1) == Some(&b'\n') => return None,
            b'\\' => at += 1,
            b'[' => depth += 1,
            b']' if depth == 0 => break,
            b']' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    if text.get(at + 1) != Some(&b'(') {
        return None;
    }
    let alt = unescaped(&source[from + 2..at]);
    let mut title = String::new();
    at = skip_space(text, at + 2);
    let destination = if text.get(at) == Some(&b'<') {
        let close = find(text, at + 1, b">")?;
        if text[at..close].contains(&b'\n') {
            return None;
        }
        let destination = &source[at + 1..close];
        at = close + 1;
        destination
    } else {
        let start = at;
        let mut depth = 0;
        while let Some(&byte) = text.get(at) {
            match byte {
                b'\\' => at += 1,
                b')' if depth == 0 => break,
                byte if is_space(byte) => break,
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            at += 1;
        }
        // A trailing backslash steps past the end.
        at = at.min(text.len());
        source.get(start..at)?
    };
    at = skip_space(text, at);
    if let Some(&open @ (b'"' | b'\'' | b'(')) = text.get(at) {
        let close = if open == b'(' { b')' } else { open };
        at += 1;
        let start = at;
        while text.get(at).is_some_and(|byte| *byte != close) {
            if text[at] == b'\\' {
                at += 1;
            }
            at += 1;
        }
        title = unescaped(source.get(start..at.min(text.len()))?);
        at = skip_space(text, at + 1);
    }
    (text.get(at) == Some(&b')')).then(|| DrawnBlock {
        range: from..at + 1,
        page: false,
        file: unescaped(destination),
        rest: vec![words(&alt), title, String::new(), String::new()],
    })
}

/// The opening tag whose name ends at `at`: where it ends and what its
/// attributes say.
fn open_tag(source: &str, mut at: usize) -> Option<(usize, BTreeMap<String, String>)> {
    let text = source.as_bytes();
    let mut attributes = BTreeMap::new();
    loop {
        at = skip_space(text, at);
        match *text.get(at)? {
            b'<' => return None,
            b'>' => return Some((at + 1, attributes)),
            b'/' => {
                at += 1;
                continue;
            }
            _ => {}
        }
        let start = at;
        at += 1;
        while text.get(at).is_some_and(|byte| !is_space(*byte) && !b"=/>".contains(byte)) {
            at += 1;
        }
        let name = &text[start..at];
        let mut value = "";
        let equals = skip_space(text, at);
        if text.get(equals) == Some(&b'=') {
            at = skip_space(text, equals + 1);
            if let Some(&quote @ (b'"' | b'\'')) = text.get(at) {
                let close = find(text, at + 1, &[quote])?;
                value = &source[at + 1..close];
                at = close + 1;
            } else {
                let from = at;
                while text.get(at).is_some_and(|byte| !is_space(*byte) && *byte != b'>') {
                    at += 1;
                }
                value = &source[from..at];
            }
        }
        attributes
            .entry(source[start..start + name.len()].to_lowercase())
            .or_insert_with(|| decode_entities(value));
    }
}

/// `<img …>` or `<iframe …></iframe>` at `from`.
fn html_block(source: &str, from: usize) -> Option<DrawnBlock> {
    let text = source.as_bytes();
    let (name, page) =
        [(&b"<img"[..], false), (&b"<iframe"[..], true)].into_iter().find(|(name, _)| {
            text.get(from..from + name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name))
                && text
                    .get(from + name.len())
                    .is_some_and(|byte| is_space(*byte) || b"/>".contains(byte))
        })?;
    let (mut to, attributes) = open_tag(source, from + name.len())?;
    let said = |key: &str| attributes.get(key).cloned().unwrap_or_default();
    let file = said("src");
    let rest = if page {
        attributes
            .iter()
            .filter(|(key, _)| *key != "src")
            .map(|(key, value)| format!("{key}={value}"))
            .collect()
    } else {
        PICTURE_SAYS.map(|key| if key == "alt" { words(&said(key)) } else { said(key) }).to_vec()
    };
    if page {
        let close = skip_space(text, to);
        if !text.get(close..close + 9)?.eq_ignore_ascii_case(b"</iframe>") {
            return None;
        }
        to = close + 9;
    }
    Some(DrawnBlock { range: from..to, page, file, rest })
}

fn line_end(text: &[u8], at: usize) -> usize {
    find(text, at, b"\n").unwrap_or(text.len())
}

/// A line's fence, after the markers of the quotes and list items around it:
/// its character, its length and the rest of the line.
fn fence(line: &[u8]) -> Option<(u8, usize, &[u8])> {
    let mut at = 0;
    loop {
        match line.get(at)? {
            b' ' | b'\t' | b'>' => at += 1,
            b'-' | b'*' | b'+' if matches!(line.get(at + 1), Some(b' ' | b'\t')) => at += 2,
            b'0'..=b'9' => {
                let digits = line[at..].iter().take_while(|byte| byte.is_ascii_digit()).count();
                if digits > 9
                    || !matches!(line.get(at + digits), Some(b'.' | b')'))
                    || !matches!(line.get(at + digits + 1), Some(b' ' | b'\t'))
                {
                    return None;
                }
                at += digits + 2;
            }
            _ => break,
        }
    }
    let mark = *line.get(at)?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let length = line[at..].iter().take_while(|byte| **byte == mark).count();
    (length >= 3).then(|| (mark, length, &line[at + length..]))
}

/// Past the fenced code block whose opening line starts at `at`, or `None`
/// where none does.
fn fenced_code(text: &[u8], at: usize) -> Option<usize> {
    let (mark, length, info) = fence(&text[at..line_end(text, at)])?;
    if mark == b'`' && info.contains(&b'`') {
        return None;
    }
    let mut line = line_end(text, at) + 1;
    while line < text.len() {
        let end = line_end(text, line);
        if let Some((close, count, rest)) = fence(&text[line..end])
            && close == mark
            && count >= length
            && rest.iter().all(|byte| is_space(*byte))
        {
            return Some(end);
        }
        line = end + 1;
    }
    Some(text.len())
}

/// Past the code span opened by the backticks at `at`, or past the backticks
/// where nothing closes them.
fn code_span(text: &[u8], at: usize) -> usize {
    let ticks = |from: usize| text[from..].iter().take_while(|byte| **byte == b'`').count();
    let length = ticks(at);
    let end = at + length;
    let mut next = end;
    while next < text.len() {
        if text[next] == b'\n' && text.get(next + 1) == Some(&b'\n') {
            break;
        }
        if text[next] != b'`' {
            next += 1;
            continue;
        }
        let count = ticks(next);
        if count == length {
            return next + count;
        }
        next += count;
    }
    end
}

/// Every picture and page `source` shows, in order: one written inside code or
/// a comment is only words.
pub fn drawn_blocks(source: &str) -> Vec<DrawnBlock> {
    // Every byte compared here is ASCII, so no match starts inside a character.
    let text = source.as_bytes();
    let mut blocks = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if (at == 0 || text[at - 1] == b'\n')
            && let Some(past) = fenced_code(text, at)
        {
            at = past;
            continue;
        }
        match text[at] {
            b'\\' => at += 2,
            b'`' => at = code_span(text, at),
            b'<' if text[at..].starts_with(b"<!--") => {
                at = find(text, at + 4, b"-->").map_or(text.len(), |close| close + 3);
            }
            byte => {
                let block = match byte {
                    b'<' => html_block(source, at),
                    b'!' if text.get(at + 1) == Some(&b'[') => markdown_image(source, at),
                    _ => None,
                };
                match block {
                    Some(block) => {
                        at = block.range.end;
                        blocks.push(block);
                    }
                    None => at += 1,
                }
            }
        }
    }
    blocks
}

/// The picture or page `quote` is, exactly and alone; `None` for a passage of
/// text.
pub fn quoted_block(quote: &str) -> Option<DrawnBlock> {
    let block = if quote.starts_with('<') {
        html_block(quote, 0)
    } else if quote.starts_with("![") {
        markdown_image(quote, 0)
    } else {
        None
    };
    block.filter(|block| block.range.end == quote.len())
}

/// The longest picture or page a side is stretched over, in UTF-16 units: an
/// inlined `data:` one is not worth saving.
const STRETCH: usize = 1024;

/// The text a note on a picture or page keeps on either side of the bytes
/// `range`: 32 UTF-16 units in whole characters, stretched over a neighbouring
/// picture or page it would cut, whose file may only be named after the cut
/// (`contextAround`).
pub fn context_around(text: &str, range: &Range<usize>) -> (String, String) {
    fn fitting(chars: impl Iterator<Item = char>) -> Vec<char> {
        let mut units = 0;
        chars
            .take_while(|found| {
                units += found.len_utf16();
                units <= CONTEXT_UNITS
            })
            .collect()
    }
    let before = fitting(text[..range.start].chars().rev());
    let after = fitting(text[range.end..].chars());
    let mut start = range.start - before.iter().map(|found| found.len_utf8()).sum::<usize>();
    let mut end = range.end + after.iter().map(|found| found.len_utf8()).sum::<usize>();
    for block in drawn_blocks(text) {
        let block = block.range;
        if text[block.clone()].encode_utf16().count() > STRETCH {
            continue;
        }
        if block.start < start && start <= block.end {
            start = block.start;
        }
        if block.start <= end && end < block.end {
            end = block.end;
        }
    }
    (text[start..range.start].to_string(), text[range.end..end].to_string())
}

/// Whether `prefix` still stands before `block` and `suffix` after it. A side
/// shorter than a note keeps reached that end of the file, and has to reach it
/// still: an empty side would otherwise match beside any block (`sidesBeside`).
pub fn sides_beside(text: &str, block: &Range<usize>, prefix: &str, suffix: &str) -> [bool; 2] {
    // A side one unit short may have left out half a character, not reached an end.
    let short = |side: &str| side.encode_utf16().count() < CONTEXT_UNITS - 1;
    [
        text[..block.start].ends_with(prefix) && (!short(prefix) || block.start == prefix.len()),
        text[block.end..].starts_with(suffix)
            && (!short(suffix) || text.len() - block.end == suffix.len()),
    ]
}
