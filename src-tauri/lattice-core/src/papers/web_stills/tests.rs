//! What adding still pictures may change in a stored webpage.
//!
//! The rules come from the task of showing script-drawn blog figures: a page
//! that was edited or annotated is never changed, the pictures are all that is
//! added to the text, and with no picture (offline, or out of time) every file
//! stays as it was.

use super::*;
use crate::papers::bundle::{fetch_web_bundle, web_reference_id, PaperMetadata};
use crate::papers::test_support::TestProject;
use crate::papers::web_bundle::{capture, Had, Web};
use crate::papers::web_pictures::LARGEST_PICTURES;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

const URL: &str = "https://goombalab.github.io/blog/2026/compute-efficiency/";

// Of the page at `URL`: its opening paragraphs and its three figures.
const PROSE: [&str; 4] = [
    "For months now, I've started to notice that many industry practices for architecture and modeling research have not really percolated into academia.",
    "There has been a host of very informative tech report releases this fall, and many of the pretraining recipes, notably scaling methodology, were aspects I had picked up during my summer internship.",
    "Compute efficiency, one metric crucial to scaling progress in industry, has really molded how I think about pretraining and architecture research recently, and I would like to see it more prevalent in academic papers.",
    "Hopefully by the end of this blog, you will be able to understand how even small-scale research, done right, can predictably lead to large-scale improvements.",
];
const FIGURES: [(&str, &str); 3] = [
    (
        "ripple-blog-fit",
        "Enable JavaScript to explore the fitted baseline and its reported observations.",
    ),
    (
        "ripple-blog-efficiency",
        "Enable JavaScript to explore compute efficiency across the Ripple recipes.",
    ),
    ("mamba-conv-efficiency", "Enable JavaScript to compare the Mamba-2 convolution experiments."),
];

fn scripted(id: &str, words: &str) -> String {
    format!(
        r#"<div class="ripple-blog"> <div id="{id}"></div> <noscript>{words}</noscript> </div>"#
    )
}

fn article(figures: &str) -> String {
    let prose: String = PROSE.iter().map(|p| format!("<p>{p}</p>")).collect();
    format!("<html><head><title>Compute efficiency</title></head><body><article>{prose}{figures}</article></body></html>")
}

fn ripple_page() -> String {
    article(&FIGURES.map(|(id, words)| scripted(id, words)).concat())
}

fn served(html: String) -> Result<Download, DownloadError> {
    Ok(Download { html, url: URL.into() })
}

fn unreachable(_: &str) -> Result<Download, DownloadError> {
    Err(DownloadError { message: "offline".into(), offline: true })
}

/// A project holding `html` as the current conversion stores it.
fn stored_page(html: String) -> (TestProject, String) {
    let project = TestProject::new("");
    let had = Had { download: Some(served(html)), rendered: None };
    fetch_web_bundle(&project.root, URL, had, &AtomicBool::new(false)).unwrap();
    (project, web_reference_id(URL))
}

fn folder(root: &Path, id: &str) -> PathBuf {
    root.join(".research/papers").join(id)
}

fn text(root: &Path, id: &str) -> String {
    fs::read_to_string(folder(root, id).join("paper.md")).unwrap()
}

/// Every file of the library with its bytes.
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

fn png(n: u8) -> Vec<u8> {
    vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', n]
}

/// The pictures of the figures whose bit is set in `which`.
fn pictures(which: u8) -> Vec<(usize, Vec<u8>)> {
    (0..3).filter(|n| which & (1 << n) != 0).map(|n| (n as usize, png(n))).collect()
}

/// `markdown` without the picture lines and the blank line after each.
fn without_pictures(markdown: &str) -> String {
    let mut lines = markdown.split('\n').collect::<Vec<_>>();
    while let Some(at) = lines.iter().position(|l| l.contains("](paper_assets/still-")) {
        lines.drain(at..at + 2);
    }
    lines.join("\n")
}

