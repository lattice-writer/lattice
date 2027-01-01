//! Requested 2026-12: citing a blog or PDF answers with everything the next
//! step needs, so an Agent that searches poorly can finish the entry too: what
//! was filled and from where, what no source gave, and where the page and the
//! entry disagree. The entry's own values stay.

use super::*;
use crate::papers::test_support::{one_page_pdf, serve_once, serve_routes};
use serde_json::json;

/// A bibcite that answers `get --json` with `evidence`'s fields, as 0.6.13
/// does for a page or PDF, writes supplied BibTeX back as it is, and resolves
/// one DOI to its journal record.
fn reading_bibcite(project: &TestProject, evidence: Value) -> std::path::PathBuf {
    let report = json!({"action": "resolved", "source": "webpage",
        "evidence": {"source": "webpage", "fields": evidence}});
    let answer = project.parent.write("evidence.json", report.to_string());
    let tool = project.parent.join("bibcite");
    write_test_tool(
        &tool,
        &format!(
            r#"#!/bin/sh
set -eu
if [ "$1" = get ]; then
  [ "$2" = --json ] || exit 23
  cat '{answer}'
elif [ "$4" = --bibtex ]; then
  printf '%s\n' "$5" > "$3"
  echo '{{"key": "supplied", "source": "bibtex", "action": "added"}}'
elif [ "$4" = 10.5555/deep-learning ]; then
  printf '@article{{lecun2015deep, title={{Deep learning}}, author={{LeCun, Yann and Bengio, Yoshua and Hinton, Geoffrey}}, journal={{Nature}}, year={{2015}}, doi={{%s}}}}\n' "$4" > "$3"
  echo '{{"key": "lecun2015deep", "source": "crossref", "action": "added"}}'
else
  exit 3
fi
"#,
            answer = answer.display()
        ),
    );
    tool
}

fn cite(root: &Path, query: &str) -> Value {
    let cited = import_reference(
        root,
        query,
        HistoryMode::Defer,
        FullText::Skip,
        &|_| {},
        &AtomicBool::new(false),
    );
    serde_json::to_value(cited.unwrap()).unwrap()
}

/// The page parts of https://goombalab.github.io/blog/2026/compute-efficiency/
/// as served on 2026-12-29: the page author is the lab's name on every page,
/// and the post's own author and date are only in its front matter script.
const GOOMBA_PAGE: &str = r#"<html><head><title> Evaluate with Cross-Entropy? No, Compute Efficiency! | Goomba Lab </title> <meta name="author" content="Goomba AI Lab"></head><body><d-front-matter><script async type="text/json">{"title": "Evaluate with Cross-Entropy? No, Compute Efficiency!", "published": "December 07, 2026", "authors": [{"author": "Kevin Y. Li"}]}</script></d-front-matter><d-title><h1>Evaluate with Cross-Entropy? No, Compute Efficiency!</h1></d-title></body></html>"#;

#[test]
fn citing_a_blog_again_fills_its_year_and_reports_the_other_author() {
    let _lock = tool_lock();
    let path = "/blog/2026/compute-efficiency/";
    let base = serve_routes(vec![(path.into(), 200, GOOMBA_PAGE.into())]);
    let url = format!("{base}{path}");
    let entry = |year: &str| {
        format!("@misc{{labXXXXevaluate,\n  author = {{{{Goomba AI Lab}}}},\n  title = {{Evaluate with Cross-Entropy? No, Compute Efficiency!}},\n  url = {{{url}}},\n  keywords = {{compute}}{year}\n}}\n")
    };
    let project = TestProject::new(&entry(""));
    let read = |value: &str| json!({"status": "read", "value": value, "from": "original", "source": "article front matter"});
    let mut year = read("2026");
    year["quote"] = json!("December 07, 2026");
    let evidence = json!({"title": read("Evaluate with Cross-Entropy? No, Compute Efficiency!"),
        "author": read("Kevin Y. Li"), "year": year});
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, evidence));

    let cited = cite(&project.root, &url);

    assert_eq!(project.bibliography(), entry(",\n  year = {2026}"));
    assert_eq!(cited["citationKey"], "labXXXXevaluate");
    assert_eq!((&cited["filled"], &cited["missing"]), (&json!(["year"]), &json!([])));
    assert_eq!(
        cited["conflicts"],
        json!([{"field": "author", "inFile": "{Goomba AI Lab}", "found": "Kevin Y. Li"}])
    );
    assert_eq!(cited["fields"]["year"]["source"], "article front matter");
    assert_eq!(cited["fields"]["year"]["quote"], "December 07, 2026");
    let step = cited["nextStep"].as_str().unwrap();
    assert!(step.contains("keeps its own author") && step.contains("let them choose"), "{step}");
    let note = cited["note"].as_str().unwrap();
    assert!(note.contains("added year.") && note.contains("differs in author;"), "{note}");
}

