//! The arXiv id and URL a cited work's text can be downloaded from, kept in
//! `.research/paper-sources.json` when Lattice adds or rewrites its entry: the
//! citation format drops both from published entries, and a paper added
//! without its text has no bundle to remember them either.

use super::citation::paper_titles_match;
use crate::models::CitationInfo;
use crate::project;
use crate::util::err;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

const LEDGER: &str = ".research/paper-sources.json";
const VERSION: u32 = 1;

/// Parallel imports would otherwise read the same ledger and drop each
/// other's records.
static WRITES: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    version: u32,
    /// By lowercased citation key.
    sources: BTreeMap<String, Source>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Source {
    /// The entry's title: a key later given to another work must not download
    /// this one.
    pub(super) title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) arxiv_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) url: Option<String>,
}

/// Record each `(key, source)` that names somewhere to download from. Best
/// effort: the citation is written either way.
pub(super) fn remember(root: &Path, records: Vec<(String, Source)>) {
    let _serial = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut ledger = read(root);
    let mut changed = false;
    for (key, source) in records {
        let key = key.to_lowercase();
        if (source.arxiv_id.is_some() || source.url.is_some())
            && ledger.sources.get(&key) != Some(&source)
        {
            ledger.sources.insert(key, source);
            changed = true;
        }
    }
    if changed {
        if let Err(error) = write(root, ledger) {
            log::warn!("Could not record where a paper can be downloaded from: {error}");
        }
    }
}

/// Call before writing a rewrite of the entries `keys` from `before` into
/// `after`, so what either names outlives the citation format.
pub(crate) fn remember_rewrite(root: &Path, before: &str, after: &str, keys: &[&str]) {
    let old = project::parse_bibliography(before);
    let records = project::parse_bibliography(after)
        .into_iter()
        .filter(|entry| keys.contains(&entry.key.as_str()))
        .map(|entry| {
            let old = old.iter().find(|old| old.key == entry.key);
            let source = Source {
                title: entry.written_title().to_string(),
                arxiv_id: entry.arxiv_id.or_else(|| old?.arxiv_id.clone()),
                url: entry.url.or_else(|| old?.url.clone()),
            };
            (entry.key, source)
        })
        .collect();
    remember(root, records);
}

/// Give each entry back the arXiv id or URL it no longer names.
pub(super) fn restore(root: &Path, citations: &mut [CitationInfo]) {
    let ledger = read(root);
    for citation in citations {
        let Some(source) = ledger.sources.get(&citation.key.to_lowercase()) else { continue };
        if paper_titles_match(&source.title, citation.written_title()) {
            citation.arxiv_id = citation.arxiv_id.take().or_else(|| source.arxiv_id.clone());
            citation.url = citation.url.take().or_else(|| source.url.clone());
        }
    }
}

/// A missing or damaged ledger is an empty one: it must never fail the library.
fn read(root: &Path) -> Ledger {
    fs::read(root.join(LEDGER))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(root: &Path, ledger: Ledger) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(&Ledger { version: VERSION, ..ledger }).map_err(err)?;
    crate::project_fs::ProjectDir::open(root)?.atomic_write(LEDGER, format!("{raw}\n").as_bytes())
}