/// Every subset of the three figures captured, in each place the converter
/// writes a link: on its own line, quoted, quoted twice and in a list item.
#[test]
fn pictures_are_all_that_is_added_to_a_text() {
    for prefix in ["", "> ", "> > ", "  "] {
        let blank = prefix.trim_end();
        let link = |id: &str| format!("{prefix}[{DRAWN_FIGURE}]({URL}#{id})");
        let old = format!(
            "Before.\n{blank}\n{}\n{blank}\n{}\n{blank}\n{}\n{blank}\n{prefix}*A caption.*\n",
            link("a"),
            link("b"),
            link("c"),
        );
        for which in 0u8..8 {
            let names: BTreeMap<usize, String> = pictures(which)
                .into_iter()
                .map(|(n, _)| (n, format!("paper_assets/still-{n}.png")))
                .collect();
            let new = with_pictures(&old, &names);
            let case = format!("{prefix:?} {which}");
            assert_eq!(without_pictures(&new), old, "{case}");
            for n in names.keys() {
                let at =
                    new.find(&format!("![Figure from the web page](paper_assets/still-{n}.png)"));
                let id = ["a", "b", "c"][*n];
                let expected = format!(
                    "{prefix}![Figure from the web page](paper_assets/still-{n}.png)\n{blank}\n{}",
                    link(id)
                );
                assert!(at.is_some() && new.contains(&expected), "{case}: {new}");
            }
            assert_eq!(links(&new).iter().filter(|l| l.pictured).count(), names.len(), "{case}");
        }
    }
}

#[test]
fn a_stored_page_gains_a_picture_above_each_link_it_was_photographed_for() {
    for which in 0u8..8 {
        let (project, id) = stored_page(ripple_page());
        let root = &project.root;
        let old = text(root, &id);
        let before = snapshot(root);
        let listed: Vec<String> =
            web_papers_needing_stills(root).into_iter().map(|(id, _)| id).collect();
        assert_eq!(listed, std::slice::from_ref(&id));
        let plan = plan_with(&unreachable, root, &id).unwrap().unwrap();
        let expected: Vec<(usize, FigureAt)> = FIGURES
            .iter()
            .enumerate()
            .map(|(n, (name, _))| (n, FigureAt::Id(name.to_string())))
            .collect();
        assert_eq!(plan.figures, expected);

        let written = apply_web_stills(root, &plan, pictures(which)).unwrap();

        assert_eq!(written, which != 0, "{which}");
        if which == 0 {
            assert_eq!(snapshot(root), before);
        } else {
            assert_eq!(without_pictures(&text(root, &id)), old, "{which}");
            let dir = folder(root, &id);
            let metadata = PaperMetadata::read(&dir).unwrap();
            validate_paper_bundle(&dir, &metadata).unwrap();
            let kept: BTreeSet<Vec<u8>> = snapshot(root)
                .into_iter()
                .filter(|(path, _)| path.extension().is_some_and(|e| e == "png"))
                .map(|(_, bytes)| bytes)
                .collect();
            assert_eq!(kept, pictures(which).into_iter().map(|(_, b)| b).collect(), "{which}");
        }
        // Not photographed again while the text stands.
        assert!(web_papers_needing_stills(root).is_empty(), "{which}");
    }
}

#[derive(Clone, Copy, Debug)]
enum Writer {
    Edited,
    Annotated,
    AnnotatedWithDotPath,
    AnnotationResolved,
    AnnotationsUnreadable,
    NoHashRecorded,
}

