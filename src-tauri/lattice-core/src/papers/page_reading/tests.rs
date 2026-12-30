//! Requested 2026-12: adding a blog or PDF by its address reads title, author
//! and year through bibcite, without losing what Lattice already read right.
//! The bibcite reports are what 0.6.13 answered for these addresses on
//! 2026-12-29, cut to the fields read here; Tencent's is 0.6.14's.

use super::*;

const GOOMBA_URL: &str = "https://goombalab.github.io/blog/2026/compute-efficiency/";
const GOOMBA: &str = r#"{"action":"resolved","key":"li2026evaluate","source":"webpage","evidence":{"source":"webpage","document":"web page","url":"https://goombalab.github.io/blog/2026/compute-efficiency/","fields":{
"title":{"status":"read","value":"Evaluate with Cross-Entropy? No, Compute Efficiency!","from":"original","source":"article record (JSON-LD or front matter)","url":"https://goombalab.github.io/blog/2026/compute-efficiency/"},
"author":{"status":"read","value":"Kevin Y. Li","from":"original","source":"article front matter","url":"https://goombalab.github.io/blog/2026/compute-efficiency/"},
"year":{"status":"read","value":"2026","from":"original","source":"article front matter","url":"https://goombalab.github.io/blog/2026/compute-efficiency/","quote":"December 07, 2026"}}}}"#;

const MAI_URL: &str = "https://microsoft.ai/pdf/mai-thinking-1.pdf";
const MAI: &str = r#"{"action":"resolved","source":"webpage","evidence":{"source":"webpage","document":"PDF","url":"https://microsoft.ai/pdf/mai-thinking-1.pdf","fields":{
"title":{"status":"read","value":"MAI-Thinking-1: Building a Hill-Climbing Machine","from":"original","source":"PDF properties","url":"https://microsoft.ai/pdf/mai-thinking-1.pdf"},
"author":{"status":"read","value":"{The Microsoft AI Team}","from":"original","source":"BibTeX printed in the PDF (109 of 109 pages read)","url":"https://microsoft.ai/pdf/mai-thinking-1.pdf"},
"year":{"status":"read","value":"2026","from":"original","source":"BibTeX printed in the PDF (109 of 109 pages read)","url":"https://microsoft.ai/pdf/mai-thinking-1.pdf","quote":"2026"}}}}"#;

const MIRROS_URL: &str = "https://mirros.ai/report/s-space.pdf";
const MIRROS: &str = r#"{"action":"resolved","source":"webpage","evidence":{"source":"webpage","document":"PDF","url":"https://mirros.ai/report/s-space.pdf","fields":{
"title":{"status":"read","value":"S-Space: Exploring Spatial Workspace in Multimodal Models","from":"original","source":"PDF properties","url":"https://mirros.ai/report/s-space.pdf"},
"author":{"status":"read","value":"MirroS Technical Report","from":"original","source":"PDF properties","url":"https://mirros.ai/report/s-space.pdf","quote":"MirroS Technical Report"},
"year":{"status":"read","value":"2026","from":"original","source":"first page of the PDF, a line of its own","url":"https://mirros.ai/report/s-space.pdf","quote":"September 7, 2026"}}}}"#;

const RIPPLE_URL: &str = "https://www.ricursive.com/ripple";
const RIPPLE: &str = r#"{"action":"resolved","source":"webpage","evidence":{"source":"webpage","document":"web page","url":"https://www.ricursive.com/ripple","fields":{
"title":{"status":"read","value":"Ripple-65B Preview, a Frontier Open-Weight Model","from":"original","source":"og:title meta tag","url":"https://www.ricursive.com/ripple"},
"author":{"status":"read","value":"{Ricursive Intelligence}","from":"original","source":"the site's name; the page names no author","url":"https://www.ricursive.com/ripple","stand_in":true},
"year":{"status":"read","value":"2026","from":"inferred","source":"dated records before and after its publication"}}}}"#;

