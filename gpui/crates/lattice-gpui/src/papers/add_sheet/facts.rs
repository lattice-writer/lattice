//! What a link or PDF row says of its entry: the title, author or year it
//! lacks, and where the page states another value than the entry already
//! cited. The writer picks a side per field; nothing is written until they
//! press Update, and then only what they picked from the page.

use std::{collections::BTreeSet, path::Path};

use gpui::{AppContext as _, Context, SharedString};
use lattice_core::{
    citation_audit,
    models::ResolvedCitation,
    papers::{CitationReport, Conflict, LocalPdfProbe, with_values},
};
use lattice_editor::write::{disk, same_file};
use lattice_i18n::{t, tc};
use serde_json::Value;

use super::AddPapers;
use crate::{
    leave::permit_or_say,
    papers::{
        PapersEvent,
        batch::ItemState,
        model::{self, ReferenceKind},
    },
};

/// Whether a row lists what its entry lacks: a link, a PDF, or a Zotero
/// paper, which comes through the same rows. arXiv and DOI records stay as
/// they were.
pub(in crate::papers) fn in_scope(kind: ReferenceKind, id: &str) -> bool {
    matches!(kind, ReferenceKind::Url | ReferenceKind::Pdf) || id.starts_with("zotero:")
}

/// The record a page's lookup answered, and what the lookup says of where it
/// read each value.
pub(in crate::papers) type Page = (String, Option<Value>);

/// What a record not yet added would lack.
pub(in crate::papers) fn missing_of(record: &str) -> Vec<String> {
    CitationReport::of_entry(record, record, None)
        .map(|report| report.missing)
        .unwrap_or_default()
}

pub(super) fn missing_of_lookup(resolved: &ResolvedCitation) -> Vec<String> {
    missing_of(&resolved.bibtex)
}

pub(super) fn missing_of_pdf(probe: &LocalPdfProbe) -> Vec<String> {
    if !probe.bibtex.trim().is_empty() {
        return missing_of(&probe.bibtex);
    }
    [
        ("title", &probe.title),
        ("author", &probe.authors),
        ("year", &probe.year),
    ]
    .into_iter()
    .filter(|(_, value)| value.trim().is_empty())
    .map(|(name, _)| name.to_string())
    .collect()
}

/// The page's side of what an import reported, as a record to compare with;
/// the import has left the site's stand-in names out of it already.
pub(in crate::papers) fn page_of_report(report: &CitationReport) -> Option<Page> {
    let fields: Vec<String> = report
        .conflicts
        .iter()
        .map(|conflict| format!("  {} = {{{}}}", conflict.field, conflict.found))
        .collect();
    (!fields.is_empty()).then(|| (format!("@misc{{page,\n{}\n}}\n", fields.join(",\n")), None))
}

/// The differences an import's notice names: the title, author and year.
pub(in crate::papers) fn noticed(report: &CitationReport) -> Vec<&str> {
    report
        .conflicts
        .iter()
        .map(|conflict| conflict.field.as_str())
        .filter(|field| matches!(*field, "title" | "author" | "year"))
        .collect()
}

/// One row's entry as the bibliography holds it, and the writer's picks.
pub(super) struct Compared {
    pub key: String,
    path: String,
    /// What its page said, to compare the entry with again.
    page: Option<Page>,
    /// The entry as first read, which every write is made from, so that
    /// picking Yours again gives its bytes back.
    original: String,
    current: String,
    pub missing: Vec<String>,
    pub conflicts: Vec<Conflict>,
    /// The differing fields whose value only Edit entry can change.
    unwritable: BTreeSet<String>,
    /// The fields whose page value is picked, and those written so far.
    draft: BTreeSet<String>,
    applied: BTreeSet<String>,
    pub open: bool,
    pub busy: bool,
    pub error: Option<SharedString>,
}

impl Compared {
    pub fn new(key: String, path: String, entry: String, page: Option<Page>) -> Self {
        let conflicts = page
            .as_ref()
            .and_then(|(record, evidence)| {
                CitationReport::of_entry(&entry, record, evidence.as_ref())
            })
            .map(|report| report.conflicts)
            .unwrap_or_default();
        let unwritable = conflicts
            .iter()
            .filter(|conflict| with_values(&entry, std::slice::from_ref(conflict)).is_none())
            .map(|conflict| conflict.field.clone())
            .collect();
        Self {
            key,
            path,
            page,
            unwritable,
            missing: missing_of(&entry),
            open: !conflicts.is_empty(),
            conflicts,
            original: entry.clone(),
            current: entry,
            draft: BTreeSet::new(),
            applied: BTreeSet::new(),
            busy: false,
            error: None,
        }
    }

