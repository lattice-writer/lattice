//! Citations a source supplies itself: the BibTeX block on a project page or
//! blog, a PDF's official landing page, alphaXiv's suggested citation, or —
//! failing those — the page's own metadata. Supplied records keep the
//! publisher's field values and bypass bibcite's resolution.

use super::bibliography::{run_bibcite_input, MergedText, ScratchBibliography};
use super::bundle::{web_reference_id, PaperMetadata};
use super::citation::{
    normalized_paper_title, paper_titles_match, supplied_citation_key, unused_key,
};
use super::entry_fill::{fill, is_preprint_of};
use super::ids::same_arxiv_work;
use super::is_web_url;
use super::page_reading::{join, Bibcite, Own, Place, Reading};
use super::pdf_byline::Byline;
use super::web_bundle::Had;
use super::web_fetch::{fetch_web_html, Download, DownloadError};
use crate::citation_audit::entry_fields;
use crate::citation_format::{reorder_names, NameOrder};
use crate::firecrawl::ScrapedPage;
use crate::models::CitationInfo;
use crate::project;
use crate::title_math::bib_title;
use crate::util::collapse_whitespace;
use crate::web_metadata::{self, bib_text, bib_url, stated_doi};
use regex::Regex;
use scraper::{Html, Selector};
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub(super) struct WebCitation {
    pub(super) reading: Reading,
    /// What resolving already got of the page, for its bundle.
    pub(super) had: Had,
}

pub(super) enum PageCitation {
    Read(WebCitation),
    /// The page is a publication's: its DOI has the published record.
    Doi(Option<String>),
}

pub(super) fn resolve_web_citation(url: &str, cancel: &AtomicBool) -> Result<PageCitation, String> {
    if let Some(id) = crate::alphaxiv::paper_id_from_url(url) {
        let paper = crate::alphaxiv::resolve_paper(&id)?
            .ok_or_else(|| "The alphaXiv paper was not found.".to_string())?;
        return Ok(PageCitation::Read(WebCitation::alphaxiv(alphaxiv_bibtex(&paper)?)));
    }
    let bibcite = || Bibcite::read(url, None, cancel);
    resolve_web_citation_with(url, fetch_web_html(url), bibcite, crate::firecrawl::scrape)
}

impl WebCitation {
    pub(super) fn alphaxiv(bibtex: String) -> Self {
        let url = entry_fields(&bibtex).remove("url").unwrap_or_default();
        let source = "alphaXiv's suggested citation";
        Self { reading: Reading::supplied(bibtex, "elsewhere", source, &url), had: Had::default() }
    }
}