const TENCENT: &str = r#"{"action":"failed","query":"https://hy.tencent.ai/research/hy4-preview","reason":"No title found for https://hy.tencent.ai/research/hy4-preview","exit_code":2,"evidence":{"source":"webpage","document":"web page","url":"https://hy.tencent.ai/research/hy4-preview","fields":{
"title":{"status":"not_read","checked":[{"place":"<title> tag","result":"“Tencent Hy”, on a page that shows no text without running scripts","url":"https://hy.tencent.ai/research/hy4-preview"}]},
"author":{"status":"not_read","checked":[{"place":"the site's feed","result":"the site has none at the usual addresses","url":"https://hy.tencent.ai/"}]},
"year":{"status":"not_read","checked":[{"place":"the page's address","result":"no date in it","url":"https://hy.tencent.ai/research/hy4-preview"}],"clues":["2026-08-28: first submitted to Hacker News (https://news.ycombinator.com/item?id=49475015)"]}}}}"#;

fn own(place: Place, bibtex: &str) -> Option<Own> {
    Some(Own { bibtex: bibtex.into(), place })
}

/// Title, author and year as joined, with where the last two came from.
fn facts(own: Option<Own>, bibcite: &str, url: &str) -> [Option<String>; 5] {
    let reading = join(own.as_ref(), &Bibcite::parse(bibcite.as_bytes()), url).unwrap();
    let fields = entry_fields(&reading.bibtex).unwrap();
    let source = |name: &str| reading.sources.get(name).map(|field| field.source.clone());
    let value = |name: &str| fields.get(name).cloned();
    [value("title"), value("author"), value("year"), source("author"), source("year")]
}

/// The two documents whose author or year Lattice's own reading missed: a post
/// whose date only its scripts hold, under a page author that is the lab's
/// name on every page, and a report whose BibTeX its text conversion broke.
#[test]
fn what_lattice_missed_comes_from_bibcite_with_its_source() {
    let page = "@misc{Evaluate,\n  title = {Evaluate with Cross-Entropy? No, Compute Efficiency!},\n  author = {{Goomba AI Lab}},\n  url = {https://goombalab.github.io/blog/2026/compute-efficiency/}\n}";
    let place = Place::Metadata { author_stands_in: false };
    let [title, author, year, author_source, year_source] =
        facts(own(place, page), GOOMBA, GOOMBA_URL);
    assert_eq!(title.as_deref(), Some("Evaluate with Cross-Entropy? No, Compute Efficiency!"));
    assert_eq!((author.as_deref(), year.as_deref()), (Some("Kevin Y. Li"), Some("2026")));
    assert_eq!(author_source.as_deref(), Some("article front matter"));
    assert_eq!(year_source.as_deref(), Some("article front matter"));

    let report = "@misc{maithinking1pdf,\n  title = {MAI-Thinking-1: Building a Hill-Climbing Machine},\n  url = {https://microsoft.ai/pdf/mai-thinking-1.pdf}\n}\n";
    let [_, author, year, source, _] = facts(own(Place::Pdf, report), MAI, MAI_URL);
    assert_eq!(author.as_deref(), Some("{The Microsoft AI Team}"));
    assert_eq!(year.as_deref(), Some("2026"));
    assert_eq!(source.as_deref(), Some("BibTeX printed in the PDF (109 of 109 pages read)"));
}

/// A landing page's own BibTeX names the team; bibcite read the running head
/// in the PDF's properties. The authors' record stays as they wrote it.
#[test]
fn the_documents_own_bibtex_beats_what_bibcite_read() {
    let record = "@misc{mirros2026sspacepdf,\n  author = {{MirroS Team}},\n  month = {September},\n  title = {S-Space: Exploring Spatial Workspace in Multimodal Models},\n  url = {https://mirros.ai/report/s-space.pdf}\n}\n";
    let own = own(Place::Bibtex, record);
    let reading = join(own.as_ref(), &Bibcite::parse(MIRROS.as_bytes()), MIRROS_URL).unwrap();
    // Only the year it leaves out is added.
    assert_eq!(reading.bibtex, record.replace("pdf}\n}", "pdf},\n  year = {2026}\n}"));
    assert_eq!(reading.sources["author"].source, "the document's own BibTeX");
    assert_eq!(reading.sources["year"].quote, "September 7, 2026");
}

