use super::*;
use crate::papers::bundle::fetch_web_bundle;
use crate::papers::library::read_paper;
#[cfg(unix)]
use crate::papers::test_support::{fake_raw_bibcite, tool_lock, ToolOverride};
use crate::papers::test_support::{serve_once, TestProject};
use crate::papers::web_fetch::{Download, DownloadError};
#[cfg(unix)]
use crate::test_support::TempDir;
use std::path::Path;

const SUPPLIED_BLOG: &str = "@misc{mirros2026sspace,\n title={S-Space: Exploring Spatial Workspace in Multimodal Models},\n author={{MirroS Team}},\n year={2026},\n month={September},\n url={https://mirros.ai/blog/s-space},\n note={Blog post}\n}";

fn webpage_bibtex(html: &str, url: &str) -> Option<String> {
    own_reading(html, url).map(|own| own.bibtex)
}

/// The citation of a PDF whose first page gave no byline.
fn unread_pdf_citation(markdown: &str, title: &str, author: Option<&str>, url: &str) -> String {
    pdf_citation_bibtex(markdown, title, author, url, &Byline::default()).bibtex
}

#[test]
fn alphaxiv_citation_keeps_fields_and_supplies_a_stable_identity_and_missing_year() {
    let mut paper = crate::alphaxiv::Paper {
        version_id: "version-id".into(),
        universal_id: "2609.report".into(),
        title: "A Report".into(),
        citation_bibtex: Some("@misc{report, title={A Report}, author={{Research Team}}, url={https://example.org/announcement}, note={Keep {nested} braces}}".into()),
        publication_date: Some(1789948800000),
    };
    let raw = alphaxiv_bibtex(&paper).unwrap();
    let entry = project::parse_bibliography(&raw).remove(0);
    assert_eq!(entry.url.as_deref(), Some("https://www.alphaxiv.org/abs/2609.report"));
    assert_eq!(entry.year, "2026");
    assert!(raw.contains("note = {Keep {nested} braces}"));
    paper.title = "A different report".into();
    assert!(alphaxiv_bibtex(&paper).is_err());
}

#[test]
fn supplied_keys_follow_bibcite_arxiv_policy() {
    for (author, year, title, expected) in [
        (
            "Ashish Vaswani and Noam Shazeer",
            "2017",
            "Attention Is All You Need",
            "vaswani2017attention",
        ),
        (
            "García, María AND Other, Author",
            "2025",
            "The Éléphant in the Room",
            "garcia2025elephant",
        ),
        (
            "{Thinking Machines Lab}",
            "2026",
            "Introducing Inkling-Small",
            "thinkingmachineslab2026introducing",
        ),
        // Reported 2026-12: World Labs is one name, not Labs, World.
        ("{World Labs}", "2026", "Atlas", "worldlabs2026atlas"),
        // Asked 2026-12: arXiv:2607.18966 lost the ø of its first author.
        (
            "Højmark, Axel and Scheurer, Jérémy",
            "2026",
            "Measuring Reward-Seeking via Contrastive Belief Updates",
            "hojmark2026measuring",
        ),
        ("", "2026", "GLM-5.3: Frontier Coding", "anonymous2026glm53"),
        ("", "", "The and a", "anonymousXXXXthe"),
        ("李", "2024", "研究", "anon2024paper"),
    ] {
        let raw = format!(
            "@misc{{publisherKey,author={{{author}}},year={{{year}}},title={{{title}}}}}\n"
        );
        assert_eq!(supplied_citation_key(&raw), expected);
    }
}

#[test]
fn supplied_bibtex_prefers_the_page_itself_not_its_references_or_scripts() {
    let html = format!("<title>Publisher title</title><script><pre>@misc{{noise,title={{Wrong}},url={{https://mirros.ai/blog/s-space}}}}</pre></script><pre>@article{{other,title={{Other work}},url={{https://example.org/other}}}}</pre><pre><code>{SUPPLIED_BLOG}</code></pre>");
    let raw = supplied_web_bibtex(&html, "https://mirros.ai/blog/s-space#citation").unwrap();
    assert_eq!(raw, SUPPLIED_BLOG);
    let conflict = format!("{html}<code>{}</code>", SUPPLIED_BLOG.replace("2026", "2025"));
    assert!(supplied_web_bibtex(&conflict, "https://mirros.ai/blog/s-space").is_none());
    let highlighted = "<title>A &amp; B</title><pre><code><span>@misc</span>{a,title={A &amp; B},author={{A Team}}}</code></pre>";
    assert_eq!(
        supplied_web_bibtex(highlighted, "https://example.org/a").as_deref(),
        Some("@misc{a,title={A & B},author={{A Team}}}")
    );
    let broken = "<code>@misc{broken,title={Missing braces";
    assert!(supplied_web_bibtex(broken, "https://example.org/").is_none());
}