    pub fn writable(&self, field: &str) -> bool {
        !self.unwritable.contains(field)
    }

    pub fn picks_page(&self, field: &str) -> bool {
        self.draft.contains(field)
    }

    /// Picks hold still while they are being written.
    pub fn pick(&mut self, field: &str, page: bool) {
        if self.busy || !self.writable(field) {
        } else if page {
            self.draft.insert(field.to_string());
        } else {
            self.draft.remove(field);
        }
    }

    /// The fields Update would change, in the order the row lists them.
    pub fn changing(&self) -> Vec<&str> {
        self.fields(|field| self.draft.contains(field) != self.applied.contains(field))
    }

    /// The fields written from the page.
    pub fn updated(&self) -> Vec<&str> {
        self.fields(|field| self.applied.contains(field))
    }

    /// Whether the entry still says something else than the page.
    pub fn differs(&self) -> bool {
        !self
            .fields(|field| !self.applied.contains(field))
            .is_empty()
    }

    fn fields(&self, keep: impl Fn(&str) -> bool) -> Vec<&str> {
        self.conflicts
            .iter()
            .map(|conflict| conflict.field.as_str())
            .filter(|field| keep(field))
            .collect()
    }

    /// The entry with the picks made.
    fn target(&self) -> Option<String> {
        let picked: Vec<Conflict> = self
            .conflicts
            .iter()
            .filter(|conflict| self.draft.contains(&conflict.field))
            .cloned()
            .collect();
        with_values(&self.original, &picked)
    }

    fn written(&mut self, entry: String) {
        self.missing = missing_of(&entry);
        self.current = entry;
        self.applied = self.draft.clone();
        self.open = false;
    }

    /// Keep mine: close without writing, the picks back to what the file has.
    pub fn keep(&mut self) {
        if self.busy {
            return;
        }
        self.draft = self.applied.clone();
        self.open = false;
        self.error = None;
    }
}

/// "title, author and year", of the fields named.
fn listed(fields: &[&str]) -> String {
    let names: Vec<&str> = fields
        .iter()
        .map(|field| match *field {
            "title" => t!("title"),
            "author" => t!("author"),
            "year" => t!("year"),
            "journal" => t!("journal"),
            "booktitle" => t!("conference"),
            _ => "DOI",
        })
        .collect();
    match names.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => tc!(
            "entry fields",
            "{first} and {second}",
            first = rest.join(t!(", ")),
            second = last
        ),
        None => String::new(),
    }
}

fn capitalized(text: String) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}

pub(super) fn missing_words(missing: &[String]) -> String {
    let fields: Vec<&str> = missing.iter().map(String::as_str).collect();
    t!("Missing {fields}", fields = listed(&fields))
}

pub(super) fn differs_words(fields: &[&str]) -> String {
    let named = capitalized(listed(fields));
    if fields.len() == 1 {
        t!("{fields} differs from the page", fields = named)
    } else {
        t!("{fields} differ from the page", fields = named)
    }
}

/// The sentence a notice ends with about an entry that differs from its page.
pub(in crate::papers) fn its_differs_words(fields: &[&str]) -> String {
    let named = listed(fields);
    if fields.len() == 1 {
        t!("Its {fields} differs from the page.", fields = named)
    } else {
        t!("Its {fields} differ from the page.", fields = named)
    }
}

pub(super) fn updated_words(fields: &[&str]) -> String {
    t!("{fields} updated", fields = capitalized(listed(fields)))
}

pub(super) fn update_words(fields: &[&str]) -> String {
    if fields.is_empty() {
        t!("Update").to_string()
    } else {
        t!("Update {fields}", fields = listed(fields))
    }
}

/// The foot's counts of rows that differ from the page and that lack something.
pub(super) fn counts(differing: usize, missing: usize) -> [String; 2] {
    [
        match differing {
            0 => String::new(),
            1 => t!("1 already in Papers differs from the page").to_string(),
            count => t!("{0} already in Papers differ from the page", count),
        },
        match missing {
            0 => String::new(),
            1 => t!("1 is missing details").to_string(),
            count => t!("{0} are missing details", count),
        },
    ]
}

