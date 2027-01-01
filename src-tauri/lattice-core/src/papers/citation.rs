//! arXiv's own citation records, and the checks that a resolved record is the
//! work that was asked for. Only an explicit identifier (arXiv id, DOI) or a
//! title confirmed at its source may join two records; nothing here guesses
//! that two works are the same.

use super::ids::{arxiv_base_id, explicit_arxiv_id, parse_arxiv_id, same_arxiv_work};
use super::web_fetch::fetch_web_html;
use super::{http_client, is_web_url, send_checked};
use crate::citation_audit::{entry_fields, single_entry_key};
use crate::models::CitationInfo;
use crate::project;
use crate::title_math::{bib_title, comparable_title, key_title};
use crate::web_metadata::{bib_text, meta_values};
use regex::Regex;
use scraper::Html;

const ARXIV_TITLE_SEARCH_URL: &str = "https://export.arxiv.org/api/query";

/// An explicit preprint uses arXiv's own citation metadata. Publication
/// promotion is a separate reviewed operation: a title search result must
/// never donate its authors/DOI to an unrelated but correctly numbered paper.
pub(crate) fn official_arxiv_citation(query: &str) -> Result<Option<String>, String> {
    let Some(id) = explicit_arxiv_id(query) else {
        return Ok(None);
    };
    let html = fetch_web_html(&format!("https://arxiv.org/abs/{id}"))?.html;
    arxiv_citation_from_html(&id, &html).map(Some)
}

/// The title arXiv itself lists for `id`, formulas as the authors wrote them.
/// A converter reads it from rendered HTML, which repeats each formula and can
/// mistake a section heading for it.
pub(super) fn official_arxiv_title(id: &str) -> Option<String> {
    let html = fetch_web_html(&format!("https://arxiv.org/abs/{id}")).ok()?.html;
    arxiv_title_from_html(&html)
}

fn arxiv_title_from_html(html: &str) -> Option<String> {
    let mut fields = meta_values(&Html::parse_document(html), &["name"]);
    fields.remove("citation_title")?.into_iter().next()
}

fn arxiv_citation_from_html(id: &str, html: &str) -> Result<String, String> {
    let fields = meta_values(&Html::parse_document(html), &["name"]);
    let one = |name: &str| -> Result<&str, String> {
        fields
            .get(name)
            .filter(|values| values.len() == 1)
            .map(|values| values[0].as_str())
            .ok_or_else(|| {
                format!("arXiv returned missing or ambiguous {name}; no citation was added.")
            })
    };
    if !same_arxiv_work(one("citation_arxiv_id")?, id) {
        return Err("arXiv returned metadata for a different paper.".into());
    }
    let title = one("citation_title")?;
    let year = one("citation_date")?
        .get(..4)
        .filter(|year| year.chars().all(|c| c.is_ascii_digit()))
        .ok_or("arXiv returned an invalid publication date.")?;
    let authors = fields
        .get("citation_author")
        .filter(|authors| !authors.is_empty())
        .ok_or("arXiv returned no authors.")?;
    // Some lists punctuate a team from its members with a ":" of its own.
    let authors: Vec<String> = authors
        .iter()
        .filter(|name| name.chars().any(char::is_alphanumeric))
        .map(|name| bib_text(name))
        .collect();
    let base = arxiv_base_id(id);
    let raw = format!(
        "@misc{{arxiv,\n  title = {{{}}},\n  author = {{{}}},\n  year = {{{year}}},\n  url = {{https://arxiv.org/abs/{id}}},\n  eprint = {{{base}}},\n  archiveprefix = {{arXiv}},\n  howpublished = {{arXiv preprint arXiv:{base}}}\n}}\n",
        bib_title(title),
        authors.join(" and "),
    );
    let key = supplied_citation_key(&raw);
    Ok(raw.replacen("@misc{arxiv,", &format!("@misc{{{key},"), 1))
}