/// The step the answer names is one the Agent can take: BibTeX with the same
/// title and address completes the entry instead of adding a second one.
#[test]
fn what_no_source_gave_is_named_and_completed_by_the_step_it_suggests() {
    let _lock = tool_lock();
    let title = "Notes on Learning Open Frontier Pre-training";
    let page = format!("<html><head><meta property='og:title' content='{title}'></head><body><h1>{title}</h1></body></html>");
    let base = serve_routes(vec![("/blog/notes".into(), 200, page.into())]);
    let url = format!("{base}/blog/notes");
    let project = TestProject::new("");
    let unread = json!({"status": "not_read", "checked": [{"place": "the site's feed", "result": "does not list this document"}]});
    let evidence = json!({"title": {"value": title, "from": "original", "source": "og:title meta tag"},
        "author": unread, "year": unread});
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, evidence));

    let cited = cite(&project.root, &url);
    assert_eq!(cited["missing"], json!(["author", "year"]));
    assert_eq!(cited["fields"]["author"]["checked"][0]["place"], "the site's feed");
    let step = cited["nextStep"].as_str().unwrap();
    assert!(step.contains("No source gave the author and year"), "{step}");
    assert!(step.contains("cite again with BibTeX that has this title, this url"), "{step}");
    let entry = project::parse_bibliography(&project.bibliography()).remove(0);
    assert_eq!((entry.authors.as_str(), entry.year.as_str()), ("", ""));

    let found = format!("@misc{{wang2026notes, title={{{title}}}, author={{Keyu Wang}}, year={{2026}}, url={{{url}}}}}");
    let completed = cite(&project.root, &found);
    assert_eq!(completed["citationKey"], cited["citationKey"]);
    assert_eq!(completed["filled"], json!(["author", "year"]));
    assert_eq!((&completed["missing"], &completed["conflicts"]), (&json!([]), &json!([])));
    assert_eq!(completed["fields"]["author"]["from"], "given");
    assert_eq!(completed["nextStep"], Value::Null);
    let entries = project::parse_bibliography(&project.bibliography());
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].authors.as_str(), entries[0].year.as_str()), ("Keyu Wang", "2026"));

    // An address two works share, such as a proceedings page, joins neither.
    let other = found.replace(title, "Another Post Listed There").replace("wang2026", "other2026");
    let other = cite(&project.root, &other);
    assert_ne!(other["citationKey"], cited["citationKey"]);
    assert_eq!(project::parse_bibliography(&project.bibliography()).len(), 2);
}

/// bibcite reads a publication's page as a web page too; its DOI has the
/// journal record, which is the better citation.
#[test]
fn a_publications_page_is_cited_by_its_doi() {
    let _lock = tool_lock();
    let page = "<html><head><title>Deep learning | Nature</title><meta name='citation_title' content='Deep learning'><meta name='citation_doi' content='doi:10.5555/deep-learning'></head><body><h1>Deep learning</h1></body></html>";
    let base = serve_routes(vec![("/articles/deep-learning".into(), 200, page.into())]);
    let project = TestProject::new("");
    let evidence = json!({"title": {"value": "Deep learning", "from": "original"}});
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, evidence));

    let cited = cite(&project.root, &format!("{base}/articles/deep-learning"));
    assert_eq!(cited["citationKey"], "lecun2015deep");
    assert!(project.bibliography().contains("Nature"), "{}", project.bibliography());
    // The record is the publication's: nothing was read off the page.
    assert_eq!(cited.get("fields"), None);
}

/// The text of a PDF may scramble the BibTeX it prints; bibcite reads it from
/// the file. What the writer changes afterwards stays, and is reported.
#[test]
fn a_pdf_gets_the_author_bibcite_read_and_keeps_the_writers_year() {
    let _lock = tool_lock();
    let (url, server) = serve_once(one_page_pdf());
    let project = TestProject::new("");
    let printed = |value: &str| json!({"value": value, "from": "original", "source": "BibTeX printed in the PDF"});
    let evidence = json!({"title": printed("Direct PDF Study"),
        "author": printed("{The Microsoft AI Team}"), "year": printed("2026")});
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, evidence));

    let imported = serde_json::to_value(import(&project.root, &url).unwrap()).unwrap();
    server.join().unwrap();
    let entry = project::parse_bibliography(&project.bibliography()).remove(0);
    assert_eq!((entry.authors.as_str(), entry.year.as_str()), ("The Microsoft AI Team", "2026"));
    assert_eq!(imported["fields"]["author"]["source"], "BibTeX printed in the PDF");
    assert_eq!(imported["missing"], json!([]));

    let edited = project.bibliography().replace("2026", "2025");
    project.write("references.bib", &edited);
    let again = serde_json::to_value(import(&project.root, &url).unwrap()).unwrap();
    assert_eq!(project.bibliography(), edited);
    assert_eq!(again["conflicts"], json!([{"field": "year", "inFile": "2025", "found": "2026"}]));
}

