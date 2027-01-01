//! Completing an entry the bibliography already has from the same page or PDF
//! read again.
//!
//! What the entry holds was often checked by a person, and the page may be
//! read worse today than it was then. So reading it again never changes or
//! drops a value the entry has: an empty field is filled, a value that differs
//! is reported beside it (`conflicts`), and the choice stays the writer's.
//! bibcite's `add` follows the same rule, but rewrites the whole file, so
//! Lattice applies it to the entry's own text.

use super::citation_report::Conflict;
use super::upgrade::{entry_fields, entry_parts, publishes};
use crate::citation_format::{closes_at_end, reorder_names, split_names, NameOrder};
use crate::project;
use std::collections::BTreeMap;
use std::ops::Range;

/// What a citation of a page or PDF must say, or be reported without.
pub(super) const FACTS: [&str; 3] = ["title", "author", "year"];
const VENUES: [&str; 3] = ["journal", "booktitle", "howpublished"];
const ARXIV: [&str; 3] = ["eprint", "archiveprefix", "primaryclass"];
/// Fields that say something only beside the venue, or the year, they are of.
const OF_THE_VENUE: [&str; 11] = [
    "doi",
    "volume",
    "number",
    "issue",
    "pages",
    "series",
    "publisher",
    "address",
    "organization",
    "issn",
    "isbn",
];
const OF_THE_YEAR: [&str; 3] = ["month", "day", "date"];
/// Lattice once printed this as the entry's note.
const OLD_INTERNAL_NOTE: &str = "Imported from PDF; bibliographic metadata needs review";

type Fields = BTreeMap<String, String>;

/// The value of `name`, unless it is blank: braces around nothing say nothing.
pub(super) fn stated<'a>(fields: &'a Fields, name: &str) -> Option<&'a str> {
    let blank = |c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"');
    fields.get(name).map(String::as_str).filter(|value| !value.chars().all(blank))
}

/// `entry` with its empty fields filled from `record`, every other byte as it
/// was. Two things in it do change: an organisation's name gains the braces
/// that keep it whole (`Labs, World` for `{World Labs}`), and an `@misc` that
/// is given a venue takes the type that prints it. `facts_only` fills the
/// title, author and year alone. `None` when the entry cannot be edited safely.
pub(super) fn fill(entry: &str, record: &str, facts_only: bool) -> Option<String> {
    let (entry_type, entry_body) = entry_parts(entry)?;
    // A pasted record may have text around it.
    let (_, start, end) = project::bibliography_entry_spans(record).into_iter().next()?;
    let record = &record[start..end];
    let (record_type, record_body) = entry_parts(record)?;
    let (mut held, found) = (entry_fields(entry)?, entry_fields(record)?);
    let old_note = held.get("note").is_some_and(|note| note.trim() == OLD_INTERNAL_NOTE);
    if old_note {
        held.remove("note");
    }
    let body = &entry[entry_body.clone()];
    let offered = &record[record_body];
    let spans = project::bibliography_field_spans(body);
    // As the parser reads a repeated field: the last one wins.
    let local: BTreeMap<_, _> =
        spans.iter().map(|field| (body[field.name.clone()].to_ascii_lowercase(), field)).collect();
    let at = |range: &Range<usize>| entry_body.start + range.start..entry_body.start + range.end;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();

    let last = spans.last();
    // New fields copy the entry's layout: its separator and its ` = `.
    let separator = last
        .map(|field| &body[body[..field.name.start].trim_end().len()..field.name.start])
        .unwrap_or("\n  ");
    let equals = last.map(|field| &body[field.name.end..field.value.start]).unwrap_or(" = ");
    let mut added = String::new();
    let mut filled = Vec::new();
    for field in project::bibliography_field_spans(offered) {
        let name = offered[field.name.clone()].to_ascii_lowercase();
        let value = &offered[field.value.clone()];
        let respelled = name == "author" && gains_organisation_braces(&held, &found);
        if filled.contains(&name) || !(respelled || fills(&name, &held, &found, facts_only)) {
            continue;
        }
        match local.get(&name) {
            Some(blank) if is_whole(body, &blank.value) => {
                edits.push((at(&blank.value), value.to_string()))
            }
            Some(_) => return None,
            None => added.push_str(&format!(",{separator}{name}{equals}{value}")),
        }
        filled.push(name);
    }
    let was_filled = |names: &[&str]| filled.iter().any(|name| names.contains(&name.as_str()));
    if old_note && !was_filled(&["note"]) {
        let index = spans
            .iter()
            .rposition(|field| body[field.name.clone()].eq_ignore_ascii_case("note"))?;
        // With the comma before it, or, as the first field, up to the next.
        let range = match index.checked_sub(1) {
            Some(before) => spans[before].value.end..spans[index].value.end,
            None => {
                spans[0].name.start..spans.get(1).map_or(spans[0].value.end, |next| next.name.start)
            }
        };
        edits.push((at(&range), String::new()));
    }
    if was_filled(&["journal", "booktitle"])
        && entry[entry_type.clone()].eq_ignore_ascii_case("misc")
    {
        edits.push((entry_type, record[record_type].to_string()));
    }
    if !added.is_empty() {
        if last.is_some_and(|field| !is_whole(body, &field.value)) {
            return None;
        }
        let end = entry_body.start + last.map_or(0, |field| field.value.end);
        // With no field to follow, the leading comma would double the key's.
        let text = if last.is_some() { added } else { format!("{},", &added[1..]) };
        edits.push((end..end, text));
    }
    let mut completed = entry.to_string();
    // From the end, so each range still names the text it was taken from.
    edits.sort_by_key(|(range, _)| std::cmp::Reverse((range.start, range.end)));
    for (range, text) in edits {
        completed.replace_range(range, &text);
    }
    Some(completed)
}