/// The arXiv id whose title is exactly `title`, from arXiv's search API.
pub(super) fn resolve_arxiv_title(title: &str) -> Result<Option<String>, String> {
    let search = format!("ti:\"{}\"", title.trim());
    let url = format!(
        "{ARXIV_TITLE_SEARCH_URL}?search_query={}&start=0&max_results=5",
        crate::openalex::urlencoding(&search)
    );
    let client =
        http_client(20).map_err(|error| format!("Could not create arXiv client: {error}"))?;
    let response = send_checked(client.get(url), "arXiv title lookup failed", |status| {
        format!("arXiv title lookup returned HTTP {status}.")
    })?;
    let feed = response
        .text()
        .map_err(|error| format!("Could not read the arXiv title lookup: {error}"))?;
    Ok(arxiv_id_from_title_feed(&feed, title))
}

/// Read only the two Atom fields needed here. Keeping this parser narrow avoids
/// shipping an XML stack for one response while still checking the returned
/// title instead of trusting the search ranking.
fn arxiv_id_from_title_feed(feed: &str, requested_title: &str) -> Option<String> {
    let entries = Regex::new(r"(?s)<entry>(.*?)</entry>").unwrap();
    let title = Regex::new(r"(?s)<title>(.*?)</title>").unwrap();
    let id = Regex::new(r"(?s)<id>(.*?)</id>").unwrap();
    let matched = entries.captures_iter(feed).find_map(|entry| {
        let body = entry.get(1)?.as_str();
        let candidate_title =
            crate::util::decode_html_entities(title.captures(body)?.get(1)?.as_str());
        if !paper_titles_match(requested_title, &candidate_title) {
            return None;
        }
        let candidate_id = parse_arxiv_id(id.captures(body)?.get(1)?.as_str())?;
        Some(arxiv_base_id(&candidate_id).to_string())
    });
    matched
}

/// `base`, or the first `base-N` (N ≥ 2) no entry already uses, compared
/// case-insensitively.
pub(super) fn unused_key(entries: &[CitationInfo], base: &str) -> String {
    let taken = |key: &str| entries.iter().any(|entry| entry.key.eq_ignore_ascii_case(key));
    std::iter::once(base.to_string())
        .chain((2..).map(|suffix| format!("{base}-{suffix}")))
        .find(|key| !taken(key))
        .unwrap()
}