/// A publisher's page is cited by its DOI's record, which has no page report:
/// the writer's notice still needs how the entry already cited differs, also
/// when the import refuses the record for it. The Agent's answer is unchanged.
#[test]
fn a_doi_cited_page_already_in_the_bibliography_says_how_its_entry_differs() {
    let _lock = tool_lock();
    let page = "<html><head><title>Deep learning | Nature</title><meta name='citation_doi' content='doi:10.5555/deep-learning'></head><body></body></html>";
    let base = serve_routes(vec![("/articles/deep-learning".into(), 200, page.into())]);
    let url = format!("{base}/articles/deep-learning");
    let project = TestProject::new("");
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, json!({})));

    for (title, year, refused, differs) in [
        ("Deep learning", "2015", false, vec![]),
        ("Deep learning", "2014", false, vec!["year"]),
        ("Shallow learning", "2015", true, vec!["title"]),
    ] {
        let entry = format!("@article{{mine, title={{{title}}}, author={{LeCun, Yann and Bengio, Yoshua and Hinton, Geoffrey}}, journal={{Nature}}, year={{{year}}}, doi={{10.5555/deep-learning}}}}\n");
        project.write("references.bib", &entry);
        let (result, held) = import_reference_with_held(
            &project.root,
            &url,
            HistoryMode::Defer,
            FullText::Skip,
            &|_| {},
            &AtomicBool::new(false),
        );
        assert_eq!(result.is_err(), refused, "{title} {year}");
        if let Ok(result) = result {
            assert!(result.already_imported && result.report.is_none());
        }
        let held = held.expect("the entry already cited");
        assert_eq!(held.key, "mine");
        let fields: Vec<_> = held.report.conflicts.iter().map(|it| it.field.as_str()).collect();
        assert_eq!(fields, differs, "{title} {year}");
        assert_eq!(project.bibliography(), entry);
    }
}

/// An entry may hold only the publisher's link: the DOI's record then shares no
/// identifier with it, and may state the title, author or year differently.
#[test]
fn a_link_an_entry_holds_without_its_doi_is_not_cited_a_second_time() {
    let _lock = tool_lock();
    let page = "<html><head><title>Deep learning | Nature</title><meta name='citation_doi' content='doi:10.5555/deep-learning'></head><body></body></html>";
    let base = serve_routes(vec![("/articles/deep-learning".into(), 200, page.into())]);
    let url = format!("{base}/articles/deep-learning");
    let project = TestProject::new("");
    let _bibcite = ToolOverride::set(&commands::BIBCITE, &reading_bibcite(&project, json!({})));
    let lecun = "LeCun, Yann and Bengio, Yoshua and Hinton, Geoffrey";
    let entry = |key: &str, title: &str, author: &str, year: &str, rest: &str| {
        format!(
            "@article{{{key}, title={{{title}}}, author={{{author}}}, year={{{year}}}, {rest}}}\n"
        )
    };
    let add = || {
        import_reference_with_held(
            &project.root,
            &url,
            HistoryMode::Defer,
            FullText::Skip,
            &|_| {},
            &AtomicBool::new(false),
        )
    };
    // An entry without a venue reads as a preprint, which a year apart already joins.
    let linked = format!("journal={{Nature}}, url={{{url}/}}");

    for (title, author, year, differs) in [
        ("Deep learning", lecun, "2014", "year"),
        ("Deep learning", "Hinton, Geoffrey", "2015", "author"),
        ("Shallow learning", lecun, "2015", "title"),
    ] {
        let held_entry = entry("mine", title, author, year, &linked);
        project.write("references.bib", &held_entry);
        let (result, held) = add();
        let result = result.unwrap();
        assert!(result.already_imported, "{differs}");
        assert_eq!(result.citation_key.as_deref(), Some("mine"));
        let held = held.expect("the entry already cited");
        let fields: Vec<_> = held.report.conflicts.iter().map(|it| it.field.as_str()).collect();
        assert_eq!(fields, [differs]);
        assert_eq!(project.bibliography(), held_entry);
    }

    // A link that is only alike, one two works share, and one whose entry
    // names another DOI do not identify the work.
    let other = |key: &str, rest: &str| entry(key, "Another Study", "Doe, Jane", "2001", rest);
    for bibliography in [
        other("near", &format!("url={{{url}-2}}")),
        other("query", &format!("url={{{url}?part=2}}")),
        other("one", &linked) + &other("two", &linked),
        other("identified", &format!("{linked}, doi={{10.5555/another}}")),
    ] {
        project.write("references.bib", &bibliography);
        let result = add().0.unwrap();
        assert!(!result.already_imported, "{bibliography}");
        assert_eq!(result.citation_key.as_deref(), Some("lecun2015deep"), "{bibliography}");
    }
}
