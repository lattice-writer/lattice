//! Titles a pdfLaTeX document cannot print: which entries have one, and the
//! write of the repair, which changes the bytes of that title value and no
//! others. So it does not go through `apply`, which lays the entry out again.
use super::apply::{entry_span, registered_source};
use super::*;
use crate::bib_document;
use crate::title_math::{repaired_title, TitleFault};
use std::ops::Range;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TitleRepair {
    pub path: String,
    pub key: String,
    /// The 1-based line the entry starts on.
    pub line: usize,
    pub fault: TitleFault,
    /// The title value as written, without its delimiters, and as repaired.
    pub before: String,
    pub after: String,
}

/// The bytes between the delimiters of `entry`'s title, when it is one braced
/// or quoted value rather than a macro or a concatenation.
fn title_span(entry: &str) -> Option<Range<usize>> {
    let parsed = bib_document::parse(entry).ok()?;
    let field = parsed
        .entries
        .first()?
        .fields
        .iter()
        .find(|field| field.name.eq_ignore_ascii_case("title"))?;
    let value = &entry[field.value_from..field.value_to];
    let quoted = value.starts_with('"');
    if !quoted && !value.starts_with('{') {
        return None;
    }
    // The value is one part when only its last byte closes what its first opened.
    let mut depth = 0;
    let single = value.bytes().enumerate().skip(1).all(|(at, byte)| {
        let last = at + 1 == value.len();
        match byte {
            b'{' => depth += 1,
            b'}' if depth > 0 => depth -= 1,
            b'}' => return last && !quoted,
            b'"' if quoted && depth == 0 => return last,
            _ => {}
        }
        true
    });
    single.then(|| field.value_from + 1..field.value_to - 1)
}

/// The repairs `source`'s entries need. A key the file repeats names no one
/// entry to write, so it is left to the duplicate-key finding.
pub(super) fn repairs(
    path: &str, source: &str, spans: &[(String, usize, usize)],
) -> Vec<TitleRepair> {
    spans
        .iter()
        .filter(|(key, _, _)| spans.iter().filter(|(other, _, _)| other == key).count() == 1)
        .filter_map(|(key, start, end)| {
            let entry = &source[*start..*end];
            let before = &entry[title_span(entry)?];
            let (fault, after) = repaired_title(before)?;
            Some(TitleRepair {
                path: path.to_string(),
                key: key.clone(),
                line: source[..*start].matches('\n').count() + 1,
                fault,
                before: before.to_string(),
                after,
            })
        })
        .collect()
}

/// Write one entry's title repair, or take it back: `before` is the value the
/// entry must still hold and `after` the one it gets. Returns the entry written.
pub fn set_title(
    root: &Path, path: &str, key: &str, before: &str, after: &str,
) -> Result<String, String> {
    let repairs = |from: &str, to: &str| repaired_title(from).is_some_and(|(_, new)| new == to);
    crate::bib_turn_guard::settle(root, Some(path))?;
    let sources = audit_sources(root)?;
    let whole = registered_source(&sources, path)?;
    let (start, end) = entry_span(whole, key)?.ok_or("The bibliography entry no longer exists.")?;
    let entry = &whole[start..end];
    let span = title_span(entry)
        .filter(|span| &entry[span.clone()] == before)
        .filter(|_| before != after && (repairs(before, after) || repairs(after, before)))
        .ok_or("The bibliography entry changed after the preview. Scan it again.")?;
    let mut next = whole.to_string();
    next.replace_range(start + span.start..start + span.end, after);
    let rewritten = &next[start..end - before.len() + after.len()];
    crate::papers::remember_rewrite(root, entry, rewritten, &[key]);
    let rewritten = rewritten.to_string();
    project::apply_citation_transaction_checked(
        root,
        "Fix reference title",
        vec![(path.to_string(), whole.to_string(), next)],
    )?;
    Ok(rewritten)
}

#[cfg(test)]
mod tests;