pub(super) fn normalized_paper_title(value: &str) -> String {
    comparable_title(value)
        .split(|character: char| !character.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn paper_titles_match(requested: &str, candidate: &str) -> bool {
    let requested = normalized_paper_title(requested);
    !requested.is_empty() && normalized_paper_title(candidate) == requested
}

/// A resolved record must be exactly one complete entry whose identifiers
/// agree with each other and with what `query` named explicitly.
pub(crate) fn validate_resolved_identity(query: &str, raw: &str) -> Result<(), String> {
    let entries = project::parse_bibliography(raw);
    let raw = raw.trim();
    if entries.len() != 1 || single_entry_key(raw).is_none() {
        return Err("Citation resolution must return exactly one complete record.".into());
    }
    let entry = &entries[0];
    let ids: Vec<_> = entry_fields(raw)
        .into_iter()
        .filter_map(|field| project::bibliography_arxiv_id(&[field].into_iter().collect()))
        .collect();
    if ids.iter().any(|id| !same_arxiv_work(id, &ids[0])) {
        return Err("The citation contains conflicting arXiv identifiers.".into());
    }
    let doi_url = entry.url.as_deref().and_then(project::normalize_doi);
    if entry.doi.as_ref().zip(doi_url.as_ref()).is_some_and(|(a, b)| a != b) {
        return Err("The citation DOI conflicts with its DOI URL.".into());
    }
    if let Some(requested) = explicit_arxiv_id(query) {
        if !entry.arxiv_id.as_deref().is_some_and(|id| same_arxiv_work(id, &requested)) {
            return Err(format!("Citation resolution returned a different paper than arXiv:{requested}. No citation was added."));
        }
    } else if let Some(doi) = project::normalize_doi(query) {
        if entry.doi.as_ref().or(doi_url.as_ref()) != Some(&doi) {
            return Err(format!("Citation resolution did not return the requested DOI {doi}."));
        }
    }
    Ok(())
}

/// A title result is only a candidate. Confirm its metadata independently by
/// the returned identifier instead of trusting publication enrichment.
pub(crate) fn verify_title_citation(query: &str, raw: &str) -> Result<(), String> {
    if explicit_arxiv_id(query).is_some()
        || project::normalize_doi(query).is_some()
        || is_web_url(query)
    {
        return Ok(());
    }
    let entry =
        project::parse_bibliography(raw).into_iter().next().ok_or("No citation was returned.")?;
    if normalized_paper_title(query) != normalized_paper_title(&entry.title) {
        return Err("The resolved title differs from the requested title. Supply its DOI or arXiv URL instead.".into());
    }
    let mut from_arxiv = false;
    let verified = if let Some(id) = entry.arxiv_id {
        from_arxiv = true;
        official_arxiv_citation(&id)?.ok_or("Invalid arXiv identity.")?
    } else if let Some(doi) = entry.doi {
        project::resolve_citation_query(&doi)?.bibtex
    } else {
        return Err("This title has no independently verifiable identifier. Supply its official BibTeX or URL instead.".into());
    };
    // arXiv's record never carries the published DOI the candidate has, so
    // compare from arXiv's side: the candidate's DOI is then no conflict.
    let matches = if from_arxiv {
        crate::citation_audit::metadata_identity_matches(verified.trim(), raw.trim())
    } else {
        crate::citation_audit::metadata_identity_matches(raw.trim(), verified.trim())
    };
    if !matches {
        return Err("The candidate's title or authors conflict with its source metadata. No citation was added.".into());
    }
    Ok(())
}

/// Every struck or hooked Latin letter, under the letter Unicode names it
/// after: NFKD finds no letter and accent to split them into. bibcite reads the
/// same names (`normalize._MARKED_LETTER`); Rust has none without a new crate.
const MARKED_LETTERS: [(char, &str); 26] = [
    ('a', "Ⱥᶏⱥ"),
    ('b', "ƀƁƂƃɃɓᵬᶀꞖꞗ"),
    ('c', "ƇƈȻȼɕꞒꞓꞔꟄ𝼝"),
    ('d', "ĐđƊƋƌȡɖɗᵭᶁᶑꟇꟈ𝼥"),
    ('e', "Ɇɇᶒⱸꬴ"),
    ('f', "ƑƒᵮᶂꞘꞙ"),
    ('g', "ƓǤǥɠᶃꞠꞡ"),
    ('h', "ĦħɦⱧⱨꞕꞪ"),
    ('i', "Ɨɨᶖ𝼚"),
    ('j', "ɈɉʝꞲ"),
    ('k', "ƘƙᶄⱩⱪꝀꝁꝂꝃꝄꝅꞢꞣ"),
    ('l', "ŁłƚȴȽɫɬɭᶅⱠⱡⱢꝈꝉꞎꞭꬷꬸꬹ𝼑𝼓𝼦"),
    ('m', "ɱᵯᶆⱮꬺ"),
    ('n', "ƝƞȠȵɲɳᵰᶇꞐꞑꞤꞥꬻ𝼧"),
    ('o', "ØøƟⱺꝊꝋꝌꝍ𝼛"),
    ('p', "ƤƥᵱᵽᶈⱣꝐꝑꝒꝓꝔꝕ"),
    ('q', "ɋʠꝖꝗꝘꝙ"),
    ('r', "ɌɍɼɽɾᵲᵳᶉⱤꞦꞧꭉ𝼖𝼨"),
    ('s', "ȿʂᵴᶊⱾꞨꞩꟅꟉꟊ𝼞𝼩"),
    ('t', "ŦŧƫƬƭƮȶȾʈᵵⱦ𝼉𝼪"),
    ('u', "ᶙꞸꞹꭎꭒ"),
    ('v', "ƲʋᶌⱱⱴꝞꝟ"),
    ('w', "Ⱳⱳ"),
    ('x', "ᶍꭖꭗꭘꭙ"),
    ('y', "ƳƴɎɏỾỿꭚ"),
    ('z', "ƵƶȤȥɀʐʑᵶᶎⱫⱬⱿꟆ"),
];

/// `value` as bibcite-cli's `normalize.mini_hash` spells it in a key: Latin
/// letters in lowercase ASCII (é as e, ø as o, ß as ss), and nothing else but
/// digits and `_`.
fn key_letters(value: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut letters = String::new();
    for ch in value.nfkd() {
        match ch {
            'ß' | 'ẞ' => letters.push_str("ss"),
            'æ' | 'Æ' => letters.push_str("ae"),
            'œ' | 'Œ' => letters.push_str("oe"),
            'þ' | 'Þ' => letters.push_str("th"),
            'ŋ' | 'Ŋ' => letters.push_str("ng"),
            'ð' | 'Ð' => letters.push('d'),
            'ı' => letters.push('i'),
            'ĸ' => letters.push('k'),
            _ if ch.is_ascii_alphanumeric() || ch == '_' => letters.push(ch.to_ascii_lowercase()),
            _ if ch.is_ascii() => {}
            _ => letters.extend(
                MARKED_LETTERS
                    .iter()
                    .find(|(_, marked)| marked.contains(ch))
                    .map(|(plain, _)| plain),
            ),
        }
    }
    letters
}

/// A record the lookup tool keyed, under the key an arXiv address would give
/// it, and that key. The two differ where a title has a formula or a character
/// beyond ASCII (bibcite keys `$η_0$-RL` as `_0rl`), so any other record keeps
/// the key it came with.
pub(crate) fn with_own_key(raw: &str) -> Option<(String, String)> {
    let (own, start, end) = project::bibliography_entry_spans(raw).into_iter().next()?;
    let entry = &raw[start..end];
    let title = entry_fields(entry).remove("title").unwrap_or_default();
    if title.is_ascii() && !title.contains(['$', '\\']) {
        return Some((raw.to_string(), own));
    }
    let key = supplied_citation_key(entry);
    let (opening, comma) = (entry.find(['{', '('])?, entry.find(',')?);
    let entry = format!("{}{key}{}", &entry[..=opening], &entry[comma..]);
    Some((format!("{}{entry}{}", &raw[..start], &raw[end..]), key))
}

/// Same key policy as bibcite-cli's normalize.make_key / _finalize,
/// except that a braced organisation is one name: bibcite would key
/// `{World Labs}` as `labs`.
/// Supplied BibTeX bypasses that policy upstream, so apply it here without
/// round-tripping publisher fields through bibcite's lossy normalization.
pub(super) fn supplied_citation_key(raw: &str) -> String {
    const STOPWORDS: &str = "i me my myself we our ours ourselves you your yours yourself yourselves he him his himself she her hers herself it its itself they them their theirs themselves what which who whom this that these those am is are was were be been being have has had having do does did doing a an the and but if or because as until while of at by for with about against between into through during before after above below to from up down in out on off over under again further then once here there when where why how all any both each few more most other some such no nor not only own same so than too very s t can will just don should now";
    let (_, start, end) = project::bibliography_entry_spans(raw).into_iter().next().unwrap();
    let fields = entry_fields(&raw[start..end]);
    let field = |name: &str| fields.get(name).map(String::as_str).filter(|value| !value.is_empty());
    let separator = Regex::new(r"(?i)\s+and\s+").unwrap();
    let author = field("author").unwrap_or("anonymous");
    let first = separator.split(author.trim()).next().unwrap().trim();
    let whole = first.starts_with('{') && crate::citation_format::closes_at_end(first);
    let first = first.trim_matches(['{', '}']);
    let surname = match first.split_once(',') {
        _ if whole => first,
        Some((last, _)) => last,
        None => first.split_whitespace().last().unwrap_or("anon"),
    };
    let surname = key_letters(surname);
    let year = field("year").unwrap_or("XXXX");
    let title = key_title(fields.get("title").map(String::as_str).unwrap_or_default());
    let words: Vec<String> =
        title.split_whitespace().map(key_letters).filter(|word| !word.is_empty()).collect();
    let word = words
        .iter()
        .find(|word| !STOPWORDS.split_whitespace().any(|stop| stop == word.as_str()))
        .or_else(|| words.first())
        .map(String::as_str)
        .unwrap_or("paper");
    format!("{}{year}{word}", if surname.is_empty() { "anon" } else { &surname })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_arxiv_metadata_cannot_mix_papers_or_use_the_revision_year() {
        let html = concat!(
            "<meta name='citation_arxiv_id' content='2510.14979'>",
            "<meta name='citation_title' content='Pixels &amp; Words'>",
            "<meta name='citation_author' content='Diao, Haiwen'>",
            "<meta name='citation_author' content='Li, Mingxuan'>",
            "<meta name='citation_date' content='2025/10/16'>",
            "<meta name='citation_online_date' content='2026/02/21'>",
        );
        let raw = arxiv_citation_from_html("2510.14979", html).unwrap();
        let entry = project::parse_bibliography(&raw).remove(0);
        assert_eq!(entry.year, "2025");
        assert_eq!(entry.authors, "Diao, Haiwen and Li, Mingxuan");
        assert!(raw.contains(r"Pixels \& Words"));
        assert_eq!(entry.arxiv_id.as_deref(), Some("2510.14979"));
        assert!(arxiv_citation_from_html("2605.28820", html).is_err());
        for broken in [
            html.replace("citation_author", "ignored"),
            format!("{html}<meta name='citation_arxiv_id' content='2605.28820'>"),
        ] {
            assert!(arxiv_citation_from_html("2510.14979", &broken).is_err());
        }
    }

    /// Seen 2026-12: an arXiv title's formula was escaped into
    /// `\$\textbackslash{}eta\_0\$`, which the reference list printed as code.
    #[test]
    fn an_arxiv_title_keeps_its_formula_and_its_key_has_no_markup() {
        let html = concat!(
            "<meta name='citation_arxiv_id' content='2612.45317'>",
            r"<meta name='citation_title' content='$\eta_0$-RL Towards General Embodied Intelligence'>",
            "<meta name='citation_author' content='Team, OpenETA'>",
            "<meta name='citation_date' content='2026/12/28'>",
        );
        let raw = arxiv_citation_from_html("2612.45317", html).unwrap();
        assert!(
            raw.contains(r"title = {{$\eta_0$}-RL Towards General Embodied Intelligence}"),
            "{raw}"
        );
        assert!(raw.starts_with("@misc{team2026eta0rl,"), "{raw}");
        assert_eq!(
            arxiv_title_from_html(html).unwrap(),
            r"$\eta_0$-RL Towards General Embodied Intelligence"
        );
    }

    /// Seen adding real sources, 2026-12: arXiv's own author list for INTELLECT-4 holds a
    /// ":" after the team's name, which became an author.
    #[test]
    fn a_punctuation_mark_in_arxivs_author_list_is_not_an_author() {
        let html = concat!(
            "<meta name='citation_arxiv_id' content='2612.38896'>",
            "<meta name='citation_title' content='INTELLECT-4: Technical Report'>",
            "<meta name='citation_author' content='Intellect, Prime'>",
            "<meta name='citation_author' content=':'>",
            "<meta name='citation_author' content='Dunas, Konstantin'>",
            "<meta name='citation_date' content='2026/12/01'>",
        );
        let raw = arxiv_citation_from_html("2612.38896", html).unwrap();
        let entry = project::parse_bibliography(&raw).remove(0);
        assert_eq!(entry.authors, "Intellect, Prime and Dunas, Konstantin");
    }

    /// Asked 2026-12: keys spell ø and its like as bibcite does since its pull
    /// request 17, so one paper is not `hjmark` here and `hojmark` there. The
    /// expected string is what bibcite's `normalize.mini_hash` printed for this
    /// same range.
    #[test]
    fn keys_spell_every_latin_letter_from_c0_to_24f_as_bibcite_does() {
        let letters: String = ('\u{c0}'..='\u{24f}').collect();
        assert_eq!(
            key_letters(&letters),
            concat!(
                "aaaaaaaeceeeeiiiidnoooooouuuuythssaaaaaaaeceeeeiiiidnoooooouuuuythyaaaaaaccccccc",
                "cddddeeeeeeeeeegggggggghhhhiiiiiiiiiiijijjjkkkllllllllllnnnnnnnngngoooooooeoerrr",
                "rrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzsbbbbccdddffgikklnnoooppttttuuvyyzzdzdzd",
                "zljljljnjnjnjaaiioouuuuuuuuuuaaaaaeaeggggkkoooojdzdzdzggnnaaaeaeooaaaaeeeeiiiioo",
                "oorrrruuuusstthhndzzaaeeooooooooyylntaccltszbeejjqrryy",
            )
        );
    }

    #[test]
    fn resolves_a_publication_title_to_its_arxiv_record() {
        let feed = concat!(
            "<feed>",
            "<entry><id>http://arxiv.org/abs/2501.00001v1</id>",
            "<title>A Different Paper</title></entry>",
            "<entry><id>http://arxiv.org/abs/2407.06438v3</id>",
            "<title>SOLO: A Single Transformer for Scalable Vision-Language Modeling</title>",
            "</entry></feed>",
        );
        for (title, expected) in [
            (
                "SOLO: A Single Transformer for Scalable Vision-Language Modeling",
                Some("2407.06438"),
            ),
            ("A Different Transformer", None),
            ("A Single Transformer for Scalable Vision-Language Modeling", None),
        ] {
            assert_eq!(arxiv_id_from_title_feed(feed, title).as_deref(), expected, "{title}");
        }
    }

    #[test]
    fn resolved_identity_rejects_conflicting_or_foreign_identifiers() {
        let a = "@misc{old,title={Shared Title},author={Alice Smith},year={2025},eprint={2510.14979},doi={10.1234/a}}";
        let broken = a.replace(
            "eprint={2510.14979}",
            "eprint={2510.14979},url={https://arxiv.org/abs/2605.28820}",
        );
        for (query, raw, valid) in [
            ("2510.14979", broken.as_str(), false),
            ("2605.28820", a, false),
            ("https://doi.org/10.1234/ab", a, false),
            ("https://doi.org/10.1234/A", a, true),
            ("https://arxiv.org/pdf/2510.14979v2", a, true),
            ("arXiv:2510.14979", a, true),
            ("arXiv:2605.28820", a, false),
            ("2510.14979", "@misc{x,title={No identity}}", false),
            ("", "@misc{x,title={Incomplete}", false),
        ] {
            assert_eq!(validate_resolved_identity(query, raw).is_ok(), valid, "{query}: {raw}");
        }
    }

    #[test]
    fn an_arxiv_prefixed_id_is_an_identifier_not_a_title_to_verify() {
        // Lookup and import both run this check. The prefixed id used to fall
        // through to the title comparison and fail with "The resolved title
        // differs from the requested title", after a title search.
        let raw = "@misc{gu2023mamba,title={Mamba: Linear-Time Sequence Modeling with Selective State Spaces},author={Gu, Albert and Dao, Tri},year={2023},eprint={2312.00752}}";
        assert_eq!(verify_title_citation("arXiv:2312.00752", raw), Ok(()));
        assert!(verify_title_citation("Mamba", raw).is_err());
    }
}