impl AddPapers {
    /// Read the entry of every row that has one and is not read yet, or that
    /// was read before its page answered.
    pub(super) fn read_entries(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.papers.read(cx).root.clone() else {
            return;
        };
        let mut wanted: Vec<(String, String, Option<Page>)> = Vec::new();
        let batch = &self.papers.read(cx).batch.items;
        for item in batch {
            if item.state == ItemState::Added
                && in_scope(item.kind, &item.id)
                && let Some(key) = &item.citation_key
            {
                let page = item.report.as_ref().and_then(page_of_report);
                wanted.push((item.id.clone(), key.clone(), page));
            }
        }
        let batched: BTreeSet<String> = batch.iter().map(|item| item.id.clone()).collect();
        for row in self.rows(cx) {
            let id = row.reference.id.clone();
            if batched.contains(&id) || !in_scope(row.reference.kind, &id) {
                continue;
            }
            if row.state == super::RowState::Duplicate
                && let Some(key) = row.existing_key
            {
                let page = self.page_of_lookup(&id, row.reference.kind);
                wanted.push((id, key, page));
            }
        }
        for (id, key, page) in wanted {
            let read = self
                .compared
                .get(&id)
                .is_some_and(|entry| entry.key == key && (entry.page.is_some() || page.is_none()));
            if read || self._reading.contains_key(&id) {
                continue;
            }
            let (root, wanted_key) = (root.clone(), key.clone());
            let job = cx.background_spawn(async move {
                let (path, entry) = citation_audit::primary_entry(&root, &wanted_key)
                    .ok()
                    .flatten()?;
                Some(Compared::new(wanted_key, path, entry, page))
            });
            let row = id.clone();
            let task = cx.spawn(async move |this, cx| {
                let found = job.await;
                this.update(cx, |this, cx| {
                    this._reading.remove(&row);
                    if let Some(found) = found {
                        this.compared.insert(row, found);
                        // The page may have answered while the file was read.
                        this.read_entries(cx);
                        cx.notify();
                    }
                })
                .ok();
            });
            self._reading.insert(id, task);
        }
    }

    pub(super) fn pick(&mut self, id: &str, field: &str, page: bool, cx: &mut Context<Self>) {
        if let Some(entry) = self.compared.get_mut(id) {
            entry.pick(field, page);
            entry.error = None;
            cx.notify();
        }
    }

    pub(super) fn set_comparing(&mut self, id: &str, open: bool, cx: &mut Context<Self>) {
        if let Some(entry) = self.compared.get_mut(id) {
            if open {
                entry.open = true;
            } else {
                entry.keep();
            }
            cx.notify();
        }
    }

