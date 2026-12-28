use super::*;
use crate::papers::test_support::TestProject;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

#[derive(Clone, Copy)]
enum Page {
    /// Ordinary text holding this word.
    Text(&'static str),
    /// A table of contents whose dot leaders are spaced.
    Contents,
    /// One picture over the whole page, as a scanner writes it.
    Scan,
}

fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let image_id = document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1700, "Height" => 2200,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        vec![200; 1700 * 2200],
    ));
    let kids: Vec<Object> = pages
        .iter()
        .map(|page| {
            let content = match page {
                Page::Text(word) => text_operations(
                    &(1..=20)
                        .map(|line| format!("Line {line} of the {word} section reads as prose."))
                        .collect::<Vec<_>>(),
                ),
                Page::Contents => text_operations(
                    &(1..=30)
                        .map(|line| format!("2.{line} Ablation Study{}{line}", " .".repeat(60)))
                        .collect::<Vec<_>>(),
                ),
                Page::Scan => vec![
                    Operation::new("q", vec![]),
                    Operation::new(
                        "cm",
                        [612, 0, 0, 792, 0, 0].into_iter().map(Object::from).collect(),
                    ),
                    Operation::new("Do", vec!["Im0".into()]),
                    Operation::new("Q", vec![]),
                ],
            };
            let content = Content { operations: content }.encode().unwrap();
            let content_id = document.add_object(Stream::new(dictionary! {}, content));
            let resources = match page {
                Page::Scan => dictionary! { "XObject" => dictionary! { "Im0" => image_id } },
                _ => dictionary! { "Font" => dictionary! { "F1" => font_id } },
            };
            document
                .add_object(dictionary! {
                    "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
                    "Resources" => resources,
                })
                .into()
        })
        .collect();
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as i64,
            "Kids" => kids,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }),
    );
    let catalog_id = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

fn text_operations(lines: &[String]) -> Vec<Operation> {
    let mut operations = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 10.into()]),
        Operation::new("Td", vec![40.into(), 750.into()]),
        Operation::new("TL", vec![18.into()]),
    ];
    for line in lines {
        operations.push(Operation::new("Tj", vec![Object::string_literal(line.as_str())]));
        operations.push(Operation::new("T*", vec![]));
    }
    operations.push(Operation::new("ET", vec![]));
    operations
}

#[test]
fn a_scanned_page_is_named_and_the_readable_pages_are_kept() {
    let text = pdf_text(&pdf(&[
        Page::Text("opening"),
        Page::Scan,
        Page::Scan,
        Page::Text("closing"),
        Page::Scan,
    ]))
    .unwrap();
    let gap = text.gap.clone().unwrap();
    assert_eq!((gap.pages.as_slice(), gap.page_count, gap.no_text), (&[2, 3, 5][..], 5, false));
    assert_eq!(gap.page_ranges(), "2–3, 5");
    let body = text.marked_body();
    assert!(body.starts_with("> **Note:** The full text is incomplete: page(s) 2–3, 5 of 5"));
    assert!(body.contains("opening section") && body.contains("closing section"), "{body}");
}

#[test]
fn a_contents_page_with_spaced_dot_leaders_is_read_in_its_place() {
    let text =
        pdf_text(&pdf(&[Page::Text("opening"), Page::Contents, Page::Text("closing")])).unwrap();
    assert_eq!(text.gap, None, "{}", text.body);
    let at = |needle: &str| text.body.find(needle).unwrap_or_else(|| panic!("{}", text.body));
    assert!(at("opening section") < at("Ablation Study"));
    assert!(at("Ablation Study") < at("closing section"));
    assert!(!text.body.contains("<!-- Page"), "{}", text.body);
}

#[test]
fn a_scan_has_no_body_and_says_so() {
    let text = pdf_text(&pdf(&[Page::Scan, Page::Scan])).unwrap();
    assert!(text.body.is_empty() && text.marked_body().is_empty());
    let gap = text.gap.clone().unwrap();
    assert_eq!((gap.pages.as_slice(), gap.no_text), (&[1, 2][..], true));
    assert!(text.require_text().is_err_and(|error| error.contains("text layer")));
}

/// Adding a PDF link: what `cite` and the app's add both run.
#[cfg(unix)]
mod adding_a_link {
    use super::*;
    use crate::commands;
    use crate::papers::import::{import_reference, FullText};
    use crate::papers::library::list_papers;
    use crate::papers::test_support::{fake_raw_bibcite, serve_once, tool_lock, ToolOverride};
    use crate::papers::{HistoryMode, ImportResult};
    use std::fs;
    use std::sync::atomic::AtomicBool;

    fn add(project: &TestProject, url: &str) -> ImportResult {
        let cancel = AtomicBool::new(false);
        import_reference(&project.root, url, HistoryMode::Record, FullText::Save, &|_| {}, &cancel)
            .unwrap()
    }

    #[test]
    fn a_partly_scanned_pdf_is_added_with_its_missing_pages_named() {
        let _lock = tool_lock();
        let (url, server) = serve_once(pdf(&[Page::Text("opening"), Page::Scan]));
        let project = TestProject::new("");
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let added = add(&project, &url);
        server.join().unwrap();
        assert_eq!(added.text_gap.as_ref().unwrap().pages, [2]);
        let text = fs::read_to_string(project.root.join(&added.paper_path)).unwrap();
        assert!(text.contains("page(s) 2 of 2") && text.contains("opening section"), "{text}");
        assert!(list_papers(&project.root).unwrap()[0].has_full_text);
        // Adding it again still says so, from what was kept.
        assert_eq!(add(&project, &url).text_gap, added.text_gap);
    }

    #[test]
    fn a_scanned_pdf_keeps_its_entry_and_original() {
        let _lock = tool_lock();
        let bytes = pdf(&[Page::Scan, Page::Scan]);
        let (url, server) = serve_once(bytes.clone());
        let project = TestProject::new("");
        let _bibcite = ToolOverride::set(&commands::BIBCITE, &fake_raw_bibcite(&project.parent));
        let added = add(&project, &url);
        server.join().unwrap();
        assert!(added.citation_key.is_some() && added.paper_path.is_empty());
        assert!(added.text_gap.as_ref().unwrap().no_text);
        assert!(project.bibliography().contains(&url));
        let papers = list_papers(&project.root).unwrap();
        assert_eq!(papers.len(), 1);
        assert!(!papers[0].has_full_text && papers[0].has_local_pdf);
        let kept = project.root.join(format!(".research/papers/{}/original.pdf", added.arxiv_id));
        assert_eq!(fs::read(kept).unwrap(), bytes);
        // The server has answered its one request: the kept bundle is reused.
        let again = add(&project, &url);
        assert!(again.already_imported);
        assert_eq!(again.text_gap, added.text_gap);
    }
}