#[test]
fn a_cvf_paper_page_supplies_its_proceedings_record() {
    // The record Check citations reads from the same page (`.bibref`).
    let html = "<title>CVPR 2026 Open Access Repository</title><meta name=\"citation_title\" content=\"ROSE: Rotate Your Large Language Model to See\"><div class=\"bibref pre-white-space\">@InProceedings{Yue_2026_CVPR,<br>    author = {Yue, Tongtian and Gao, Xuange},<br>    title = {ROSE: Rotate Your Large Language Model to See},<br>    booktitle = {Proceedings of the IEEE/CVF Conference on Computer Vision and Pattern Recognition (CVPR)},<br>    month = {June},<br>    year = {2026},<br>    pages = {19265-19275}<br>}</div>";
    let url = "https://openaccess.thecvf.com/content/CVPR2026/html/Yue_ROSE_CVPR_2026_paper.html";
    let raw = webpage_bibtex(html, url).expect("the .bibref record");
    assert!(
        raw.starts_with("@InProceedings{Yue_2026_CVPR") && raw.contains("pages = {19265-19275}"),
        "{raw}"
    );
}

#[test]
fn supplied_web_citations_handle_html_spaces_and_note_urls() {
    let html = "<title>Atlas: A World Model | World Labs</title><pre><code>@article{atlas,<br>&nbsp;author={World Labs Team},<br>\u{202f}title={Atlas: A World Model},<br> year={2026}, note={https://www.worldlabs.ai/blog/atlas}}</code></pre>";
    let raw = supplied_web_bibtex(html, "https://www.worldlabs.ai/blog/atlas#citation")
        .expect("a matching note URL identifies the official citation despite the site suffix");
    assert!(!raw.contains(['\u{a0}', '\u{202f}']));
    assert!(raw.contains("author={World Labs Team}"));
    let raw = supplied_bibtex_with_source(raw, "https://www.worldlabs.ai/blog/atlas");
    assert!(raw.contains("url = {https://www.worldlabs.ai/blog/atlas}"));
    assert!(raw.contains("note={https://www.worldlabs.ai/blog/atlas}"));
    // A cited reference must not become the page's citation merely because
    // its title matches; an explicit conflicting source takes precedence.
    let other = "<title>Atlas: A World Model</title><pre>@article{other,title={Atlas: A World Model},note={https://example.org/other}}</pre>";
    assert!(supplied_web_bibtex(other, "https://www.worldlabs.ai/blog/atlas").is_none());
    let conflict = html.replace("year={2026}", "url={https://example.org/other},year={2026}");
    assert!(supplied_web_bibtex(&conflict, "https://www.worldlabs.ai/blog/atlas").is_none());
}

#[test]
fn webpage_citation_reads_official_nested_div_before_metadata() {
    let url = "https://generalistai.com/blog/gen-1.5";
    let html = "<meta property='og:title' content='Wrong site suffix'><div class='citation monospace'>@article&lbrace;generalist2026gen15,<br><span>author={Generalist Team},title={<span>GEN-1.5</span>: One-Shot Learners},year={2026},note={https://generalistai.com/blog/gen-1.5},</span><br>&rbrace;</div>";
    let bib = webpage_bibtex(html, url).unwrap();
    assert!(bib.starts_with("@article{generalist2026gen15,"));
    assert!(bib.contains("title={GEN-1.5: One-Shot Learners}"));
    assert!(bib.contains("url = {https://generalistai.com/blog/gen-1.5}"));
}

