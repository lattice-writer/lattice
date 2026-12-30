//! What may replace a stored webpage, checked over every combination of the
//! writer's changes, the ways of asking and the ways the network can fail.
//!
//! The rules come from the task of reading blog pages ourselves: a stored page
//! that was edited or annotated is never replaced without being asked for, and
//! a failed fetch leaves the old file as it was, to the byte.

use super::*;
use crate::firecrawl::ScrapedPage;
use crate::papers::bundle::FIRECRAWL_CONVERTER;
use crate::papers::test_support::TestProject;
use crate::papers::web_bundle::EARLIER_WEB_CONVERTERS;
use crate::papers::web_fetch::{Download, DownloadError};
use std::sync::atomic::Ordering;

const URL: &str = "https://goombalab.github.io/blog/2026/compute-efficiency/";

// Paragraphs of the page at `URL`.
const FIRST: &str = "For months now, I've started to notice that many industry practices for architecture and modeling research have not really percolated into academia.";
const SECOND: &str = "There has been a host of very informative tech report releases this fall, and many of the pretraining recipes, notably scaling methodology, were aspects I had picked up during my summer internship.";
const THIRD: &str = "Compute efficiency, one metric crucial to scaling progress in industry, has really molded how I think about pretraining and architecture research recently, and I would like to see it more prevalent in academic papers.";
// Later paragraphs of it, standing for a page whose text has been rewritten.
const REWRITTEN: [&str; 2] = [
    "I intend this piece to be a more informal, stream-of-consciousness style of writing. I spent this most recent summer working on pretraining. I have returned to Pittsburgh a lot more opinionated than when I left, much to the annoyance of some of my friends.",
    "Many of my takes revolve around the role of academia and research. Since most of my past few years have revolved around architecture research, I, naturally, also have some opinions on it. While I won't put any of the spicier ones in writing, I will discuss one important metric.",
];
const FOURTH: &str = "Hopefully by the end of this blog, you will be able to understand how even small-scale research, done right, can predictably lead to large-scale improvements.";

fn page(paragraphs: &[&str]) -> String {
    let body: String = paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect();
    format!("<html><head><title>Compute efficiency</title></head><body><article>{body}</article></body></html>")
}

fn article() -> String {
    page(&[FIRST, SECOND, THIRD, FOURTH])
}

fn served(html: String) -> Result<Download, DownloadError> {
    Ok(Download { html, url: URL.into() })
}

fn no_server(message: &str, offline: bool) -> Result<Download, DownloadError> {
    Err(DownloadError { message: message.into(), offline })
}

fn no_picture(_: &str, _: &str, _: usize) -> Result<Option<Vec<u8>>, DownloadError> {
    Err(DownloadError { message: "no picture".into(), offline: false })
}

fn rendering(html: &str, markdown: &str) -> Result<ScrapedPage, String> {
    Ok(ScrapedPage { html: html.into(), markdown: markdown.into(), title: None })
}

/// What a stored page may have been written by before this converter.
const EARLIER: [&str; 3] =
    [FIRECRAWL_CONVERTER, EARLIER_WEB_CONVERTERS[0], EARLIER_WEB_CONVERTERS[1]];

/// A project holding the page as the scraping service's Markdown stored it.
fn stored_project() -> (TestProject, String) {
    let project = TestProject::new("");
    let markdown = format!("# Compute efficiency\n\n{FIRST}\n\n{SECOND}\n\n{THIRD}\n\n{FOURTH}");
    let had = Had {
        download: Some(served("<p></p>".into())),
        rendered: Some(ScrapedPage { html: "<p></p>".into(), markdown, title: None }),
    };
    let fetched = fetch_web_bundle(&project.root, URL, had, &AtomicBool::new(false)).unwrap();
    let dir = bundle_dir(&project.root, &fetched.arxiv_id).unwrap();
    fs::write(dir.join("blog.md"), "An overview kept beside the text.").unwrap();
    // The record of that capture would keep the automatic update from trying.
    let _ = fs::remove_file(project.root.join(TRIED));
    (project, fetched.arxiv_id)
}