/// A byline Lattice reads beats the site's name and a date worked out from
/// other pages; without one, those fill the field and say what they are.
#[test]
fn what_the_document_says_beats_a_site_name_and_an_inferred_date() {
    let title = "Ripple-65B Preview, a Frontier Open-Weight Model";
    let page = |rest: &str| format!("@misc{{Ripple,\n  title = {{{title}}}{rest}\n}}");
    let place = |author_stands_in| Place::Metadata { author_stands_in };
    let read = page(",\n  author = {Ada One},\n  year = {2025}");
    let [_, author, year, ..] = facts(own(place(false), &read), RIPPLE, RIPPLE_URL);
    assert_eq!((author.as_deref(), year.as_deref()), (Some("Ada One"), Some("2025")));

    let stand_in = page(",\n  author = {{Ricursive}}");
    for own in [own(place(true), &stand_in), None] {
        let reading = join(own.as_ref(), &Bibcite::parse(RIPPLE.as_bytes()), RIPPLE_URL).unwrap();
        let (author, year) = (&reading.sources["author"], &reading.sources["year"]);
        assert_eq!(author.value.as_deref(), Some("{Ricursive Intelligence}"));
        assert!(author.stand_in);
        assert_eq!((year.value.as_deref(), year.from.as_str()), (Some("2026"), "inferred"));
    }
}

/// bibcite makes no entry from a page only a browser renders, so the caller
/// renders it; the entry made from that says where bibcite looked for the rest.
#[test]
fn a_page_only_a_browser_renders_is_added_with_its_missing_fields_explained() {
    let tencent = Bibcite::parse(TENCENT.as_bytes());
    assert!(!tencent.is_a_document() && !tencent.is_whole());
    let goomba = Bibcite::parse(GOOMBA.as_bytes());
    assert!(goomba.is_a_document() && goomba.is_whole());
    let ripple = Bibcite::parse(RIPPLE.as_bytes());
    assert!(!ripple.is_a_document(), "a stand-in and an inferred year state nothing");

    let url = "https://hy.tencent.ai/research/hy4-preview";
    assert!(join(None, &tencent, url).is_none());
    let rendered = own(
        Place::Metadata { author_stands_in: false },
        "@misc{Introducing,\n  title = {Introducing Hy4 preview},\n  url = {https://hy.tencent.ai/research/hy4-preview}\n}\n",
    );
    let reading = join(rendered.as_ref(), &tencent, url).unwrap();
    let fields = entry_fields(&reading.bibtex).unwrap();
    assert_eq!(fields.keys().map(String::as_str).collect::<Vec<_>>(), ["title", "url"]);
    // Where it was looked for, and the hint, reach whoever asked.
    let year = &reading.sources["year"];
    assert_eq!(year.value, None);
    assert_eq!(year.checked[0].place, "the page's address");
    assert!(year.clues[0].starts_with("2026-08-28"));
}

/// microsoft.ai answers bibcite with 403 on some networks where Lattice's own
/// download gets the PDF. The year is then not read, which is not to say the
/// document leaves it out.
#[test]
fn a_document_bibcite_was_refused_says_so_for_what_is_missing() {
    let refused = r#"{"action":"failed","query":"https://microsoft.ai/pdf/mai-thinking-1.pdf","reason":"could not read https://microsoft.ai/pdf/mai-thinking-1.pdf: the page answered 403 — cite it with --bibtex, or use its DOI if it has one","exit_code":2}"#;
    let own = own(
        Place::Pdf,
        "@misc{maithinking1pdf,\n  title = {MAI-Thinking-1: Building a Hill-Climbing Machine},\n  author = {{The Microsoft AI Team}},\n  url = {https://microsoft.ai/pdf/mai-thinking-1.pdf}\n}\n",
    );
    let reading = join(own.as_ref(), &Bibcite::parse(refused.as_bytes()), MAI_URL).unwrap();
    let year = &reading.sources["year"];
    assert_eq!(year.value, None);
    assert_eq!(
        year.checked[0].result,
        "could not read https://microsoft.ai/pdf/mai-thinking-1.pdf: the page answered 403"
    );
    assert_eq!(reading.sources["author"].value.as_deref(), Some("{The Microsoft AI Team}"));
    assert_eq!(reading.sources["author"].checked, []);
}

/// A DOI's report has no evidence, and a tool that failed prints none.
#[test]
fn a_report_without_evidence_reads_nothing() {
    let doi = r#"{"action":"resolved","key":"lecun2015deep","source":"crossref","bibtex":"@article{lecun2015deep, title={Deep learning}}"}"#;
    for stdout in [doi, "", "bibcite: command not found"] {
        assert!(Bibcite::parse(stdout.as_bytes()).fields.is_empty(), "{stdout}");
    }
}
