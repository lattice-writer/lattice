//! Which of a text's picture links are turned into files of its bundle, from
//! the task of keeping blog pictures in the project: a picture that cannot be
//! kept stays a web link and nothing else of the text changes.

use super::*;
use crate::firecrawl::ScrapedPage;
use crate::papers::web_fetch::{Download, DownloadError};
use std::cell::RefCell;

const PAGE: &str = "https://goombalab.github.io/blog/2026/compute-efficiency/";
const SITE: &str = "https://goombalab.github.io/assets/img/2026-10-27-kevin-scaling";

fn no_page(_: &str) -> Result<Download, DownloadError> {
    Err(DownloadError { message: "unused".into(), offline: false })
}

fn no_rendering(_: &str) -> Result<ScrapedPage, String> {
    Err("unused".to_string())
}

fn keep_with(
    markdown: &str, picture: &dyn Fn(&str, &str, usize) -> Result<Option<Vec<u8>>, DownloadError>,
) -> Kept {
    let web = Web { download: &no_page, linked: &no_page, picture, render: &no_rendering };
    keep(&web, markdown, PAGE, None, &AtomicBool::new(false)).unwrap()
}

fn png(mark: &str) -> Vec<u8> {
    [b"\x89PNG\r\n\x1a\n".as_slice(), mark.as_bytes()].concat()
}

/// Every way the converter and the scraping service write a picture, with
/// look-alikes in code and formulas, and every combination of three pictures
/// arriving or not.
#[test]
fn each_picture_is_kept_or_left_a_link_and_nothing_else_changes() {
    let [a, b, c] = ["a.png", "b.png?w=1&h=2", "c.png"].map(|name| format!("{SITE}/{name}"));
    let text = format!(
        "---\ntitle: \"![x]({a})\"\n---\n\n![Scaling]({a})\n\n[![Linked]({b})]({a})\n\n\
         A note[^1] and `![code]({a})` with $![math]({a})$.\n\n```\n![fenced]({a})\n```\n\n\
         | table |\n|---|\n| ![cell]({c} \"{c}\") |\n\n[^1]: ![noted]({a}) [a link]({b})\n"
    );
    for case in 0..27 {
        let arrives = |index: u32| case / 3usize.pow(index) % 3;
        let picture = |address: &str, _: &str, _: usize| {
            let index = [&a, &b, &c].iter().position(|url| *url == address).unwrap();
            match arrives(index as u32) {
                0 => Ok(Some(png(address))),
                1 => Ok(None),
                _ => Err(DownloadError { message: "gone".into(), offline: false }),
            }
        };
        let kept = keep_with(&text, &picture);
        let local =
            |url: &String| format!("paper_assets/figure-{}.png", &sha256_hex(png(url))[..16]);
        let [la, lb, lc] = [&a, &b, &c].map(local);
        let mut expected = text.clone();
        if arrives(0) == 0 {
            for alt in ["Scaling", "noted"] {
                expected = expected.replace(&format!("![{alt}]({a})"), &format!("![{alt}]({la})"));
            }
        }
        if arrives(1) == 0 {
            expected = expected.replace(&format!("![Linked]({b})"), &format!("![Linked]({lb})"));
        }
        if arrives(2) == 0 {
            expected = expected.replace(&format!("![cell]({c} "), &format!("![cell]({lc} "));
        }
        assert_eq!(kept.markdown, expected, "case {case}");
        let mut names: Vec<_> = kept.assets.iter().map(|asset| asset.name.clone()).collect();
        let mut wanted: Vec<_> = [la, lb, lc]
            .into_iter()
            .enumerate()
            .filter(|(index, _)| arrives(*index as u32) == 0)
            .map(|(_, name)| name)
            .collect();
        names.sort();
        wanted.sort();
        assert_eq!(names, wanted, "case {case}");
        assert!(!kept.unanswered);
    }
}

#[test]
fn a_paper_stops_taking_pictures_at_its_size_limit() {
    let text: String = (0..6).map(|n| format!("![{n}]({SITE}/{n}.png)\n\n")).collect();
    let asked = RefCell::new(Vec::new());
    let picture = |address: &str, _: &str, limit: usize| {
        asked.borrow_mut().push(limit);
        let mut bytes = png(address);
        // The last is small enough for what is left, which is nothing.
        bytes.resize(LARGEST_PICTURE, 0);
        Ok(Some(bytes))
    };
    let kept = keep_with(&text, &picture);
    assert_eq!(kept.assets.len(), 4);
    assert_eq!(asked.into_inner(), [LARGEST_PICTURE; 4]);
    for n in 4..6 {
        assert!(kept.markdown.contains(&format!("![{n}]({SITE}/{n}.png)")), "{}", kept.markdown);
    }
}

#[test]
fn a_server_that_does_not_answer_is_not_waited_on_for_every_picture() {
    let text: String = (0..5).map(|n| format!("![{n}]({SITE}/{n}.png)\n\n")).collect();
    let asked = RefCell::new(0);
    let picture = |_: &str, _: &str, _: usize| {
        *asked.borrow_mut() += 1;
        Err(DownloadError { message: "timed out".into(), offline: true })
    };
    let kept = keep_with(&text, &picture);
    assert_eq!(asked.into_inner(), MOST_UNANSWERED);
    assert!(kept.unanswered);
    assert_eq!(kept.markdown, text);
}

/// The bundle lists only the picture types its readers accept, told by their
/// bytes, so a server's error page is never saved as a figure.
#[test]
fn a_picture_is_known_by_its_bytes() {
    let drawing = b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";
    assert_eq!(picture_type(drawing), Some(("svg", "image/svg+xml")));
    assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some(("webp", "image/webp")));
    assert_eq!(picture_type(b"GIF89a"), Some(("gif", "image/gif")));
    assert_eq!(picture_type(b"\xff\xd8\xff\xe0"), Some(("jpg", "image/jpeg")));
    assert_eq!(picture_type(b"<!-- x --><!DOCTYPE html><html><svg></svg>"), None);
    assert_eq!(picture_type(b"<!DOCTYPE html><title>Not found</title>"), None);
}