/// The page's own HTML and bibcite's reading of it are tried first; only a
/// page neither could read for certain spends a scrape.
fn resolve_web_citation_with(
    url: &str, download: Result<Download, DownloadError>, bibcite: impl FnOnce() -> Bibcite,
    render: impl FnOnce(&str) -> Result<ScrapedPage, String>,
) -> Result<PageCitation, String> {
    let html = download.as_ref().map(|page| &page.html).map_err(|error| error.message.clone());
    let own = html.as_ref().ok().and_then(|html| own_reading(html, url));
    if let Some(doi) =
        html.as_ref().ok().filter(|_| own.is_none()).and_then(|html| stated_doi(html))
    {
        return Ok(PageCitation::Doi(project::normalize_doi(&doi)));
    }
    let bibcite = bibcite();
    let read = |own: Option<&Own>, bibcite: &Bibcite, had| -> Result<PageCitation, String> {
        let reading = join(own, bibcite, url).ok_or("The page has no title.")?;
        Ok(PageCitation::Read(WebCitation { reading, had }))
    };
    if own.is_some() || bibcite.is_whole() {
        let had = Had { download: Some(download), rendered: None };
        return read(own.as_ref(), &bibcite, had);
    }
    let mut page = match render(url) {
        Ok(page) => page,
        Err(_) if bibcite.is_a_document() => {
            return read(None, &bibcite, Had { download: Some(download), rendered: None })
        }
        Err(error) => {
            let reason = html.err().unwrap_or_else(|| {
                "The page has no readable citation metadata; it may require JavaScript.".into()
            });
            return Err(format!("{reason}\nBrowser-rendered extraction failed: {error}"));
        }
    };
    let title = page.title.as_deref().unwrap_or_default();
    let own = supplied_web_bibtex(&page.html, url)
        .or_else(|| matching_supplied_bibtex(&page.markdown, url, title))
        .map(|raw| Own { bibtex: supplied_bibtex_with_source(raw, url), place: Place::Bibtex })
        .or_else(|| page_metadata(&page.html, url));
    let Some(own) = own else {
        return match bibcite.is_a_document() {
            true => read(None, &bibcite, Had { download: Some(download), rendered: Some(page) }),
            false => Err("The rendered page still has no reliable citation metadata. Supply its official BibTeX or DOI instead.".to_string()),
        };
    };
    let title = project::parse_bibliography(&own.bibtex)
        .first()
        .map(|entry| entry.written_title().to_string());
    // What bibcite read before the page was rendered may be the site's.
    let of_the_page = title.as_deref().is_some_and(|it| paper_titles_match(it, bibcite.title()));
    let bibcite = if of_the_page { bibcite } else { bibcite.without_values() };
    page.title = title.or(page.title);
    read(Some(&own), &bibcite, Had { download: Some(download), rendered: Some(page) })
}

/// The page's own citation block, else a citation built from its metadata.
fn own_reading(html: &str, url: &str) -> Option<Own> {
    supplied_web_bibtex(html, url)
        .map(|raw| Own { bibtex: supplied_bibtex_with_source(raw, url), place: Place::Bibtex })
        .or_else(|| page_metadata(html, url))
}

fn page_metadata(html: &str, url: &str) -> Option<Own> {
    let page = web_metadata::citation(html, url)?;
    let place = Place::Metadata { author_stands_in: page.author_stands_in };
    Some(Own { bibtex: page.bibtex, place })
}

fn same_citation_url(left: &str, right: &str) -> bool {
    let normalize = |value: &str| {
        reqwest::Url::parse(value).ok().map(|mut url| {
            url.set_fragment(None);
            let path = url.path().trim_end_matches('/').to_string();
            url.set_path(&path);
            url.to_string()
        })
    };
    normalize(left).is_some_and(|left| Some(left) == normalize(right))
}

/// A code block may cite a related paper rather than the page itself. Require
/// a matching URL (including a plain URL in note), or an exact title when no
/// source URL was supplied, and reject conflicting candidates instead of
/// silently picking the first reference.
fn matching_supplied_bibtex(text: &str, url: &str, title: &str) -> Option<String> {
    let mut candidates = Vec::new();
    for (_, start, end) in project::bibliography_entry_spans(text) {
        let raw = &text[start..end];
        if raw.len() > 64 * 1024 || !raw.ends_with(['}', ')']) {
            continue;
        }
        let Some(entry) = project::parse_bibliography(raw).into_iter().next() else {
            continue;
        };
        let source_url =
            entry.url.or_else(|| entry_fields(raw).remove("note").filter(|note| is_web_url(note)));
        let matches = !entry.title.is_empty()
            && match source_url.as_deref() {
                Some(cited_url) => same_citation_url(cited_url, url),
                None => {
                    !title.is_empty()
                        && normalized_paper_title(&entry.title) == normalized_paper_title(title)
                }
            };
        // A page may print one record twice, wrapped differently.
        let same = |(candidate, _): &(String, String)| *candidate == collapse_whitespace(raw);
        if matches && !candidates.iter().any(same) {
            candidates.push((collapse_whitespace(raw), raw.to_string()));
        }
    }
    (candidates.len() == 1).then(|| candidates.remove(0).1)
}

