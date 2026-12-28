//! Citations a source supplies itself: the BibTeX block on a project page or
//! blog, a PDF's official landing page, alphaXiv's suggested citation, or —
//! failing those — the page's own metadata. Supplied records keep the
//! publisher's field values and bypass bibcite's resolution.

use super::bibliography::{run_bibcite_input, ScratchBibliography};
use super::bundle::{web_reference_id, PaperMetadata};
use super::citation::{
    normalized_paper_title, paper_titles_match, supplied_citation_key, unused_key,
};
use super::ids::same_arxiv_work;
use super::pdf_byline::Byline;
use super::{http_client, is_web_url, read_capped};
use crate::citation_audit::entry_fields;
use crate::citation_format::{closes_at_end, reorder_names, NameOrder};
use crate::firecrawl::ScrapedPage;
use crate::models::CitationInfo;
use crate::project;
use crate::util::{collapse_whitespace, err};
use crate::web_metadata::{self, bib_text, bib_url};
use regex::Regex;
use scraper::{Html, Selector};
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub(super) struct WebCitation {
    pub(super) bibtex: String,
    /// The browser-rendered capture, when resolving needed one; the bundle
    /// reuses it instead of scraping again.
    pub(super) page: Option<ScrapedPage>,
}

pub(super) fn resolve_web_citation(url: &str) -> Result<Option<WebCitation>, String> {
    if let Some(id) = crate::alphaxiv::paper_id_from_url(url) {
        let paper = crate::alphaxiv::resolve_paper(&id)?
            .ok_or_else(|| "The alphaXiv paper was not found.".to_string())?;
        return Ok(Some(WebCitation { bibtex: alphaxiv_bibtex(&paper)?, page: None }));
    }
    resolve_web_citation_with(url, fetch_web_html(url), crate::firecrawl::scrape)
}

/// `None` when the page names a DOI, which bibcite resolves better. Static
/// HTML is tried first; only a page without usable metadata spends a scrape.
fn resolve_web_citation_with(
    url: &str, html: Result<String, String>,
    render: impl FnOnce(&str) -> Result<ScrapedPage, String>,
) -> Result<Option<WebCitation>, String> {
    let reason = match html {
        Ok(html) => {
            if let Some(bibtex) = webpage_bibtex(&html, url) {
                return Ok(Some(WebCitation { bibtex, page: None }));
            }
            if web_metadata::has_doi(&html) {
                return Ok(None);
            }
            "The page has no readable citation metadata; it may require JavaScript.".to_string()
        }
        Err(error) => error,
    };
    let mut page = render(url)
        .map_err(|error| format!("{reason}\nBrowser-rendered extraction failed: {error}"))?;
    let title = page.title.as_deref().unwrap_or_default();
    let bibtex = supplied_web_bibtex(&page.html, url)
        .or_else(|| matching_supplied_bibtex(&page.markdown, url, title))
        .map(|raw| supplied_bibtex_with_source(raw, url))
        .or_else(|| web_metadata::citation(&page.html, url))
        .ok_or_else(|| "The rendered page still has no reliable citation metadata. Supply its official BibTeX or DOI instead.".to_string())?;
    if let Some(entry) = project::parse_bibliography(&bibtex).first() {
        page.title = Some(entry.title.clone());
    }
    Ok(Some(WebCitation { bibtex, page: Some(page) }))
}

/// The page's own citation block, else a citation built from its metadata.
fn webpage_bibtex(html: &str, url: &str) -> Option<String> {
    supplied_web_bibtex(html, url)
        .map(|raw| supplied_bibtex_with_source(raw, url))
        .or_else(|| web_metadata::citation(html, url))
}