/// Whether the record's `name` belongs in the entry: the entry has no value
/// for it, and it describes the same venue, year and arXiv work the entry does.
fn fills(name: &str, held: &Fields, found: &Fields, facts_only: bool) -> bool {
    if stated(held, name).is_some() || stated(found, name).is_none() {
        return false;
    }
    if FACTS.contains(&name) {
        return true;
    }
    if facts_only {
        return false;
    }
    // Whether the entry says nothing of `others`, or the same as the record.
    let agrees = |others: &[&str]| {
        let mut said = others.iter().filter_map(|other| Some((other, stated(held, other)?)));
        let same = |(other, held): (&&str, &str)| {
            stated(found, other).is_some_and(|found| same_value(other, held, found))
        };
        others.iter().all(|other| stated(held, other).is_none()) || said.any(same)
    };
    if VENUES.contains(&name) {
        // An address printed through howpublished names no venue.
        return !VENUES.iter().any(|venue| {
            stated(held, venue)
                .is_some_and(|value| !(*venue == "howpublished" && is_address(value)))
        });
    }
    if ARXIV.contains(&name) {
        return project::bibliography_arxiv_id(held).is_none();
    }
    if OF_THE_YEAR.contains(&name) {
        return agrees(&["year"]);
    }
    if OF_THE_VENUE.contains(&name) {
        return agrees(&["journal", "booktitle"]);
    }
    true
}

fn is_address(value: &str) -> bool {
    let value = value.trim_start_matches(['{', ' ']);
    ["\\url", "http://", "https://"].iter().any(|start| value.starts_with(start))
}

/// Whether `span`, a field's value as parsed, is all of it. Of a value joined
/// with `#` it can cover one part, and writing there would leave the rest
/// behind: a braced or quoted first part ends before the `#`, and a bare one
/// ends at a comma that may stand inside a later part's braces or quotes.
fn is_whole(body: &str, span: &Range<usize>) -> bool {
    let value = &body[span.clone()];
    let rest = body[span.end..].trim_start();
    (value.starts_with(['{', '"']) || closes_what_it_opens(value))
        && (rest.is_empty() || rest.starts_with(','))
}

fn closes_what_it_opens(value: &str) -> bool {
    let (mut depth, mut quoted) = (0_i32, false);
    for c in value.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '"' if depth == 0 => quoted = !quoted,
            _ => {}
        }
    }
    depth == 0 && !quoted
}

/// `entry` with the value of each of `chosen` replaced by the one found for it,
/// every other byte as it was; with nothing chosen, `entry` itself. `None` when
/// the entry has no such field, or the span parsed for it is not its whole value.
pub fn with_values(entry: &str, chosen: &[Conflict]) -> Option<String> {
    let (_, entry_body) = entry_parts(entry)?;
    let body = &entry[entry_body.clone()];
    let spans = project::bibliography_field_spans(body);
    let mut edits = Vec::new();
    for choice in chosen {
        // As the parser reads a repeated field: the last one wins.
        let field = spans
            .iter()
            .rfind(|field| body[field.name.clone()].eq_ignore_ascii_case(&choice.field))
            .filter(|field| is_whole(body, &field.value))?;
        let range = entry_body.start + field.value.start..entry_body.start + field.value.end;
        edits.push((range, format!("{{{}}}", choice.found)));
    }
    let mut next = entry.to_string();
    // From the end, so each range still names the text it was taken from.
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, value) in edits {
        next.replace_range(range, &value);
    }
    Some(next)
}