impl Writer {
    fn act(self, root: &Path, id: &str) {
        let dir = folder(root, id);
        let path = format!(".research/papers/{id}/paper.md");
        let annotate = |path: &str, resolved: bool| {
            let comment = serde_json::json!({
                "id": "a1", "path": path, "from": 0, "to": 6, "quote": "months",
                "body": "check this", "authorId": "me", "authorName": "Me",
                "resolved": resolved, "createdAt": "2026-12-30", "updatedAt": "2026-12-30",
            });
            let all = serde_json::json!({ "annotations": [comment] });
            fs::create_dir_all(root.join(".research")).unwrap();
            fs::write(root.join(".research/annotations.json"), all.to_string()).unwrap();
        };
        match self {
            Writer::Edited => {
                let old = text(root, id);
                fs::write(dir.join("paper.md"), old + "\nMy note.\n").unwrap();
            }
            Writer::Annotated => annotate(&path, false),
            Writer::AnnotatedWithDotPath => annotate(&format!("./{path}"), false),
            Writer::AnnotationResolved => annotate(&path, true),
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

#[test]
fn a_text_holding_something_of_the_writers_is_never_changed() {
    let writers = [
        Writer::Edited,
        Writer::Annotated,
        Writer::AnnotatedWithDotPath,
        Writer::AnnotationResolved,
        Writer::AnnotationsUnreadable,
        Writer::NoHashRecorded,
    ];
    for writer in writers {
        // Before the page is looked at, and while it is being photographed.
        for midway in [false, true] {
            let case = format!("{writer:?} midway {midway}");
            let (project, id) = stored_page(ripple_page());
            let root = &project.root;
            let early = plan_with(&unreachable, root, &id).unwrap().unwrap();
            writer.act(root, &id);
            let before = snapshot(root);
            if !midway {
                assert!(web_papers_needing_stills(root).is_empty(), "{case}");
                assert!(plan_with(&unreachable, root, &id).unwrap().is_none(), "{case}");
            }
            assert!(!apply_web_stills(root, &early, pictures(7)).unwrap(), "{case}");
            assert_eq!(snapshot(root), before, "{case}");
        }
    }
}

/// A figure without an id is named by its place among the page's figures,
/// which needs the page; without it, or once the page has changed, it keeps
/// its link.
#[test]
fn a_figure_without_an_id_is_found_by_its_place_on_the_page() {
    let canvas = r#"<figure><canvas width="600" height="300"></canvas><figcaption>Drag the slider to change the momentum.</figcaption></figure>"#;
    let photo = r#"<figure><img src="/assets/img/goomba.png" alt="a goomba"></figure>"#;
    let html = article(&format!("{photo}{canvas}"));
    let (project, id) = stored_page(html.clone());
    let root = &project.root;

    assert!(plan_with(&unreachable, root, &id).is_err());
    let plan = plan_with(&|_| served(html.clone()), root, &id).unwrap().unwrap();
    assert_eq!(plan.figures, [(0, FigureAt::Nth { index: 1, total: 2 })]);
    let changed = article(&format!("{canvas}{canvas}"));
    assert!(plan_with(&|_| served(changed.clone()), root, &id).unwrap().is_none());
}

/// Found on huggingface.co/spaces/HuggingFaceTB/smol-training-playbook, whose
/// charts share an id: each caption must get its own chart, not the first one's.
#[test]
fn figures_sharing_an_id_are_told_apart_by_place() {
    let chart = |title: &str| {
        format!(
            r#"<figure class="html-embed html-embed--downloadable" id="d3-line-chart"><div class="html-embed__card"><div class="d3-line-chart"></div><canvas width="600" height="300"></canvas></div><figcaption>{title}</figcaption></figure>"#
        )
    };
    let html = article(&[chart("Attention Loss"), chart("Doc Masking Loss")].concat());
    let (project, id) = stored_page(html.clone());
    let root = &project.root;

    let plan = plan_with(&|_| served(html.clone()), root, &id).unwrap().unwrap();
    let nth = |index| FigureAt::Nth { index, total: 2 };
    assert_eq!(plan.figures, [(0, nth(0)), (1, nth(1))]);
    // With no way to tell them apart, both keep their links.
    let refused = |_: &str| Err(DownloadError { message: "403".into(), offline: false });
    assert!(plan_with(&refused, root, &id).unwrap().is_none());
}

/// The ask to show each figure's still above its own link, on every page of up
/// to four figures whatever ids they carry or share: what is planned for a link
/// is that link's figure, and one that cannot be singled out is left alone.
#[test]
fn every_planned_figure_is_the_one_its_link_stands_for() {
    const IDS: [Option<&str>; 3] = [None, Some("a"), Some("b")];
    for count in 1..=4u32 {
        for case in 0..IDS.len().pow(count) {
            let ids: Vec<Option<&str>> =
                (0..count).map(|n| IDS[case / IDS.len().pow(n) % IDS.len()]).collect();
            let figures: String = ids
                .iter()
                .enumerate()
                .map(|(n, id)| {
                    let id = id.map(|id| format!(r#" id="{id}""#)).unwrap_or_default();
                    format!(r#"<figure{id}><canvas width="600" height="300"></canvas><figcaption>Momentum curve number {n}.</figcaption></figure>"#)
                })
                .collect();
            let html = article(&figures);
            let (project, id) = stored_page(html.clone());
            for downloads in [true, false] {
                let download = |_: &str| match downloads {
                    true => served(html.clone()),
                    false => Err(DownloadError { message: "403".into(), offline: false }),
                };
                let planned = plan_with(&download, &project.root, &id)
                    .unwrap()
                    .map(|plan| plan.figures)
                    .unwrap_or_default();
                // The figure the web view would find, by its own two lookups.
                let shown: Vec<(usize, usize)> = planned
                    .into_iter()
                    .map(|(link, at)| {
                        let figure = match at {
                            FigureAt::Nth { index, .. } => index,
                            FigureAt::Id(name) => {
                                ids.iter().position(|id| *id == Some(name.as_str())).unwrap()
                            }
                        };
                        (link, figure)
                    })
                    .collect();
                // With the page in hand every figure is found; without it, those
                // whose id is theirs alone.
                let expected: Vec<(usize, usize)> = (0..ids.len())
                    .filter(|&n| {
                        downloads
                            || ids[n].is_some()
                                && ids.iter().filter(|id| **id == ids[n]).count() == 1
                    })
                    .map(|n| (n, n))
                    .collect();
                assert_eq!(shown, expected, "{ids:?}, downloads: {downloads}");
            }
        }
    }
}

/// A site may refuse Lattice's own download and still open in a browser; the
/// figures the text names by id are photographed all the same.
#[test]
fn a_refused_download_leaves_the_named_figures_to_photograph() {
    let canvas = r#"<figure><canvas width="600" height="300"></canvas><figcaption>Drag the slider to change the momentum.</figcaption></figure>"#;
    let figures = FIGURES.map(|(id, words)| scripted(id, words)).concat();
    let (project, id) = stored_page(article(&format!("{figures}{canvas}")));
    let refused = |_: &str| Err(DownloadError { message: "403".into(), offline: false });

    let plan = plan_with(&refused, &project.root, &id).unwrap().unwrap();

    let named: Vec<(usize, FigureAt)> = FIGURES
        .iter()
        .enumerate()
        .map(|(n, (name, _))| (n, FigureAt::Id(name.to_string())))
        .collect();
    assert_eq!(plan.figures, named);
}

/// The captain's ask for huggingface.co/spaces/trl-lib/how-we-built-asyncgrpotrainer:
/// a page that is only the window around a frame has its figures photographed
/// in that frame, found by the rule its text was read by.
#[test]
fn figures_in_the_frame_a_page_shows_are_photographed_in_the_frame() {
    let app = "https://trl-lib-how-we-built-asyncgrpotrainer.hf.space/?__theme=system";
    let wrapper = format!(
        r#"<html><body><p>Fetching metadata from the HF Docker repository...</p><iframe src="{app}" aria-label="docker space app" class="space-iframe"></iframe></body></html>"#
    );
    let embed = |name: &str| {
        format!(
            r#"<figure data-embed-src="{name}.html" class="html-embed"><div class="html-embed-container"><iframe srcdoc="<!DOCTYPE html><div></div>"></iframe></div><figcaption><strong>{name}</strong> The rollout process sends requests to vLLM.</figcaption></figure>"#
        )
    };
    let framed = article(&[embed("asyncgrpo-loop"), embed("process-boundary")].concat());
    let download = |url: &str| {
        let html = if url == app { framed.clone() } else { wrapper.clone() };
        Ok(Download { html, url: url.into() })
    };
    let project = TestProject::new("");
    let render = |_: &str| Err("no key".to_string());
    let picture = |_: &str, _: &str, _: usize| Ok(None);
    let web = Web { download: &download, linked: &download, picture: &picture, render: &render };
    let captured = capture(&web, URL, Had::default(), None, &AtomicBool::new(false)).unwrap();
    let id = web_reference_id(URL);
    let dir = folder(&project.root, &id);
    fs::create_dir_all(&dir).unwrap();
    captured.write(&dir, &id, URL).unwrap().write(&dir).unwrap();

    let plan = plan_with(&download, &project.root, &id).unwrap().unwrap();
    assert_eq!(plan.url, app);
    let nth = |index| FigureAt::Nth { index, total: 2 };
    assert_eq!(plan.figures, [(0, nth(0)), (1, nth(1))]);

    // Offline for the frame, the page waits.
    let offline = |url: &str| {
        if url == app {
            unreachable(url)
        } else {
            download(url)
        }
    };
    assert!(plan_with(&offline, &project.root, &id).is_err());
}

/// The web view asks nothing of this computer or its network by address:
/// loopback, "this network", the private and carrier-grade NAT ranges and
/// link-local, and every other IPv4 address is left alone.
#[test]
fn the_address_filters_block_exactly_the_local_ranges() {
    let filters: Vec<regex::Regex> =
        LOCAL_ADDRESS_FILTERS.iter().map(|f| regex::Regex::new(f).unwrap()).collect();
    let blocked = |url: &str| filters.iter().any(|filter| filter.is_match(url));
    for a in 0u8..=255 {
        for b in 0u8..=255 {
            let local = matches!(a, 0 | 10 | 127)
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168);
            let url = format!("http://{a}.{b}.0.1/x");
            assert_eq!(blocked(&url), local, "{url}");
        }
    }
    for url in [
        "http://localhost:8080/x",
        "ws://app.localhost/",
        "http://printer.local/",
        "http://nas/",
        "http://[::1]:3000/",
        "http://user@example.com/",
    ] {
        assert!(blocked(url), "{url}");
    }
    for url in [
        "https://goombalab.github.io/blog/2026/compute-efficiency/",
        "https://example.com/10.0.0.1/",
        "https://localhost.example.com/",
        "https://cdn.jsdelivr.net/npm/d3@7",
    ] {
        assert!(!blocked(url), "{url}");
    }
}

/// A paper's pictures share one size budget, the page's own and the stills, so
/// a paper already at it keeps its links.
#[test]
fn a_paper_at_its_picture_budget_gains_no_still() {
    // A picture the page carries as data, long enough not to be a placeholder.
    let data = format!("iVBORw0KGgoA{}", "AAAA".repeat(500));
    let photo =
        format!(r#"<figure><img src="data:image/png;base64,{data}" alt="a goomba"></figure>"#);
    let figures = FIGURES.map(|(id, words)| scripted(id, words)).concat();
    let (project, id) = stored_page(article(&format!("{photo}{figures}")));
    let root = &project.root;
    let plan = plan_with(&unreachable, root, &id).unwrap().unwrap();
    let shown = text(root, &id);
    let name = shown.split("](paper_assets/").nth(1).unwrap().split(')').next().unwrap();
    let file = folder(root, &id).join("paper_assets").join(name);
    fs::OpenOptions::new()
        .write(true)
        .open(file)
        .unwrap()
        .set_len(LARGEST_PICTURES as u64)
        .unwrap();
    let before = snapshot(root);

    assert!(!apply_web_stills(root, &plan, pictures(7)).unwrap());

    assert_eq!(snapshot(root), before);
}