/// The stored project, its bundle recording `converter`.
fn stored_by(converter: &str) -> (TestProject, String) {
    let (project, id) = stored_project();
    let dir = bundle_dir(&project.root, &id).unwrap();
    let mut metadata = PaperMetadata::read(&dir).unwrap();
    metadata.converter = converter.into();
    metadata.write(&dir).unwrap();
    (project, id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Writer {
    LeftItAlone,
    AnnotatedAnotherFile,
    Edited,
    Emptied,
    Annotated,
    AnnotatedWithDotPath,
    AnnotationResolved,
    AnnotatedInTheOldFile,
    AnnotationsUnreadable,
    NoHashRecorded,
}

const WRITERS: [Writer; 10] = [
    Writer::LeftItAlone,
    Writer::AnnotatedAnotherFile,
    Writer::Edited,
    Writer::Emptied,
    Writer::Annotated,
    Writer::AnnotatedWithDotPath,
    Writer::AnnotationResolved,
    Writer::AnnotatedInTheOldFile,
    Writer::AnnotationsUnreadable,
    Writer::NoHashRecorded,
];

impl Writer {
    fn has_something_to_lose(self) -> bool {
        !matches!(self, Writer::LeftItAlone | Writer::AnnotatedAnotherFile)
    }

    fn act(self, root: &Path, id: &str) {
        let dir = bundle_dir(root, id).unwrap();
        let paper = dir.join("paper.md");
        let path = format!(".research/papers/{id}/paper.md");
        let annotate = |file: &str, path: &str, resolved: bool| {
            let comment = serde_json::json!({
                "id": "a1", "path": path, "from": 0, "to": 6, "quote": "months",
                "body": "check this", "authorId": "me", "authorName": "Me",
                "resolved": resolved, "createdAt": "2026-12-30", "updatedAt": "2026-12-30",
            });
            let all = match file {
                "annotations.json" => serde_json::json!({ "annotations": [comment] }),
                _ => serde_json::json!({ "version": 1, "comments": [comment] }),
            };
            fs::create_dir_all(root.join(".research")).unwrap();
            fs::write(root.join(".research").join(file), all.to_string()).unwrap();
        };
        match self {
            Writer::LeftItAlone => {}
            Writer::AnnotatedAnotherFile => annotate("annotations.json", "main.tex", false),
            Writer::Edited => {
                let text = fs::read_to_string(&paper).unwrap();
                fs::write(&paper, text + "\nMy note.\n").unwrap();
            }
            Writer::Emptied => fs::write(&paper, "").unwrap(),
            Writer::Annotated => annotate("annotations.json", &path, false),
            Writer::AnnotatedWithDotPath => {
                annotate("annotations.json", &format!("./{path}"), false)
            }
            Writer::AnnotationResolved => annotate("annotations.json", &path, true),
            Writer::AnnotatedInTheOldFile => annotate("editor-comments.json", &path, false),
            Writer::AnnotationsUnreadable => {
                fs::create_dir_all(root.join(".research")).unwrap();
                fs::write(root.join(".research/annotations.json"), "{").unwrap();
            }
            Writer::NoHashRecorded => {
                let mut metadata = PaperMetadata::read(&dir).unwrap();
                metadata.paper_sha256.clear();
                metadata.write(&dir).unwrap();
            }
        }
    }
}

/// Every file of the bundle with its bytes.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), files);
            } else {
                files.insert(entry.path(), fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(&root.join(".research/papers"), &mut files);
    files
}

#[derive(Clone, Copy, Debug)]
enum Unasked {
    OnOpen,
    /// The writer acts while the new text is being fetched.
    ActsMidway,
    AddedAgain,
    Opened,
}

#[test]
fn only_a_text_the_writer_never_touched_is_replaced_unasked() {
    let rewritten: &[&str] = &[FIRST, REWRITTEN[0], REWRITTEN[1]];
    let paragraphs = [&[FIRST, SECOND, THIRD, FOURTH][..], rewritten];
    let entries = [Unasked::OnOpen, Unasked::ActsMidway, Unasked::AddedAgain, Unasked::Opened];
    let mut replaced = 0;
    let cases = EARLIER.iter().flat_map(|by| WRITERS.map(|writer| (*by, writer)));
    for (converter, writer) in cases {
        for entry in entries {
            for (version, new) in paragraphs.iter().enumerate() {
                let case = format!("{converter} {writer:?} {entry:?} version {version}");
                let (project, id) = stored_by(converter);
                let root = &project.root;
                if !matches!(entry, Unasked::ActsMidway) {
                    writer.act(root, &id);
                }
                let paper = bundle_dir(root, &id).unwrap().join("paper.md");
                let before = fs::read(&paper).unwrap();
                let listed = web_papers_to_update(root);
                let download = |_: &str| served(page(new));
                let render = |_: &str| Err("no key".to_string());
                let web = Web {
                    download: &download,
                    linked: &download,
                    picture: &no_picture,
                    render: &render,
                };
                let cancel = AtomicBool::new(false);
                let mut kept = before.clone();
                match entry {
                    Unasked::OnOpen | Unasked::ActsMidway => {
                        let update = prepare_with(&web, root, &id, Had::default(), &cancel);
                        if matches!(entry, Unasked::ActsMidway) {
                            writer.act(root, &id);
                            kept = fs::read(&paper).unwrap();
                        }
                        if let Some(update) = update.expect(&case) {
                            update.apply(root).expect(&case);
                        }
                    }
                    Unasked::AddedAgain => {
                        // An emptied file has no text to keep: adding fetches
                        // it anew, saving the empty one.
                        if writer != Writer::Emptied {
                            add_web_page(&web, root, URL, Had::default(), &cancel).expect(&case);
                        }
                    }
                    Unasked::Opened => {
                        if writer != Writer::Emptied {
                            fetch_web_bundle(root, URL, Had::default(), &cancel).unwrap();
                        }
                    }
                }
                let after = fs::read(&paper).unwrap();
                if writer.has_something_to_lose() {
                    assert_eq!(after, kept, "{case}");
                    if !matches!(entry, Unasked::ActsMidway) {
                        assert!(listed.is_empty(), "{case}");
                    }
                } else if after != kept {
                    assert_eq!(version, 0, "{case}: the page no longer says what was stored");
                    let legacy = paper.with_file_name("paper.legacy.md");
                    assert_eq!(fs::read(legacy).unwrap(), before, "{case}");
                    replaced += 1;
                }
            }
        }
    }
    // Two writers with nothing to lose, by the three entries that update,
    // from each earlier converter.
    assert_eq!(replaced, 2 * 3 * EARLIER.len());
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Offline,
    Gone,
    ShellPage,
    EmptyRendering,
    Cancelled,
}

#[test]
fn a_failed_fetch_leaves_every_file_as_it_was() {
    // What a bot wall serves in the article's place.
    let shell =
        "<article><p>Just a moment... Enable JavaScript and cookies to continue.</p></article>";
    let failures = [
        Failure::Offline,
        Failure::Gone,
        Failure::ShellPage,
        Failure::EmptyRendering,
        Failure::Cancelled,
    ];
    for writer in [Writer::LeftItAlone, Writer::Edited, Writer::Annotated] {
        for failure in failures {
            for entry in 0..3 {
                let case = format!("{writer:?} {failure:?} entry {entry}");
                let (project, id) = stored_project();
                let root = &project.root;
                writer.act(root, &id);
                let before = snapshot(root);
                let cancel = AtomicBool::new(false);
                let download = |_: &str| match failure {
                    Failure::Offline => no_server("offline", true),
                    Failure::Gone => no_server("404", false),
                    Failure::ShellPage | Failure::EmptyRendering => served(shell.into()),
                    Failure::Cancelled => {
                        cancel.store(true, Ordering::Release);
                        served(article())
                    }
                };
                let render = |_: &str| match failure {
                    Failure::EmptyRendering => rendering(shell, ""),
                    _ => Err("no key".to_string()),
                };
                let web = Web {
                    download: &download,
                    linked: &download,
                    picture: &no_picture,
                    render: &render,
                };
                match entry {
                    0 => {
                        let update = prepare_with(&web, root, &id, Had::default(), &cancel);
                        assert!(update.map_or(true, |u| u.is_none()), "{case}");
                    }
                    1 => assert!(refetch_with(&web, root, &id, &cancel).is_err(), "{case}"),
                    // A cancelled add is reported; other failures keep the
                    // stored page and are only logged.
                    _ => drop(add_web_page(&web, root, URL, Had::default(), &cancel)),
                }
                assert_eq!(snapshot(root), before, "{case}");
                let papers = fs::read_dir(root.join(".research/papers")).unwrap();
                assert_eq!(papers.count(), 1, "{case}: no scratch directory is left");
            }
        }
    }
}

#[test]
fn asking_replaces_an_edited_text_and_keeps_it_beside_the_new_one() {
    let (project, id) = stored_project();
    let root = &project.root;
    Writer::Edited.act(root, &id);
    let dir = bundle_dir(root, &id).unwrap();
    let edited = fs::read(dir.join("paper.md")).unwrap();
    let download = |_: &str| served(article());
    let render = |_: &str| Err("no key".to_string());
    let web = Web { download: &download, linked: &download, picture: &no_picture, render: &render };
    refetch_with(&web, root, &id, &AtomicBool::new(false)).unwrap();
    let new = fs::read_to_string(dir.join("paper.md")).unwrap();
    assert!(new.contains(FOURTH) && !new.contains("My note."), "{new}");
    assert_eq!(fs::read(dir.join("paper.legacy.md")).unwrap(), edited);
    assert_eq!(fs::read(dir.join("blog.md")).unwrap(), b"An overview kept beside the text.");
    let metadata = PaperMetadata::read(&dir).unwrap();
    assert_eq!(metadata.converter, WEB_CONVERTER);
    validate_paper_bundle(&dir, &metadata).unwrap();
}

#[test]
fn a_page_is_offered_an_update_once_unless_no_server_was_reached() {
    for offline in [true, false] {
        let (project, id) = stored_project();
        let root = &project.root;
        let download = |_: &str| no_server("unreachable", offline);
        let render = |_: &str| Err("no key".to_string());
        let web =
            Web { download: &download, linked: &download, picture: &no_picture, render: &render };
        assert_eq!(web_papers_to_update(root), [id.as_str()]);
        let cancel = AtomicBool::new(false);
        assert!(prepare_with(&web, root, &id, Had::default(), &cancel).is_err());
        assert_eq!(web_papers_to_update(root).len(), usize::from(offline));
    }
}

/// `paper.legacy.md` must still show the pictures the page carried inside its
/// HTML.
#[test]
fn a_kept_text_keeps_its_pictures() {
    use base64::Engine;
    let pictured = |shade: u8| {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(3000, shade);
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        page(&[FIRST, SECOND, THIRD, FOURTH]).replace(
            "</article>",
            &format!(r#"<img src="data:image/png;base64,{data}"></article>"#),
        )
    };
    let (project, id) = stored_project();
    let root = &project.root;
    let dir = bundle_dir(root, &id).unwrap();
    for shade in [1, 2, 3] {
        let download = |_: &str| served(pictured(shade));
        let render = |_: &str| Err("no key".to_string());
        let web =
            Web { download: &download, linked: &download, picture: &no_picture, render: &render };
        refetch_with(&web, root, &id, &AtomicBool::new(false)).unwrap();
    }
    let mut shown = 0;
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if !name.starts_with("paper") || !name.ends_with(".md") {
            continue;
        }
        let text = fs::read_to_string(entry.path()).unwrap();
        for picture in text.split("](").filter_map(|rest| rest.split_once(')')).map(|p| p.0) {
            if picture.starts_with("paper_assets/") {
                assert!(dir.join(picture).is_file(), "{name} shows {picture}");
                shown += 1;
            }
        }
    }
    assert_eq!(shown, 3);
    let metadata = PaperMetadata::read(&dir).unwrap();
    validate_paper_bundle(&dir, &metadata).unwrap();
}

#[test]
fn an_update_prepared_but_not_written_is_offered_again() {
    let (project, id) = stored_project();
    let root = &project.root;
    let download = |_: &str| served(article());
    let render = |_: &str| Err("no key".to_string());
    let web = Web { download: &download, linked: &download, picture: &no_picture, render: &render };
    let cancel = AtomicBool::new(false);
    // The window closed, or the file had unsaved edits, before `apply`.
    assert!(prepare_with(&web, root, &id, Had::default(), &cancel).unwrap().is_some());
    assert_eq!(web_papers_to_update(root), [id.as_str()]);
}

/// A project's files may name any address; nothing asks this computer or its
/// network on their word.
#[test]
fn an_unasked_update_never_connects_to_the_local_network() {
    use crate::papers::web_fetch::fetch_public_html;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let local = format!("http://{}/post", listener.local_addr().unwrap());
    let (project, id) = stored_project();
    let root = &project.root;
    let dir = bundle_dir(root, &id).unwrap();
    let mut metadata = PaperMetadata::read(&dir).unwrap();
    metadata.source_url = local.clone();
    metadata.write(&dir).unwrap();
    assert!(fetch_public_html(&local).is_err());
    assert!(prepare_web_update(root, &id, &AtomicBool::new(false)).is_err());
    // A connection made above would be waiting in the queue by now.
    listener.set_nonblocking(true).unwrap();
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}

/// distill.pub pages keep their references in a file of their own.
#[test]
fn an_update_waits_for_the_references_it_cannot_reach() {
    for offline in [true, false] {
        let (project, id) = stored_project();
        let root = &project.root;
        let cited = article()
            .replace("</article>", r#"<d-bibliography src="bib.bib"></d-bibliography></article>"#);
        let download = |_: &str| served(cited.clone());
        let linked = |_: &str| {
            // Quitting during this download must not count as a try.
            assert_eq!(web_papers_to_update(root), [id.as_str()]);
            no_server("no bibliography", offline)
        };
        let render = |_: &str| Err("no key".to_string());
        let web =
            Web { download: &download, linked: &linked, picture: &no_picture, render: &render };
        let cancel = AtomicBool::new(false);
        let update = prepare_with(&web, root, &id, Had::default(), &cancel).unwrap();
        assert_eq!(update.is_some(), !offline);
        assert_eq!(web_papers_to_update(root), [id.as_str()]);
    }
}

// The figure of the page at `URL`, and a second drawing of its kind.
const FIGURE: &str = r#"<figure><picture><img src="/assets/img/2026-10-27-kevin-scaling/ricursive_scaling.png" width="100%" alt="Scaling curves of Ripple ladders on dolma_stack."></picture></figure>"#;
const FIGURE_URL: &str =
    "https://goombalab.github.io/assets/img/2026-10-27-kevin-scaling/ricursive_scaling.png";

fn figured_article() -> String {
    article().replace("</article>", &format!("{FIGURE}</article>"))
}

/// A project holding the page as this converter stored it before it kept
/// pictures, or as the scraping service's Markdown did.
fn stored_with_links(converter: &str) -> (TestProject, String) {
    let project = TestProject::new("");
    let id = web_reference_id(URL);
    let markdown = format!(
        "---\ntitle: \"Compute efficiency\"\n---\n\n{FIRST}\n\n![Scaling curves]({FIGURE_URL})\n\n{SECOND}\n"
    );
    let metadata =
        PaperMetadata::new(&id, &id, "Compute efficiency".into(), converter, "web", URL, &markdown);
    project.write_bundle(&markdown, &metadata);
    (project, id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    Arrives,
    Offline,
    Gone,
    TooLarge,
    ErrorPage,
}

const PICTURE_ANSWERS: [Picture; 5] =
    [Picture::Arrives, Picture::Offline, Picture::Gone, Picture::TooLarge, Picture::ErrorPage];

impl Picture {
    fn answer(self) -> Result<Option<Vec<u8>>, DownloadError> {
        let failed = |offline| Err(DownloadError { message: "failed".into(), offline });
        match self {
            Picture::Arrives => Ok(Some(b"\x89PNG\r\n\x1a\nscaling".to_vec())),
            Picture::Offline => failed(true),
            Picture::Gone => failed(false),
            Picture::TooLarge => Ok(None),
            Picture::ErrorPage => Ok(Some(b"<!DOCTYPE html><title>404</title>".to_vec())),
        }
    }
}

/// The rules of keeping pictures, from the task that asked for it: a text the
/// writer edited or annotated is left alone, adding pictures to a stored text
/// changes nothing but their addresses, and one that cannot be kept stays a
/// link. Every writer, way of arriving here and answer for the picture.
#[test]
fn adding_pictures_changes_only_their_addresses_in_an_untouched_text() {
    let entries = [Unasked::OnOpen, Unasked::ActsMidway, Unasked::AddedAgain, Unasked::Opened];
    let mut kept_pictures = 0;
    for converter in [WEB_CONVERTER, FIRECRAWL_CONVERTER] {
        for writer in WRITERS {
            for entry in entries {
                for answer in PICTURE_ANSWERS {
                    if writer == Writer::Emptied
                        && matches!(entry, Unasked::AddedAgain | Unasked::Opened)
                    {
                        continue;
                    }
                    let case = format!("{converter} {writer:?} {entry:?} {answer:?}");
                    let (project, id) = stored_with_links(converter);
                    let root = &project.root;
                    let dir = bundle_dir(root, &id).unwrap();
                    if !matches!(entry, Unasked::ActsMidway) {
                        writer.act(root, &id);
                    }
                    let mut kept = snapshot(root);
                    let listed = web_papers_to_update(root);
                    // The page is gone; its pictures may not be.
                    let download = |_: &str| no_server("404", false);
                    let picture = |_: &str, _: &str, _: usize| answer.answer();
                    let render = |_: &str| Err("no key".to_string());
                    let web = Web {
                        download: &download,
                        linked: &download,
                        picture: &picture,
                        render: &render,
                    };
                    let cancel = AtomicBool::new(false);
                    match entry {
                        Unasked::OnOpen | Unasked::ActsMidway => {
                            let update = prepare_unasked(&web, root, &id, &cancel);
                            if matches!(entry, Unasked::ActsMidway) {
                                writer.act(root, &id);
                                kept = snapshot(root);
                            }
                            // A page that could not be read is an error when
                            // there was no picture to keep either.
                            if let Ok(Some(update)) = update {
                                update.apply(root).expect(&case);
                            }
                        }
                        Unasked::AddedAgain => {
                            add_web_page(&web, root, URL, Had::default(), &cancel).expect(&case);
                        }
                        Unasked::Opened => {
                            fetch_web_bundle(root, URL, Had::default(), &cancel).unwrap();
                        }
                    }
                    let changes = !writer.has_something_to_lose()
                        && answer == Picture::Arrives
                        && !matches!(entry, Unasked::Opened);
                    let after = snapshot(root);
                    if !changes {
                        assert_eq!(after, kept, "{case}");
                    } else {
                        // The key `snapshot` walked to; `dir` has its links resolved.
                        let paper = root.join(".research/papers").join(&id).join("paper.md");
                        let text = String::from_utf8(after[&paper].clone()).unwrap();
                        let name = text
                            .split("![Scaling curves](")
                            .nth(1)
                            .and_then(|rest| rest.split_once(')'))
                            .expect(&case)
                            .0;
                        assert!(name.starts_with("paper_assets/"), "{case}: {name}");
                        let old = String::from_utf8(kept[&paper].clone()).unwrap();
                        assert_eq!(text.replace(name, FIGURE_URL), old, "{case}");
                        assert_eq!(fs::read(dir.join(name)).ok(), answer.answer().unwrap());
                        let metadata = PaperMetadata::read(&dir).unwrap();
                        assert_eq!(metadata.converter, converter, "{case}");
                        validate_paper_bundle(&dir, &metadata).expect(&case);
                        kept_pictures += 1;
                    }
                    // Only a server that did not answer is asked again.
                    if !writer.has_something_to_lose() && matches!(entry, Unasked::OnOpen) {
                        assert_eq!(listed, [id.as_str()], "{case}");
                        let again = awaits_pictures(&attempts(root, TRIED), &id, &dir);
                        assert_eq!(again, answer == Picture::Offline, "{case}");
                    }
                }
            }
        }
    }
    // Two converters, two writers with nothing to lose, three ways that update.
    assert_eq!(kept_pictures, 12);
}

/// A page read anew keeps its pictures, and keeps the copy it has when the
/// server no longer gives one.
#[test]
fn fetching_again_keeps_the_pictures_it_already_has() {
    let (project, id) = stored_project();
    let root = &project.root;
    let dir = bundle_dir(root, &id).unwrap();
    let download = |_: &str| served(figured_article());
    let render = |_: &str| Err("no key".to_string());
    let mut shown = Vec::new();
    for answer in PICTURE_ANSWERS {
        let picture = |address: &str, referrer: &str, _: usize| {
            assert_eq!(address, FIGURE_URL);
            assert_eq!(referrer, "https://goombalab.github.io/");
            answer.answer()
        };
        let web =
            Web { download: &download, linked: &download, picture: &picture, render: &render };
        refetch_with(&web, root, &id, &AtomicBool::new(false)).unwrap();
        let text = fs::read_to_string(dir.join("paper.md")).unwrap();
        assert!(!text.contains(FIGURE_URL), "{answer:?}: {text}");
        let name = text.split("](paper_assets/").nth(1).unwrap().split_once(')').unwrap().0;
        shown.push(name.to_string());
        validate_paper_bundle(&dir, &PaperMetadata::read(&dir).unwrap()).unwrap();
    }
    shown.dedup();
    assert_eq!(shown.len(), 1, "{shown:?}");
}

/// The task of checking huggingface.co/spaces/trl-lib/how-we-built-asyncgrpotrainer:
/// the page is a window around the app holding the article.
#[test]
fn a_page_that_is_only_a_window_is_read_from_its_frame() {
    let app = "https://trl-lib-how-we-built-asyncgrpotrainer.hf.space/?__theme=system";
    let frame = format!(
        r#"<iframe src="{app}" aria-label="docker space app" class="space-iframe"></iframe>"#
    );
    let article = format!(
        "<html><body><article><p>{FIRST}</p><p>{SECOND}</p><p>{THIRD}</p><p>{FOURTH}</p></article></body></html>"
    );
    let inside = |url: &str| Ok(Download { html: article.clone(), url: url.into() });
    let render = |_: &str| Err("no key".to_string());
    for (frames, read) in [(frame.clone(), true), (frame.repeat(2), false)] {
        let download = |_: &str| {
            served(format!("<html><body><p>Fetching metadata...</p>{frames}</body></html>"))
        };
        let web =
            Web { download: &download, linked: &inside, picture: &no_picture, render: &render };
        let captured = capture(&web, URL, Had::default(), None, &AtomicBool::new(false));
        match captured {
            Ok(captured) => {
                assert!(read && captured.markdown.contains(FIRST), "{}", captured.markdown)
            }
            // Two frames are a page's own furniture, not one article's window.
            Err(error) => assert!(!read, "{}", error.message),
        }
    }
}