pub(super) fn fetch_web_html(url: &str) -> Result<String, String> {
    let response = http_client(15)
        .map_err(err)?
        .get(url)
        .send()
        .map_err(err)?
        .error_for_status()
        .map_err(err)?;
    let bytes = read_capped(response, 4 * 1024 * 1024)
        .map_err(err)?
        .ok_or("The webpage HTML exceeds the 4 MB citation extraction limit.")?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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
    let raw = supplied_web_bibtex(&fetch_web_html(url).ok()?, url)?;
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

pub(super) struct PdfCitation {
    pub(super) bibtex: String,
    /// The fields read off the first page. They may complete an entry but
    /// never replace what it already says (`merge_supplied_bibtex_filling`).
    pub(super) page_fields: Vec<&'static str>,
}

/// The citation for a PDF: one it embeds, else its official landing page's
/// with the PDF as the source, else only what is known for certain.
pub(super) fn pdf_citation_bibtex(
    markdown: &str, title: &str, author: Option<&str>, url: &str, byline: &Byline,
) -> PdfCitation {
    let supplied = |bibtex| PdfCitation { bibtex, page_fields: Vec::new() };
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
    let mut page_fields = Vec::new();
    let mut fields = format!("  title = {{{}}},\n", bib_text(title));
    if let Some(author) = author {
        let mut people = author.split(';').map(str::trim).filter(|part| !part.is_empty());
        fields += &format!("  author = {{{}}},\n", joined(&mut people));
    } else if !byline.authors.is_empty() {
        let mut people = byline.authors.iter().map(String::as_str);
        fields += &format!("  author = {{{}}},\n", joined(&mut people));
        page_fields.push("author");
    }
    if let Some(year) = &byline.year {
        fields += &format!("  year = {{{year}}},\n");
        page_fields.push("year");
    }
    let bibtex = format!("@misc{{{key}pdf,\n{fields}  url = {{{url}}}\n}}\n");
    PdfCitation { bibtex, page_fields }
}

/// The field list of one raw BibTeX entry, between its key's comma and the
/// closing delimiter.
fn entry_body(raw: &str) -> Option<&str> {
    Some(&raw[raw.find(',')? + 1..raw.len() - 1])
}

pub(crate) fn alphaxiv_bibtex(paper: &crate::alphaxiv::Paper) -> Result<String, String> {
    let raw = paper.citation_bibtex.as_deref().unwrap_or("").trim();
    let entries = project::parse_bibliography(raw);
    let entry = entries
        .first()
        .filter(|entry| entries.len() == 1 && paper_titles_match(&entry.title, &paper.title))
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
        && paper_titles_match(&entry.title, &record.title)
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
            && (paper_titles_match(&entry.title, &saved.title)
                || paper_titles_match(&entry.title, &record.title))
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
        || !paper_titles_match(&entry.title, &record.title)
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

/// Whether two values of the field `name` say the same thing. Braces round a
/// whole name make it an organisation, so for names they count.
fn same_value(name: &str, old: &str, new: &str) -> bool {
    let bare = |value: &str| {
        let value = value.trim();
        let inner = value
            .strip_prefix('{')
            .and_then(|value| value.strip_suffix('}'))
            .or_else(|| value.strip_prefix('"').and_then(|value| value.strip_suffix('"')))
            .unwrap_or(value);
        collapse_whitespace(inner)
    };
    let (mut old, mut new) = (bare(old), bare(new));
    if matches!(name, "author" | "editor") {
        return reorder_names(&old, NameOrder::LastFirst)
            == reorder_names(&new, NameOrder::LastFirst);
    }
    for value in [&mut old, &mut new] {
        if value.starts_with('{') && closes_at_end(value) {
            *value = value[1..value.len() - 1].to_string();
        }
    }
    old == new
}

/// Let bibcite validate/normalize the supplied record without tidying the
/// user's bibliography. Merge by URL here: bibcite's title-only dedupe would
/// otherwise collapse a report and its identically titled blog into one entry.
/// Returns the new bibliography, the entry's key, and whether it already existed.
pub(super) fn merge_supplied_bibtex(
    root: &Path, before: &str, raw: &str,
) -> Result<(String, String, bool), String> {
    merge_supplied_bibtex_filling(root, before, raw, &[])
}

/// `merge_supplied_bibtex`, where a field named in `fill_only` is added to an
/// existing entry that lacks it and never replaces one the entry has.
pub(super) fn merge_supplied_bibtex_filling(
    root: &Path, before: &str, raw: &str, fill_only: &[&str],
) -> Result<(String, String, bool), String> {
    let scratch = ScratchBibliography::new("lattice-supplied-cite", None)?;
    run_bibcite_input(&scratch.path, raw, true, &AtomicBool::new(false))?;
    let validated = project::parse_bibliography(&scratch.read()?)
        .into_iter()
        .next()
        .ok_or_else(|| "bibcite did not return a citation.".to_string())?;
    // Even --no-tidy drops fields such as month during bibcite's internal
    // record conversion. Use it to validate the entry and key, but keep
    // the publisher's original field values rather than that lossy output.
    let mut entries = project::parse_bibliography(before);
    // An entry whose url the citation format dropped still names it here.
    super::sources::restore(root, &mut entries);
    let record = project::parse_bibliography(raw).into_iter().next();
    if let Some(record) = &record {
        link_from_saved_text(root, record, &mut entries);
    }
    let same_url = entries.iter().find(|item| {
        validated
            .url
            .as_deref()
            .zip(item.url.as_deref())
            .is_some_and(|(a, b)| same_citation_url(a, b))
    });
    if same_url.is_none() {
        // The same identifier and title is the work already cited, perhaps
        // from a better source than this page: leave it as it is.
        let cited = record
            .as_ref()
            .and_then(|record| entries.iter().find(|item| same_identified_work(item, record)));
        if let Some(item) = cited {
            return Ok((before.to_string(), item.key.clone(), true));
        }
    }
    let existing = same_url.or_else(|| {
        let record = record.as_ref()?;
        entries.iter().find(|item| left_without_a_link(item, record, before))
    });
    let key = match existing {
        Some(item) => item.key.clone(),
        None => unused_key(&entries, &supplied_citation_key(raw)),
    };
    let (_, start, end) = project::bibliography_entry_spans(raw).into_iter().next().unwrap();
    // A webpage's record gets the check's own lookup and cleanup, like any
    // other added record, so Check citations has nothing to add to it.
    let prepared = crate::citation_audit::prepare_supplied(&raw[start..end]);
    let protected = crate::citation_audit::protect_bibtex(&prepared);
    let supplied = protected.as_str();
    let opening = supplied.find(['{', '(']).unwrap();
    let comma = supplied.find(',').unwrap();
    let head = &supplied[..opening + 1];
    let old_span = existing.and_then(|item| {
        project::bibliography_entry_spans(before)
            .into_iter()
            .find(|(key, _, _)| key.eq_ignore_ascii_case(&item.key))
    });
    let Some((_, start, end)) = old_span else {
        let bibliography = format!("{before}\n{head}{key}{}\n", &supplied[comma..]);
        return Ok((bibliography, key, existing.is_some()));
    };
    // Re-import may enrich fields, but missing metadata must not erase
    // information the user already supplied. Remove only our old internal
    // note, not legitimate publisher/user notes.
    let mut fields =
        project::parse_bibliography_fields_syntax(entry_body(&before[start..end]).unwrap());
    if fields.get("note").is_some_and(|note| {
        note.trim_matches(['{', '}', '"'])
            == "Imported from PDF; bibliographic metadata needs review"
    }) {
        fields.remove("note");
    }
    // A published version the writer upgraded to is not undone by the page's
    // preprint record.
    if crate::papers::upgrade::publishes(supplied, &before[start..end]) {
        return Ok((before.to_string(), key, true));
    }
    let unchanged = fields.clone();
    let ordered = crate::citation_format::in_writers_order(supplied);
    for (name, value) in project::parse_bibliography_fields_syntax(entry_body(&ordered).unwrap()) {
        let kept =
            |old: &String| fill_only.contains(&name.as_str()) || same_value(&name, old, &value);
        if !fields.get(&name).is_some_and(kept) {
            fields.insert(name, value);
        }
    }
    if fields == unchanged {
        // Nothing to enrich: keep the entry exactly as it is written.
        return Ok((before.to_string(), key, true));
    }
    let body = fields
        .iter()
        .map(|(name, value)| format!("  {name} = {value}"))
        .collect::<Vec<_>>()
        .join(",\n");
    let replacement = format!("{head}{key},\n{body}\n{}", &supplied[supplied.len() - 1..]);
    Ok((format!("{}{replacement}{}", &before[..start], &before[end..]), key, true))
}

#[cfg(test)]
mod tests;