    /// Update: write the picked values into the entry, unless the file no
    /// longer holds it as it was compared.
    pub(super) fn update_entry(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(root) = self.papers.read(cx).root.clone() else {
            return;
        };
        let Some(entry) = self.compared.get(id) else {
            return;
        };
        if entry.busy || entry.changing().is_empty() || self.papers.read(cx).batch.adding() {
            return;
        }
        let Some(after) = entry.target() else {
            return;
        };
        let (path, key, before) = (entry.path.clone(), entry.key.clone(), entry.current.clone());
        let (entry_after, page) = (after.clone(), entry.page.clone());
        let written = root.join(&path);
        let touches = move |file: &Path| same_file(&written, file);
        let Some(permit) = permit_or_say(&root, touches, cx) else {
            return;
        };
        if let Some(entry) = self.compared.get_mut(id) {
            entry.busy = true;
            entry.error = None;
        }
        let job = cx.background_spawn(async move {
            disk::choose_citation_values(&permit, &root, &path, &key, &before, &after).map_err(
                |error| {
                    let held = citation_audit::primary_entry(&root, &key).ok().flatten();
                    let changed = held.as_ref().is_none_or(|(_, entry)| *entry != before);
                    // Compared again with the entry as it reads now.
                    let read = held
                        .filter(|_| changed)
                        .map(|(path, entry)| Compared::new(key.clone(), path, entry, page));
                    (changed, read, error)
                },
            )
        });
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let outcome = job.await;
            this.update(cx, |this, cx| {
                let Some(entry) = this.compared.get_mut(&id) else {
                    return;
                };
                entry.busy = false;
                match outcome {
                    Ok(()) => {
                        entry.written(entry_after);
                        this.papers.update(cx, |papers, cx| {
                            cx.emit(PapersEvent::Rewritten);
                            papers.reload(cx);
                        });
                    }
                    Err((true, read, _)) => {
                        if let Some(read) = read {
                            *entry = read;
                        }
                        entry.error = Some(
                            t!("The entry changed since it was compared, so nothing was written.")
                                .into(),
                        );
                    }
                    Err((false, _, error)) => entry.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// A write is under way, which holds the sheet open until it lands.
    pub(crate) fn is_writing(&self) -> bool {
        self.compared.values().any(|entry| entry.busy)
    }

    /// Edit bibliography entry, on the paper `key` names.
    pub(super) fn edit_entry(&mut self, key: &str, cx: &mut Context<Self>) {
        let paper = self
            .library(cx)
            .iter()
            .find(|paper| paper.citation_key.as_deref() == Some(key))
            .cloned();
        if let Some(paper) = paper {
            cx.emit(super::AddPapersEvent::EditEntry(Box::new(paper)));
        }
    }

    /// The site a link row's values come from, as its column is headed.
    pub(super) fn site_of(input: &str) -> String {
        model::site_name(input).unwrap_or_else(|| t!("Page").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "@misc{held,\n  title = {Building effective agents},\n  author = {Schluntz, Erik and Zhang, Barry},\n  year = {2025},\n}";
    const PAGE: &str = "@misc{page,\n  title = {Building effective agents},\n  author = {{Anthropic}},\n  year = {2024},\n}";

    fn compared(evidence: Option<Value>) -> Compared {
        let page = (PAGE.to_string(), evidence);
        Compared::new(
            "held".into(),
            "references.bib".into(),
            ENTRY.into(),
            Some(page),
        )
    }

    #[test]
    fn update_names_the_picked_fields_and_yours_again_gives_the_entry_back() {
        let mut entry = compared(None);
        assert!(entry.open && entry.changing().is_empty());
        assert_eq!(update_words(&entry.changing()), "Update");
        assert_eq!(
            differs_words(&["author", "year"]),
            "Author and year differ from the page"
        );
        entry.pick("year", true);
        assert_eq!(update_words(&entry.changing()), "Update year");
        let after = entry.target().unwrap();
        assert_eq!(after, ENTRY.replace("2025", "2024"));
        entry.written(after);
        assert_eq!(updated_words(&entry.updated()), "Year updated");
        assert!(entry.differs() && !entry.open);
        entry.pick("year", false);
        assert_eq!(entry.changing(), ["year"]);
        assert_eq!(entry.target().unwrap(), ENTRY);
    }

    #[test]
    fn keep_mine_forgets_the_picks_and_a_site_s_name_is_no_difference() {
        let mut entry = compared(None);
        entry.pick("author", true);
        entry.keep();
        assert!(!entry.open && entry.changing().is_empty());

        let stand_in = serde_json::json!({"fields": {"author": {"stand_in": true}}});
        assert_eq!(compared(Some(stand_in)).fields(|_| true), ["year"]);
    }

    #[test]
    fn a_row_lists_what_its_entry_lacks() {
        let entry = "@misc{a, title = {The Bitter Lesson}, author = {}}";
        let read = Compared::new("a".into(), "references.bib".into(), entry.into(), None);
        assert_eq!(missing_words(&read.missing), "Missing author and year");
        assert_eq!(
            counts(1, 2),
            [
                "1 already in Papers differs from the page".to_string(),
                "2 are missing details".to_string()
            ]
        );
    }

    #[test]
    fn links_pdfs_and_zotero_rows_list_them_and_records_do_not() {
        assert!(in_scope(ReferenceKind::Url, "url:x"));
        assert!(in_scope(ReferenceKind::Pdf, "pdf:x"));
        assert!(in_scope(ReferenceKind::Bibtex, "zotero:x"));
        assert!(!in_scope(ReferenceKind::Arxiv, "arxiv:x"));
        assert!(!in_scope(ReferenceKind::Doi, "doi:x"));
        assert!(!in_scope(ReferenceKind::Bibtex, "bibtex:x"));
    }
}
