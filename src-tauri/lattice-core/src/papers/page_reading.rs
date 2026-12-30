//! A page or PDF read for its citation: by bibcite, which looks through the
//! document, arXiv, the site's feed and its other pages, and by Lattice, which
//! reads the document's own BibTeX, and pages only a browser renders. Neither
//! reads everything, so the two readings are joined field by field, and each
//! value keeps where it was read.

use super::citation_report::{Checked, FieldSource, Sources};
use super::entry_fill::{fill, stated, FACTS};
use super::upgrade::entry_fields;
use crate::commands;
use crate::web_metadata::bib_url;
use serde::Deserialize;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// The longest a page that has to be looked up elsewhere may take.
const READ_LIMIT: Duration = Duration::from_secs(60);

/// A record and where its values were read.
#[derive(Clone, Default)]
pub(super) struct Reading {
    pub(super) bibtex: String,
    pub(super) sources: Sources,
}

/// What bibcite read at an address.
#[derive(Default)]
pub(super) struct Bibcite {
    pub(super) fields: Sources,
}

/// What Lattice read itself.
pub(super) struct Own {
    pub(super) bibtex: String,
    pub(super) place: Place,
}

pub(super) enum Place {
    /// The document's own BibTeX: its authors' word, kept field for field.
    Bibtex,
    /// The page's metadata and header. `author_stands_in` when it names no
    /// author and the site's name is given instead.
    Metadata { author_stands_in: bool },
    /// A PDF's properties and first page.
    Pdf,
}

impl Reading {
    /// A record supplied whole: `from` and `source` say by whom (see
    /// [`FieldSource`]), `url` at which address.
    pub(super) fn supplied(bibtex: String, from: &str, source: &str, url: &str) -> Self {
        let fields = entry_fields(&bibtex).unwrap_or_default();
        let sources = FACTS
            .iter()
            .filter_map(|name| {
                Some((name.to_string(), read(stated(&fields, name)?, from, source, url)))
            })
            .collect();
        Self { bibtex, sources }
    }
}

impl Bibcite {
    /// Read `url`, from `copy` when its PDF is already downloaded: a site that
    /// serves Lattice may refuse bibcite. A document bibcite cannot read, or a
    /// bibcite that cannot run, leaves Lattice's own reading to stand alone, and the fields say which
    /// it was: not read is not the same as not stated.
    pub(super) fn read(url: &str, copy: Option<&Path>, cancel: &AtomicBool) -> Self {
        let build = || {
            let mut command = commands::BIBCITE.command()?;
            command.args(["get", "--json", url]);
            // bibcite refuses a copy for an address it reads as a DOI or arXiv
            // id and prints no report, which reads as that record would: nothing.
            if let Some(copy) = copy {
                command.arg("--pdf").arg(copy);
            }
            Ok(command)
        };
        match commands::bibcite_output_routed(&build, READ_LIMIT, cancel) {
            Ok(output) => Self::parse(&output.stdout),
            Err(error) => {
                log::debug!(target: "lattice::literature", "bibcite could not read a page: {error}");
                Self::unread(&error)
            }
        }
    }

    /// The report of `bibcite get --json`. Only a page or PDF has evidence.
    pub(super) fn parse(stdout: &[u8]) -> Self {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Report {
            action: String,
            reason: Option<String>,
            evidence: Option<Evidence>,
        }
        #[derive(Deserialize)]
        struct Evidence {
            #[serde(default)]
            source: String,
            #[serde(default)]
            fields: Sources,
        }
        let report: Report = serde_json::from_slice(stdout).unwrap_or_default();
        match (report.evidence, report.reason) {
            (Some(evidence), _) if evidence.source == "webpage" => Self { fields: evidence.fields },
            (_, Some(reason)) if report.action == "failed" => {
                // After the dash, bibcite names flags of its own command line.
                Self::unread(reason.split(" \u{2014} ").next().unwrap_or_default())
            }
            _ => Self::default(),
        }
    }