/// The fields in which `record` says something else than `entry` does. A name
/// in `stand_ins` (the site's, where the page names no author) disputes
/// nothing.
pub(super) fn conflicts(entry: &str, record: &str, stand_ins: &[&str]) -> Vec<&'static str> {
    let (Some(held), Some(found)) = (entry_fields(entry), entry_fields(record)) else {
        return Vec::new();
    };
    let disputed: &[&'static str] = match is_preprint_of(record, entry) {
        true => &["title", "author"],
        false => &["title", "author", "year", "journal", "booktitle", "doi"],
    };
    let differs = |name: &&str| {
        let (Some(held), Some(found)) = (stated(&held, name), stated(&found, name)) else {
            return false;
        };
        let posted = matches!(*name, "journal" | "booktitle")
            && crate::citation_audit::is_preprint_venue(found);
        !stand_ins.contains(name) && !posted && !same_value(name, held, found)
    };
    disputed.iter().copied().filter(differs).collect()
}

/// `record` is the arXiv preprint of the publication `entry` cites. It rightly
/// differs from it in where and when it appeared.
pub(super) fn is_preprint_of(record: &str, entry: &str) -> bool {
    // A page that names no venue would read as a preprint too.
    let posted =
        entry_fields(record).is_some_and(|it| project::bibliography_arxiv_id(&it).is_some());
    posted && publishes(record, entry)
}

/// The entry has the record's one organisation as an ordinary name, which
/// BibTeX prints as a person's (`Labs, World`).
fn gains_organisation_braces(held: &Fields, found: &Fields) -> bool {
    let (Some(held), Some(found)) = (stated(held, "author"), stated(found, "author")) else {
        return false;
    };
    let whole = |name: &str| name.starts_with('{') && closes_at_end(name);
    let (held, found) = (held.trim(), found.trim());
    let one = split_names(held).len() == 1 && split_names(found).len() == 1;
    one && whole(found)
        && !whole(held)
        && letters(&reorder_names(held, NameOrder::FirstLast)) == letters(found)
}

/// Whether two spellings of a field state the same thing.
pub(super) fn same_value(name: &str, held: &str, found: &str) -> bool {
    let read: fn(&str) -> Option<String> = match name {
        "author" => return same_people(held, found),
        "year" => first_year,
        "doi" => project::normalize_doi,
        _ => |_| None,
    };
    match (read(held), read(found)) {
        (None, None) => letters(held) == letters(found),
        (held, found) => held == found,
    }
}

fn first_year(value: &str) -> Option<String> {
    let digits = value.split(|c: char| !c.is_ascii_digit()).find(|run| run.len() >= 4)?;
    Some(digits[..4].to_string())
}

/// The letters and digits of any script a value shows, for comparing two
/// spellings: braces, accents, case and punctuation aside.
fn letters(value: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    crate::citation_audit::decode_accents(value)
        .nfkd()
        .filter(|c| c.is_alphanumeric() && !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The same people in the same order. A list cut short with "and others" is
/// compared as far as it goes.
fn same_people(held: &str, found: &str) -> bool {
    let (mut held, mut found) = (split_names(held), split_names(found));
    let cut = [&held, &found]
        .into_iter()
        .filter(|names| names.last() == Some(&"others"))
        .map(|names| names.len() - 1)
        .min();
    if let Some(length) = cut {
        held.truncate(length);
        found.truncate(length);
    }
    held.len() == found.len() && held.iter().zip(&found).all(|(a, b)| same_person(a, b))
}

fn same_person(a: &str, b: &str) -> bool {
    if letters(a) == letters(b) {
        return true;
    }
    let ((last_a, given_a), (last_b, given_b)) = (person(a), person(b));
    if format!("{}{last_a}", given_a.concat()) == format!("{}{last_b}", given_b.concat()) {
        return true;
    }
    // "J. Smith" is how some files write John Smith.
    let initial = |name: &str| name.chars().next();
    last_a == last_b
        && given_a.first().zip(given_b.first()).is_some_and(|(a, b)| {
            initial(a) == initial(b) && (a.chars().count() == 1 || b.chars().count() == 1)
        })
}

/// A person's last and given names, however the name is written.
fn person(name: &str) -> (String, Vec<String>) {
    if name.starts_with('{') && closes_at_end(name) {
        return (letters(name), Vec::new());
    }
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace().map(letters).filter(|word| !word.is_empty()).collect()
    };
    if let Some((last, given)) = name.split_once(',') {
        return (letters(last), words(given));
    }
    let mut given = words(name);
    (given.pop().unwrap_or_default(), given)
}

#[cfg(test)]
mod tests;