#[cfg(unix)]
#[test]
fn supplied_citations_keep_existing_keys_and_do_not_merge_report_with_blog() {
    let _lock = tool_lock();
    let tools = TempDir::new("papers");
    let _bibcite = ToolOverride::set(&crate::commands::BIBCITE, &fake_raw_bibcite(&tools));
    let (fresh, key, _) = merge_supplied_bibtex(Path::new(""), "", SUPPLIED_BLOG).unwrap();
    assert_eq!(key, "mirrosteam2026sspace");
    assert_eq!(fresh.trim(), SUPPLIED_BLOG.replacen("mirros2026sspace", "mirrosteam2026sspace", 1));
    let (unchanged, key, exists) =
        merge_supplied_bibtex(Path::new(""), SUPPLIED_BLOG, SUPPLIED_BLOG).unwrap();
    assert!(exists);
    assert_eq!(key, "mirros2026sspace");
    // A re-import with nothing new leaves the entry exactly as written.
    assert_eq!(unchanged, SUPPLIED_BLOG);
    let before = "@misc{mirrosteam2026sspace,title={S-Space: Exploring Spatial Workspace in Multimodal Models},url={https://mirros.ai/report/s-space.pdf}}\n";
    let (added, key, existing) =
        merge_supplied_bibtex(Path::new(""), before, SUPPLIED_BLOG).unwrap();
    assert!(!existing);
    assert_eq!(key, "mirrosteam2026sspace-2");
    assert!(added.starts_with(before));
    assert_eq!(project::parse_bibliography(&added).len(), 2);
    assert!(added.contains("author={{MirroS Team}}"));
    assert!(added.contains("note={Blog post}"));
    let (_, key, existing) = merge_supplied_bibtex(Path::new(""), &added, SUPPLIED_BLOG).unwrap();
    assert!(existing);
    assert_eq!(key, "mirrosteam2026sspace-2");
    let old = "@misc{keepMyKey,title={Old},author={{User Team}},year={2024},url={https://example.org/a.pdf},note={Imported from PDF; bibliographic metadata needs review},keywords={keep this}}";
    let raw = "@misc{newKey,title={New},url={https://example.org/a.pdf}}";
    let (repaired, key, existing) = merge_supplied_bibtex(Path::new(""), old, raw).unwrap();
    assert!(existing);
    assert_eq!(key, "keepMyKey");
    // Only the note Lattice itself once printed goes.
    assert_eq!(
        repaired,
        old.replace(",note={Imported from PDF; bibliographic metadata needs review}", "")
    );
    let old = "@misc{keep,title={Study},url={https://example.org/macro},month=jul,journal=publisher,howpublished=\"Blog\"}";
    let update = "@misc{new,title={Study},url={https://example.org/macro},year={2026}}";
    let (merged, key, _) = merge_supplied_bibtex(Path::new(""), old, update).unwrap();
    assert_eq!(key, "keep");
    assert_eq!(merged, old.replace("\"Blog\"}", "\"Blog\",year={2026}}"));
}

#[test]
fn pdf_citation_borrows_official_fields_but_keeps_the_pdf_source() {
    let title = "S-Space: Exploring Spatial Workspace in Multimodal Models";
    let page = format!(
        "<title>{title}</title><pre>{}</pre>",
        SUPPLIED_BLOG.replace("url={https://mirros.ai/blog/s-space},", "")
    );
    let (page_url, server) = serve_once(page.into_bytes());
    let pdf_url =
        reqwest::Url::parse(&page_url).unwrap().join("/original.pdf").unwrap().to_string();
    let raw = pdf_citation_bibtex(
        &format!("# {title}\n\nDate:September 7, 2026 Website:[{page_url}]({page_url}) Code:https://example.org/code\n"),
        title,
        None,
        &pdf_url,
        &Byline::default(),
    )
    .bibtex;
    server.join().unwrap();
    for expected in [
        "author = {{MirroS Team}}",
        "year = {2026}",
        "month = {September}",
        &format!("url = {{{pdf_url}}}"),
    ] {
        assert!(raw.contains(expected), "{expected}: {raw}");
    }
    assert!(!raw.contains("Blog post"));
    let plain = "https://example.org/plain.pdf";
    let fallback =
        unread_pdf_citation("# Plain PDF\n\nNo supplied citation.", "Plain PDF", None, plain);
    assert!(fallback.contains("url = {https://example.org/plain.pdf}"));
    assert!(!fallback.contains("note"));
    assert!(!fallback.contains("year"));
    assert!(!fallback.contains("author"));
    // The PDF's own author field stands in when nothing supplies a citation.
    let informed =
        unread_pdf_citation("# Plain PDF", "Plain PDF", Some("Ada Lovelace; Alan Turing"), plain);
    assert!(informed.contains("author = {Ada Lovelace and Alan Turing}"), "{informed}");
    let embedded = unread_pdf_citation(
        "@misc{official,title={Plain PDF},author={{Example Team}},year={2025}}",
        "Plain PDF",
        None,
        plain,
    );
    assert!(embedded.contains("url = {https://example.org/plain.pdf}"));
    assert!(embedded.contains("author={{Example Team}}"));
    assert!(embedded.contains("year={2025}"));
}