    fn unread(why: &str) -> Self {
        let checked = Checked {
            place: "bibcite's reading of the document".into(),
            result: why.into(),
            ..Default::default()
        };
        let source = FieldSource { checked: vec![checked], ..Default::default() };
        Self { fields: FACTS.map(|name| (name.to_string(), source.clone())).into() }
    }

    /// Where the fields without a value were looked for, and the hints found.
    pub(super) fn without_values(mut self) -> Self {
        self.fields.retain(|_, field| field.value.is_none());
        self
    }

    fn found(&self, name: &str) -> Option<&FieldSource> {
        self.fields.get(name).filter(|field| field.value.as_deref().is_some_and(|v| !v.is_empty()))
    }

    /// Whether the document itself states `name`.
    fn stated(&self, name: &str) -> bool {
        self.found(name).is_some_and(|field| field.from == "original" && !field.stand_in)
    }

    /// The document states title, author and year. What a browser would
    /// render can then add nothing.
    pub(super) fn is_whole(&self) -> bool {
        FACTS.iter().all(|name| self.stated(name))
    }

    /// The document states its title and an author or a year. A title alone
    /// may be the name of a site whose pages only a browser renders.
    pub(super) fn is_a_document(&self) -> bool {
        self.stated("title") && (self.stated("author") || self.stated("year"))
    }

    pub(super) fn title(&self) -> &str {
        self.found("title").and_then(|field| field.value.as_deref()).unwrap_or_default()
    }
}

/// One record out of Lattice's reading and bibcite's, for the document at
/// `url`. `None` when neither has a title.
pub(super) fn join(own: Option<&Own>, bibcite: &Bibcite, url: &str) -> Option<Reading> {
    if let Some(Own { bibtex, place: Place::Bibtex }) = own {
        let own = Reading::supplied(bibtex.clone(), "original", "the document's own BibTeX", url);
        // bibcite's values only fill what the authors' record leaves out.
        let completed = fill(bibtex, &render(&bibcite.fields, url), false);
        let mut sources = bibcite.fields.clone();
        sources.extend(own.sources);
        return Some(Reading { bibtex: completed.unwrap_or(own.bibtex), sources });
    }
    let ours = own.and_then(|own| entry_fields(&own.bibtex)).unwrap_or_default();
    let mut sources = bibcite.fields.clone();
    for name in FACTS {
        let Some(value) = stated(&ours, name) else { continue };
        let (source, stand_in) = match own.map(|own| &own.place) {
            Some(Place::Metadata { author_stands_in }) => {
                match *author_stands_in && name == "author" {
                    true => ("site name", true),
                    false => ("page metadata and header", false),
                }
            }
            _ => ("PDF properties and first page", false),
        };
        // What the document says of itself beats what another page says of it
        // and what was worked out; the site's name beats only silence.
        let kept = match stand_in {
            true => bibcite.found(name).is_some(),
            false => bibcite.stated(name),
        };
        if !kept {
            let field = read(value, "original", source, url);
            sources.insert(name.into(), FieldSource { stand_in, ..field });
        }
    }
    sources.get("title")?.value.as_ref()?;
    let bibtex = render(&sources, url);
    Some(Reading { bibtex, sources })
}

fn read(value: &str, from: &str, source: &str, url: &str) -> FieldSource {
    let (value, from, source, url) = (Some(value.into()), from.into(), source.into(), url.into());
    FieldSource { value, from, source, url, ..Default::default() }
}

/// The values read, as an entry for the document at `url`.
fn render(sources: &Sources, url: &str) -> String {
    let value = |name: &str| sources.get(name)?.value.as_deref().filter(|value| !value.is_empty());
    let url = bib_url(url);
    let fields = [
        ("title", value("title")),
        ("author", value("author")),
        ("year", value("year")),
        ("eprint", value("eprint")),
        ("archiveprefix", value("eprint").map(|_| "arXiv")),
        ("doi", value("doi")),
        ("url", Some(url.as_str())),
    ];
    let fields: Vec<String> = fields
        .iter()
        .filter_map(|(name, value)| Some(format!("  {name} = {{{}}}", (*value)?)))
        .collect();
    format!("@misc{{page,\n{}\n}}\n", fields.join(",\n"))
}

#[cfg(test)]
mod tests;