fn supplied_web_bibtex(html: &str, url: &str) -> Option<String> {
    // Only rendered citation blocks count; Next.js hydration scripts can
    // repeat the same entry and arbitrary script strings are not page copy.
    let scripts = Regex::new(r"(?is)<(?:script|style)\b[^>]*>.*?</(?:script|style)\s*>").unwrap();
    let html = scripts.replace_all(html, "");
    let tags = Regex::new(r"(?s)<[^>]*>").unwrap();
    let title = Regex::new(r"(?is)<title\b[^>]*>(.*?)</title\s*>")
        .unwrap()
        .captures(&html)
        .map(|c| crate::util::decode_html_entities(&tags.replace_all(&c[1], "")).into_owned())
        .unwrap_or_default();
    let document = Html::parse_document(&html);
    // CVF Open Access pages keep their citation in `.bibref`, which the
    // audit's proceedings check reads too.
    let blocks = Selector::parse("pre, code, .citation, .bibtex, .bibref").unwrap();
    let line_breaks = Regex::new(r"(?i)<br\b[^>]*>").unwrap();
    let text = document
        .select(&blocks)
        .map(|element| {
            let inner = element.inner_html();
            let block = line_breaks.replace_all(&inner, "\n");
            // HTML layout spaces are not BibTeX syntax whitespace. Normalize
            // them after entity decoding, preserving Unicode author names.
            crate::util::decode_html_entities(&tags.replace_all(&block, ""))
                .chars()
                .map(|ch| if ch.is_whitespace() && !ch.is_ascii() { ' ' } else { ch })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    // The browser title often ends in the site's name, and CVF Open Access
    // titles every page with its repository's: the metadata has the work's own.
    let meta = web_metadata::meta_values(&document, &["name", "property"]);
    let own_titles = ["citation_title", "og:title", "twitter:title"];
    std::iter::once(&title)
        .chain(own_titles.iter().filter_map(|name| meta.get(*name)?.first()))
        .find_map(|title| matching_supplied_bibtex(&text, url, title))
}

fn fetch_supplied_web_bibtex(url: &str) -> Option<String> {
    let raw = supplied_web_bibtex(&fetch_web_html(url).ok()?.html, url)?;
    Some(supplied_bibtex_with_source(raw, url))
}

/// Keep a source identity even when the recommended entry omitted its URL.
fn supplied_bibtex_with_source(raw: String, url: &str) -> String {
    if project::parse_bibliography(&raw).first().is_some_and(|entry| entry.url.is_some()) {
        return raw;
    }
    let (body, close) = raw.split_at(raw.len() - 1);
    format!("{},\n  url = {{{}}}\n{close}", body.trim_end().trim_end_matches(','), bib_url(url))
}

/// The citation for a PDF: one it embeds, else its official landing page's
/// with the PDF as the source, else only what is known for certain.
pub(super) fn pdf_citation_bibtex(
    markdown: &str, title: &str, author: Option<&str>, url: &str, byline: &Byline,
) -> Own {
    let supplied = |bibtex| Own { bibtex, place: Place::Bibtex };
    if let Some(raw) = matching_supplied_bibtex(markdown, url, title) {
        return supplied(supplied_bibtex_with_source(raw, url));
    }
    // A labelled, same-origin project URL on the first page is evidence of an
    // official landing page. Never search arbitrary URLs in the references.
    let first_page: String = markdown.chars().take(6000).collect();
    let website = Regex::new(r"(?im)(?:^|\s)(?:\*\*)?(?:Website|Project(?: page)?|Homepage)(?:\*\*)?:\s*(?:\[[^\]]*\]\()?<?(https?://[^\s)>]+)").unwrap();
    let source_origin = reqwest::Url::parse(url).ok().map(|url| url.origin());
    let landing = website.captures_iter(&first_page).take(3).find_map(|capture| {
        let page_url = &capture[1];
        if Some(reqwest::Url::parse(page_url).ok()?.origin()) != source_origin {
            return None;
        }
        let raw = fetch_supplied_web_bibtex(page_url)?;
        let entry = project::parse_bibliography(&raw).into_iter().next()?;
        (normalized_paper_title(&entry.title) == normalized_paper_title(title)).then_some(raw)
    });
    if let Some(raw) = landing {
        let key = project::parse_bibliography(&raw).remove(0).key;
        let mut fields = entry_fields(&raw);
        fields.insert("url".to_string(), url.to_string());
        if fields.get("note").is_some_and(|note| note.trim().eq_ignore_ascii_case("Blog post")) {
            fields.remove("note");
        }
        fields.remove("howpublished");
        let fields = fields
            .iter()
            .map(|(name, value)| format!("  {name} = {{{value}}}"))
            .collect::<Vec<_>>()
            .join(",\n");
        return supplied(format!("@misc{{{key}pdf,\n{fields}\n}}\n"));
    }
    // Missing metadata stays missing. Internal review instructions must never
    // be printed as a bibliographic note in the user's manuscript.
    let key = normalized_paper_title(title)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(32)
        .collect::<String>();
    let joined = |names: &mut dyn Iterator<Item = &str>| {
        let names = names.map(|name| web_metadata::whole_organisation(bib_text(name)));
        names.collect::<Vec<_>>().join(" and ")
    };
    let mut fields = format!("  title = {{{}}},\n", bib_title(title));
    if let Some(author) = author {
        let mut people = author.split(';').map(str::trim).filter(|part| !part.is_empty());
        fields += &format!("  author = {{{}}},\n", joined(&mut people));
    } else if !byline.authors.is_empty() {
        let mut people = byline.authors.iter().map(String::as_str);
        fields += &format!("  author = {{{}}},\n", joined(&mut people));
    }
    if let Some(year) = &byline.year {
        fields += &format!("  year = {{{year}}},\n");
    }
    let bibtex = format!("@misc{{{key}pdf,\n{fields}  url = {{{url}}}\n}}\n");
    Own { bibtex, place: Place::Pdf }
}

pub(crate) fn alphaxiv_bibtex(paper: &crate::alphaxiv::Paper) -> Result<String, String> {
    let raw = paper.citation_bibtex.as_deref().unwrap_or("").trim();
    let entries = project::parse_bibliography(raw);
    let entry = entries
        .first()
        .filter(|entry| {
            entries.len() == 1 && paper_titles_match(entry.written_title(), &paper.title)
        })
        .ok_or_else(|| "alphaXiv did not supply a matching citation.".to_string())?;
    let (head, body) =
        raw.split_once(',').ok_or_else(|| "Invalid alphaXiv citation.".to_string())?;
    let body = body.strip_suffix('}').ok_or_else(|| "Invalid alphaXiv citation.".to_string())?;
    let mut fields = project::parse_bibliography_fields_syntax(body);
    // Always attach the bundle to this AlphaXiv work, even when its suggested
    // citation points to an external announcement. Preserve the other fields.
    fields.insert("url".into(), format!("{{https://www.alphaxiv.org/abs/{}}}", paper.universal_id));
    if entry.year.is_empty() {
        if let Some(date) = paper.publication_date.and_then(chrono::DateTime::from_timestamp_millis)
        {
            fields.insert("year".into(), format!("{{{}}}", date.format("%Y")));
        }
    }
    let fields = fields.iter().map(|(key, value)| format!("  {key} = {value},"));
    Ok(format!("{head},\n{}\n}}\n", fields.collect::<Vec<_>>().join("\n")))
}

/// The two name one arXiv work or DOI and carry one title.
fn same_identified_work(entry: &CitationInfo, record: &CitationInfo) -> bool {
    let arxiv = entry.arxiv_id.as_deref().zip(record.arxiv_id.as_deref());
    let doi = entry.doi.as_deref().zip(record.doi.as_deref());
    (arxiv.is_some_and(|(a, b)| same_arxiv_work(a, b))
        || doi.is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
        && paper_titles_match(entry.written_title(), record.written_title())
}

/// Give the entry that the text saved from the record's address was added for
/// that address back: a web PDF's entry may name it nowhere else.
fn link_from_saved_text(root: &Path, record: &CitationInfo, entries: &mut [CitationInfo]) {
    let Some(url) = record.url.as_deref() else { return };
    let folder = format!(".research/papers/{}", web_reference_id(url));
    let Ok(folder) = project::safe_path(root, &folder) else { return };
    let Some(saved) = PaperMetadata::read(&folder) else { return };
    let cited = entries.iter_mut().find(|entry| {
        entry.url.is_none()
            && entry.key == saved.citation_key
            && (paper_titles_match(entry.written_title(), &saved.title)
                || paper_titles_match(entry.written_title(), record.written_title()))
    });
    if let Some(entry) = cited {
        entry.url = Some(url.to_string());
    }
}

/// An entry for this page that lost its url and was not recorded: nothing else
/// identifies it, it has the record's title and year, and its author is the
/// record's or the organisation or person the page's address names.
fn left_without_a_link(entry: &CitationInfo, record: &CitationInfo, before: &str) -> bool {
    let year = |year: &str| year.trim().to_string();
    if entry.url.is_some()
        || entry.doi.is_some()
        || entry.arxiv_id.is_some()
        || !paper_titles_match(entry.written_title(), record.written_title())
        || !(year(&entry.year).is_empty() || year(&entry.year) == year(&record.year))
        || project::bibliography_entry_spans(before)
            .into_iter()
            .find(|(key, _, _)| *key == entry.key)
            .is_none_or(|(_, start, end)| {
                entry_fields(&before[start..end]).contains_key("booktitle")
            })
    {
        return false;
    }
    let letters = |value: &str| -> String {
        value.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    };
    let name = letters(&reorder_names(&entry.authors, NameOrder::FirstLast));
    let host = record
        .url
        .as_deref()
        .and_then(|url| reqwest::Url::parse(url).ok())
        .and_then(|url| url.host_str().map(letters));
    !name.is_empty()
        && (host.is_some_and(|host| host.contains(&name))
            || name == letters(&reorder_names(&record.authors, NameOrder::FirstLast)))
}

/// Let bibcite validate/normalize the supplied record without tidying the
/// user's bibliography. Merge by URL here: bibcite's title-only dedupe would
/// otherwise collapse a report and its identically titled blog into one entry.
/// An entry already there is completed, never overwritten (`entry_fill`).
/// Returns the new bibliography, the entry's key, and whether it already existed.
pub(super) fn merge_supplied_bibtex(
    root: &Path, before: &str, raw: &str,
) -> Result<MergedText, String> {
    let scratch = ScratchBibliography::new("lattice-supplied-cite", None)?;
    run_bibcite_input(&scratch.path, raw, true, &AtomicBool::new(false))?;
    if project::parse_bibliography(&scratch.read()?).is_empty() {
        return Err("bibcite did not return a citation.".to_string());
    }
    // Even --no-tidy drops fields such as month during bibcite's internal
    // record conversion. Use it to validate the entry, but keep the
    // publisher's original field values rather than that lossy output.
    let (_, start, end) = project::bibliography_entry_spans(raw)
        .into_iter()
        .next()
        .ok_or_else(|| "The page's citation is not a BibTeX entry.".to_string())?;
    let raw = &raw[start..end];
    let cited = cited_entry(root, before, raw);
    // The same identifier and title may be cited from a better source than
    // this page, so only its missing title, author or year is filled.
    if let Some((key, Match::Work)) = &cited {
        return Ok((complete_entry(before, key, raw, true), key.clone(), true));
    }
    // A webpage's record gets the check's own lookup and cleanup, like any
    // other added record, so Check citations has nothing to add to it.
    let prepared = crate::citation_audit::prepare_supplied(raw);
    let supplied = crate::citation_audit::protect_bibtex(&prepared);
    if let Some((key, Match::Address)) = cited {
        return Ok((complete_entry(before, &key, &supplied, false), key, true));
    }
    let key = unused_key(&project::parse_bibliography(before), &supplied_citation_key(raw));
    let opening = supplied.find(['{', '(']).unwrap();
    let comma = supplied.find(',').unwrap();
    let head = &supplied[..opening + 1];
    Ok((format!("{before}\n{head}{key}{}\n", &supplied[comma..]), key, false))
}

/// How an entry was recognised as the one that cites a record's document.
enum Match {
    /// By the document's address, or as an entry for it that lost its link.
    Address,
    /// By an identifier and title: the same work, perhaps read elsewhere.
    Work,
}

/// The key of the entry that already cites the document of `record`.
fn cited_entry(root: &Path, before: &str, record: &str) -> Option<(String, Match)> {
    let record = project::parse_bibliography(record).into_iter().next()?;
    let mut entries = linked_entries(root, before);
    link_from_saved_text(root, &record, &mut entries);
    let same_url =
        |item: &&CitationInfo| record.url.as_deref().is_some_and(|url| is_at_address(item, url));
    let found = |item: &CitationInfo, how| Some((item.key.clone(), how));
    if let Some(item) = entries.iter().find(same_url) {
        return found(item, Match::Address);
    }
    if let Some(item) = entries.iter().find(|item| same_identified_work(item, &record)) {
        return found(item, Match::Work);
    }
    let unlinked = entries.iter().find(|item| left_without_a_link(item, &record, before))?;
    found(unlinked, Match::Address)
}

/// The entries of `before`, each with the link it is known by.
fn linked_entries(root: &Path, before: &str) -> Vec<CitationInfo> {
    let mut entries = project::parse_bibliography(before);
    // An entry whose url the citation format dropped still names it here.
    super::sources::restore(root, &mut entries);
    entries
}

fn is_at_address(entry: &CitationInfo, url: &str) -> bool {
    entry.url.as_deref().is_some_and(|held| same_citation_url(held, url))
}

/// The key of the one entry at `url` that has no DOI or arXiv number to say
/// which work it is. An address several entries share names none of them.
pub(super) fn unidentified_at_address(root: &Path, before: &str, url: &str) -> Option<String> {
    let mut at = linked_entries(root, before).into_iter().filter(|entry| is_at_address(entry, url));
    let entry = at.next().filter(|_| at.next().is_none())?;
    (entry.doi.is_none() && entry.arxiv_id.is_none()).then_some(entry.key)
}

/// `before` with the empty fields of its entry `key` filled from `record`. An
/// entry that cannot be edited safely stays as it is.
pub(super) fn complete_entry(before: &str, key: &str, record: &str, facts_only: bool) -> String {
    let span = project::bibliography_entry_spans(before)
        .into_iter()
        .find(|(found, _, _)| found.eq_ignore_ascii_case(key));
    let Some((_, start, end)) = span else { return before.to_string() };
    let entry = &before[start..end];
    // A published version the writer upgraded to is not undone by the page's
    // preprint record.
    let facts_only = facts_only || is_preprint_of(record, entry);
    let record = crate::citation_format::in_writers_order(record);
    match fill(entry, &record, facts_only) {
        Some(completed) => format!("{}{completed}{}", &before[..start], &before[end..]),
        None => before.to_string(),
    }
}

/// Complete the entry that cites the web page or PDF `record` names, or `None`
/// when no entry has its address and title. A record someone wrote may give an
/// address many works share, such as its proceedings' page.
pub(super) fn complete_by_address(root: &Path, before: &str, record: &str) -> Option<MergedText> {
    let (key, Match::Address) = cited_entry(root, before, record)? else { return None };
    let title = |bibtex: &str, key: Option<&str>| {
        let entries = project::parse_bibliography(bibtex);
        entries.into_iter().find(|entry| key.is_none_or(|key| entry.key == key)).map(|it| it.title)
    };
    let (held, found) = (title(before, Some(&key))?, title(record, None)?);
    (held.trim().is_empty() || paper_titles_match(&held, &found))
        .then(|| (complete_entry(before, &key, record, false), key, true))
}

#[cfg(test)]
mod tests;
