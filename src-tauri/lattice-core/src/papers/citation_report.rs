//! What citing a page or PDF found out, for whoever asked.
//!
//! The reader may be an Agent that cannot search the web well, so the answer
//! carries the whole next step, as bibcite's own report does: where each value
//! was read, which of title, author and year no source gave and where was
//! looked, and which values differ from the entry already in the bibliography.

use super::entry_fill::{conflicts, same_value, stated, FACTS};
use super::upgrade::entry_fields;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Where a field's value was read; without a value, where it was looked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all(serialize = "camelCase"))]
pub struct FieldSource {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// `original` (the document says it), `elsewhere` (another public page
    /// says it of the document), `inferred` (worked out from public dates) or
    /// `given` (whoever cited it supplied it).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// The place in words, such as "date beside the title".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// The words the value was read from.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub quote: String,
    /// The site's name where the document names no author: better than an
    /// empty field, and no statement about who wrote it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stand_in: bool,
    /// Hints to follow, never written into the entry.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub clues: Vec<String>,
    /// The places that had no value.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<Checked>,
}

/// A place looked at for a field, and what came of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checked {
    pub place: String,
    pub result: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
}

/// A field the entry keeps and the document states differently.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub field: String,
    pub in_file: String,
    pub found: String,
}

/// Sources by field name.
pub(super) type Sources = BTreeMap<String, FieldSource>;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CitationReport {
    /// Which of title, author and year the entry lacks: no source gave it.
    pub missing: Vec<String>,
    pub conflicts: Vec<Conflict>,
    /// What citing the document again added to its entry.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filled: Vec<String>,
    /// Values the entry has in another spelling now: an organisation's name
    /// with the braces that keep it whole.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: Sources,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_step: Option<String>,
}

impl CitationReport {
    /// What `entry` lacks of title, author and year, and what `record`, a
    /// page looked up, states differently. `evidence` is the lookup's own,
    /// which says where it gave the site's name for an author.
    pub fn of_entry(entry: &str, record: &str, evidence: Option<&Value>) -> Option<Self> {
        let sources: Sources = evidence
            .and_then(|it| serde_json::from_value(it.get("fields")?.clone()).ok())
            .unwrap_or_default();
        Self::new(Some(entry), entry, record, &sources)
    }

    /// The report on `entry`, the bibliography's text for the document after
    /// `record` was merged into it. `before` is that entry's text until then,
    /// if it was there; `sources` say where the record's values were read.
    /// `None` when the entry cannot be read.
    pub(super) fn new(
        before: Option<&str>, entry: &str, record: &str, sources: &Sources,
    ) -> Option<Self> {
        let (now, found) = (entry_fields(entry)?, entry_fields(record)?);
        let was = before.and_then(entry_fields).unwrap_or_default();
        let missing: Vec<String> = FACTS
            .iter()
            // A biblatex date says the year, and an editor stands for the
            // author of an edited book.
            .filter(|name| {
                let other = match **name {
                    "author" => Some("editor"),
                    "year" => Some("date"),
                    _ => None,
                };
                stated(&now, name).is_none()
                    && other.is_none_or(|other| stated(&now, other).is_none())
            })
            .map(|name| name.to_string())
            .collect();
        let stand_ins: Vec<&str> =
            sources.iter().filter(|(_, it)| it.stand_in).map(|(name, _)| name.as_str()).collect();
        let conflicts: Vec<Conflict> = conflicts(entry, record, &stand_ins)
            .into_iter()
            .map(|name| Conflict {
                field: name.into(),
                in_file: now[name].clone(),
                found: found[name].clone(),
            })
            .collect();
        let changed = |blank_before: bool| -> Vec<String> {
            now.iter()
                .filter(|(name, value)| {
                    before.is_some()
                        && was.get(*name) != Some(value)
                        && stated(&was, name).is_none() == blank_before
                })
                .map(|(name, _)| name.clone())
                .collect()
        };
        let mut fields = sources.clone();
        for name in FACTS {
            let held = stated(&now, name);
            let source = fields.get(name).and_then(|source| source.value.as_deref());
            let told = held.zip(source).is_some_and(|(held, value)| same_value(name, held, value))
                || conflicts.iter().any(|conflict| conflict.field == name);
            if told || held.is_none() {
                continue;
            }
            // The entry's own value, on which the document is silent.
            fields.remove(name);
            if stated(&was, name).is_none() {
                // Preparing the record looks its work up in the indexes.
                let source = FieldSource {
                    value: held.map(str::to_string),
                    from: "elsewhere".into(),
                    source: "publication record of the same work".into(),
                    ..Default::default()
                };
                fields.insert(name.into(), source);
            }
        }
        let next_step = next_step(&missing, &conflicts);
        let (filled, replaced) = (changed(true), changed(false));
        Some(Self { missing, conflicts, filled, replaced, fields, next_step })
    }
}

fn next_step(missing: &[String], conflicts: &[Conflict]) -> Option<String> {
    let mut steps = Vec::new();
    if !conflicts.is_empty() {
        let names: Vec<&str> = conflicts.iter().map(|conflict| conflict.field.as_str()).collect();
        steps.push(format!(
            "The entry keeps its own {}, which the source states differently: give the writer both \
             values under `conflicts` and let them choose.",
            names.join(" and ")
        ));
    }
    if !missing.is_empty() {
        let names = missing.join(" and ");
        steps.push(format!(
            "No source gave the {names}, so the entry leaves it out: do not guess. `fields` lists \
             the places checked, and why one could not be read. If you find it stated, in the \
             document or elsewhere, cite again with BibTeX that has this title, this url and the \
             {names}; otherwise tell the writer it is missing."
        ));
    }
    (!steps.is_empty()).then(|| steps.join(" "))
}

#[cfg(test)]
mod tests;