fn served(html: &str, url: &str) -> Result<Download, DownloadError> {
    Ok(Download { html: html.into(), url: url.into() })
}

fn refused(message: &str) -> Result<Download, DownloadError> {
    Err(DownloadError { message: message.into(), offline: false })
}

fn read(citation: Result<PageCitation, String>) -> WebCitation {
    match citation {
        Ok(PageCitation::Read(citation)) => citation,
        Ok(PageCitation::Doi(doi)) => panic!("read as the page of {doi:?}"),
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn webpage_citation_resolver_uses_rendered_metadata_and_reuses_capture() {
    let url = "https://example.org/js-page";
    let html = "<meta property='og:title' content='Rendered study'><meta name='authors' content='Ada One,Bea Two'><meta property='article:published_time' content='2026-09-02'>";
    let markdown =
        "# Rendered study\n\n".to_string() + &"Actual captured research content. ".repeat(15);
    let unread = Bibcite::default;
    let app_shell = served("<div id='root'></div>", url);
    // What bibcite reads in the page as served: the site's name, and no date.
    let of_the_shell = || {
        let report = r#"{"evidence": {"source": "webpage", "fields": {"title": {"value": "Example Lab", "from": "original"}, "doi": {"checked": [{"place": "the page's metadata", "result": "none"}]}}}}"#;
        Bibcite::parse(report.as_bytes())
    };
    let result = read(resolve_web_citation_with(url, app_shell, of_the_shell, |requested| {
        assert_eq!(requested, url);
        Ok(ScrapedPage {
            html: html.into(),
            title: Some("Rendered study".into()),
            markdown: markdown.clone(),
        })
    }));
    assert!(result.reading.bibtex.contains("Rendered study"), "{}", result.reading.bibtex);
    assert_eq!(result.reading.sources["doi"].checked[0].place, "the page's metadata");
    assert!(result.reading.bibtex.contains("Ada One and Bea Two"));
    assert!(result.reading.bibtex.contains("year = {2026}"));
    let project = TestProject::new("");
    let root = &project.root;
    let fetched = fetch_web_bundle(root, url, result.had, &AtomicBool::new(false)).unwrap();
    assert!(read_paper(root, &fetched.arxiv_id)
        .unwrap()
        .contains("Actual captured research content."));
    // No supplied page is necessary on the second visit, and no network
    // scrape occurs: the first render already populated the complete cache.
    assert!(
        crate::papers::fetch_web_reference(root, url, &std::sync::atomic::AtomicBool::new(false))
            .unwrap()
            .reused
    );

    let static_page = resolve_web_citation_with(url, served(html, url), unread, |_| {
        panic!("static metadata must not spend a scrape")
    });
    assert!(read(static_page).had.rendered.is_none());
    let failure = resolve_web_citation_with(url, refused("HTTP 567"), unread, |_| {
        Err("blocked after rendering".into())
    })
    .err()
    .unwrap();
    assert!(failure.contains("HTTP 567"));
    assert!(failure.contains("blocked after rendering"));
    let doi_page = "<meta name='citation_doi' content='doi:10.1038/nature14539'><title>Deep learning | Nature</title>";
    let doi = resolve_web_citation_with(url, served(doi_page, url), unread, |_| {
        panic!("DOI resolution must not scrape")
    });
    let Ok(PageCitation::Doi(Some(doi))) = doi else { panic!("a publication's page") };
    assert_eq!(doi, "10.1038/nature14539");
}

#[test]
#[ignore = "requires network access and bibcite"]
fn supplied_blog_live_s_space() {
    let raw = fetch_supplied_web_bibtex("https://mirros.ai/blog/s-space").unwrap();
    let (bib, key, _) = merge_supplied_bibtex(Path::new(""), "", &raw).unwrap();
    let entry = project::parse_bibliography(&bib).remove(0);
    assert_eq!(key, "mirrosteam2026sspace");
    assert_eq!(entry.authors, "MirroS Team");
    assert_eq!(entry.year, "2026");
    assert!(bib.contains("September"));
    assert!(bib.contains("Blog post"));
    assert_eq!(entry.url.as_deref(), Some("https://mirros.ai/blog/s-space"));
    eprintln!("{bib}");
}

#[test]
#[ignore = "requires network access and bibcite"]
fn supplied_web_citations_live_workspace_and_atlas() {
    for (url, key, journal, author) in [
        (
            "https://transformer-circuits.pub/2026/workspace/index.html",
            "gurnee2026verbalizable",
            "Transformer Circuits Thread",
            "Gurnee, Wes",
        ),
        (
            "https://www.worldlabs.ai/blog/atlas",
            "worldlabsteam2026atlas",
            "World Labs Blog",
            "World Labs Team",
        ),
    ] {
        let raw = fetch_supplied_web_bibtex(url).expect(url);
        let (bib, actual_key, _) = merge_supplied_bibtex(Path::new(""), "", &raw).expect(url);
        let entry = project::parse_bibliography(&bib).remove(0);
        assert_eq!(actual_key, key);
        assert!(bib.starts_with("\n@article{"), "{bib}");
        assert!(bib.contains(author), "{bib}");
        assert!(bib.contains(journal), "{bib}");
        assert_eq!(entry.year, "2026");
        assert_eq!(entry.url.as_deref(), Some(url));
        eprintln!("{bib}");
    }
}

#[test]
#[ignore = "requires network access and bibcite; set LATTICE_TEST_CITATION_URL"]
fn webpage_citation_live_requested_url() {
    let url = std::env::var("LATTICE_TEST_CITATION_URL").unwrap();
    let result = read(resolve_web_citation(&url, &AtomicBool::new(false)));
    let (bib, _, _) = merge_supplied_bibtex(Path::new(""), "", &result.reading.bibtex).unwrap();
    eprintln!("{bib}");
    if std::env::var_os("LATTICE_TEST_FULL_WEB_IMPORT").is_some() {
        let project = TestProject::new("");
        let fetched =
            fetch_web_bundle(&project.root, &url, result.had, &AtomicBool::new(false)).unwrap();
        let markdown = read_paper(&project.root, &fetched.arxiv_id).unwrap();
        assert!(markdown.len() > 1000, "captured article is unexpectedly short");
        assert!(
            crate::papers::fetch_web_reference(
                &project.root,
                &url,
                &std::sync::atomic::AtomicBool::new(false)
            )
            .unwrap()
            .reused
        );
        eprintln!("Captured {} bytes of Markdown; repeat import reused cache.", markdown.len());
    }
    assert_eq!(project::parse_bibliography(&bib).remove(0).url.as_deref(), Some(url.as_str()));
}

/// The citation parts of https://worldlabs.ai/blog/atlas-paper as served on
/// 2026-12-28: a `<title>` with the site's name, only `og:title`, and the same
/// record twice in two layouts. The author list is cut short.
const ATLAS_PAGE: &str = r#"<title>Atlas: Autoregressive View Synthesis from Reconstruction to Generation | World Labs</title>
<meta property="og:title" content="Atlas: Autoregressive View Synthesis from Reconstruction to Generation"/>
<pre><code>@article{atlasteam2026atlas,
  title   = {Atlas: Autoregressive View Synthesis from Reconstruction to Generation},
  author  = {{Atlas Team} and Keunhong Park and Justin Johnson and Ben Mildenhall and
             Li Fei-Fei},
  journal = {arXiv preprint arXiv:2612.12474},
  year    = {2026}
}</code></pre><pre class="sr-only">@article{atlasteam2026atlas,
  title   = {Atlas: Autoregressive View Synthesis from Reconstruction to Generation},
  author  = {{Atlas Team} and Keunhong Park and Justin Johnson and Ben Mildenhall and Li Fei-Fei},
  journal = {arXiv preprint arXiv:2612.12474},
  year    = {2026}
}</pre>"#;
const ATLAS_URL: &str = "https://worldlabs.ai/blog/atlas-paper";
#[cfg(unix)]
const ATLAS_TITLE: &str = "Atlas: Autoregressive View Synthesis from Reconstruction to Generation";

/// Reported 2026-12: a page's own citation comes before one built from its
/// metadata ("优先用页面自带的引用信息").
#[test]
fn a_page_title_with_the_site_name_still_finds_its_own_record() {
    let raw = webpage_bibtex(ATLAS_PAGE, ATLAS_URL).unwrap();
    assert!(raw.starts_with("@article{atlasteam2026atlas,"), "{raw}");
    assert!(raw.contains("Li Fei-Fei") && raw.contains("arXiv:2612.12474"), "{raw}");
    assert!(raw.contains(&format!("url = {{{ATLAS_URL}}}")), "{raw}");
}

/// Reported 2026-12: citing a page again completes the entry it already has,
/// without a second entry and without changing the key in use ("对已有的错误
/// 条目再加一次会补全它，不多出重复的一条"). Bounded: each name order, each way
/// Lattice 0.40.1 or a writer left an entry, with and without the project's
/// record of where it came from.
#[cfg(unix)]
#[test]
fn citing_a_page_again_completes_its_entry_and_never_adds_a_second() {
    use crate::citation_format::{tests::with_format, CitationFormat, NameOrder};
    let _lock = tool_lock();
    let tools = TempDir::new("papers");
    let _bibcite = ToolOverride::set(&crate::commands::BIBCITE, &fake_raw_bibcite(&tools));
    let atlas = webpage_bibtex(ATLAS_PAGE, ATLAS_URL).unwrap();
    let neo_url = "https://neocognition.io/blog/apprentice-bench";
    let neo = format!("@misc{{neocognition2026apprenticebench,\n  author = {{{{NeoCognition}}}},\n  title = {{{{ApprenticeBench}}}},\n  year = {{2026}},\n  month = sep,\n  howpublished = {{NeoCognition blog}},\n  url = {{{neo_url}}}\n}}");
    // (entry in the file, key it must keep, page record, url, title, author after).
    // The site's name an earlier read left as the author may be the writer's
    // choice by now: it stays, and the cite reports the page's authors.
    let cases = [
        (
            format!("@misc{{labs2026atlas,\n  author = {{World Labs}},\n  title = {{{ATLAS_TITLE}}},\n  year = {{2026}},\n}}"),
            "labs2026atlas", &atlas, ATLAS_URL, ATLAS_TITLE, "author = {World Labs}",
        ),
        (
            format!("@misc{{labs2026atlas,\n  author = {{Labs, World}},\n  title = {{{ATLAS_TITLE}}},\n  year = {{2026}},\n}}"),
            "labs2026atlas", &atlas, ATLAS_URL, ATLAS_TITLE, "author = {Labs, World}",
        ),
        (
            // As added now: an arXiv work, so the Common setting drops its url.
            format!("@article{{atlasteam2026atlas,\n  author = {{{{Atlas Team}} and Park, Keunhong and Johnson, Justin and Mildenhall, Ben and Fei-Fei, Li}},\n  journal = {{arXiv preprint arXiv:2612.12474}},\n  title = {{{ATLAS_TITLE}}},\n  year = {{2026}},\n}}"),
            "atlasteam2026atlas", &atlas, ATLAS_URL, ATLAS_TITLE, "{Atlas Team}",
        ),
        (
            "@misc{neocognition2026apprenticebench,\n  author = {NeoCognition},\n  howpublished = {NeoCognition blog},\n  month = sep,\n  title = {ApprenticeBench},\n  year = {2026},\n}".to_string(),
            "neocognition2026apprenticebench", &neo, neo_url, "ApprenticeBench", "{{NeoCognition}}",
        ),
    ];
    for name_order in [NameOrder::LastFirst, NameOrder::FirstLast, NameOrder::AsWritten] {
        for (old, key, page, url, title, author) in &cases {
            for remembered in [false, true] {
                let project = TestProject::new("");
                if remembered {
                    let source = crate::papers::sources::Source {
                        title: title.to_string(),
                        arxiv_id: None,
                        url: Some(url.to_string()),
                    };
                    crate::papers::sources::remember(
                        &project.root,
                        vec![(key.to_string(), source)],
                    );
                }
                let format = CitationFormat { name_order, ..Default::default() };
                with_format(format, || {
                    let case = format!("{name_order:?} remembered={remembered}: {old}");
                    let (once, used, existed) =
                        merge_supplied_bibtex(&project.root, old, page).unwrap();
                    assert!(existed && used == *key, "{case}\n{once}");
                    assert_eq!(project::parse_bibliography(&once).len(), 1, "{case}\n{once}");
                    // Found by its arXiv number with no record of the url, it
                    // is already whole and stays as written.
                    if !remembered && old.contains("arXiv:") {
                        assert_eq!(&once, old, "{case}");
                    } else {
                        assert!(once.contains(*url) && once.contains(*author), "{case}\n{once}");
                    }
                    let (twice, used, existed) =
                        merge_supplied_bibtex(&project.root, &once, page).unwrap();
                    assert!(existed && used == *key, "{case}\n{twice}");
                    assert_eq!(twice, once, "{case}");
                });
            }
        }
    }
    // The same title from another publisher or year is another work.
    let other = "@misc{elsewhere,\n  author = {Other Lab},\n  title = {ApprenticeBench},\n  year = {2026},\n}\n";
    for before in
        [other.to_string(), other.replace("Other Lab", "NeoCognition").replace("2026", "2025")]
    {
        let (added, _, existed) = merge_supplied_bibtex(Path::new(""), &before, &neo).unwrap();
        assert!(!existed, "{added}");
        assert!(added.starts_with(&before));
    }
}

/// Required by users whose notes cite these keys: completing an entry keeps the key
/// the notes already use, "XXXX" and all. A web PDF added by 0.40.1 has no url
/// and no recorded source; only the folder of its text says where it came from.
#[cfg(unix)]
#[test]
fn a_pdf_entry_without_a_link_is_completed_from_its_saved_text() {
    let _lock = tool_lock();
    let tools = TempDir::new("papers");
    let _bibcite = ToolOverride::set(&crate::commands::BIBCITE, &fake_raw_bibcite(&tools));
    let url = "https://www.sophielwang.com/prh-debates.pdf";
    let title = "Debates of the Platonic Representation Hypothesis";
    let project = TestProject::new("");
    let dir = format!(".research/papers/{}", crate::papers::bundle::web_reference_id(url));
    project.write(
        &format!("{dir}/metadata.json"),
        &format!(
            r#"{{"arxivId":"web","requestedArxivId":"web","title":"{title}","schemaVersion":8,"complete":true,"sourceUrl":"{url}","citationKey":"anonymousXXXXdebates"}}"#
        ),
    );
    let before = format!("@misc{{anonymousXXXXdebates,\n  title = {{{title}}},\n}}\n");
    let again = unread_pdf_citation("# Debates", title, None, url);
    let (after, key, existed) = merge_supplied_bibtex(&project.root, &before, &again).unwrap();
    assert!(existed && key == "anonymousXXXXdebates", "{after}");
    let entries = project::parse_bibliography(&after);
    assert_eq!(entries.len(), 1, "{after}");
    assert_eq!((entries[0].key.as_str(), entries[0].url.as_deref()), (key.as_str(), Some(url)));
}

/// Authors and a year read off a PDF's first page complete the entry an earlier
/// import left bare, under its old key, and never replace what the writer put there.
#[cfg(unix)]
#[test]
fn a_first_page_byline_completes_a_pdf_entry_without_overwriting_it() {
    let _lock = tool_lock();
    let tools = TempDir::new("byline");
    let _bibcite = ToolOverride::set(&crate::commands::BIBCITE, &fake_raw_bibcite(&tools));
    let url = "https://example.org/debates.pdf";
    let byline = Byline {
        authors: vec!["Sophie L. Wang".into(), "Phillip Isola".into()],
        year: Some("2026".into()),
    };
    let cited = pdf_citation_bibtex("# Debates", "Debates", None, url, &byline);
    let merge = |before: &str| merge_supplied_bibtex(Path::new(""), before, &cited.bibtex).unwrap();
    let (added, key, _) = merge("");
    assert_eq!(key, "wang2026debates", "{added}");

    let bare =
        format!("@misc{{anonymousXXXXdebates,\n  title = {{Debates}},\n  url = {{{url}}}\n}}\n");
    let (completed, key, existed) = merge(&bare);
    let entry = project::parse_bibliography(&completed).remove(0);
    assert!(existed && key == "anonymousXXXXdebates", "{completed}");
    assert_eq!(entry.authors, "Sophie L. Wang and Phillip Isola");
    assert_eq!(entry.year, "2026");

    let edited = bare.replace(
        "title = {Debates},",
        "title = {Debates},\n  author = {Wang, Sophie},\n  year = {2025},",
    );
    assert_eq!(merge(&edited).0, edited);
}
