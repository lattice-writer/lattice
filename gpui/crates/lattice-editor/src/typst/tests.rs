use super::*;

mod names;
mod swatches;

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| path.to_string()).collect()
}

/// The offset of the `nth` (from 0) `needle` in `source`.
fn at(source: &str, needle: &str, nth: usize) -> usize {
    source
        .match_indices(needle)
        .nth(nth)
        .expect("the needle is in the source")
        .0
}

/// `target_at` with `position` on the first character of `needle`.
fn target(source: &str, needle: &str, document: &str, project: &[&str]) -> Option<String> {
    target_at(source, at(source, needle, 0), document, &paths(project))
}

#[test]
fn an_include_opens_the_file_it_names() {
    let source = "#include \"entries/2026-12-07-one.typ\"\n";
    assert_eq!(
        target(
            source,
            "entries/2026-12-07-one.typ",
            "journal.typ",
            &["journal.typ", "entries/2026-12-07-one.typ"]
        ),
        Some("entries/2026-12-07-one.typ".into())
    );
}

#[test]
fn a_path_is_read_from_the_folder_of_the_file_that_writes_it() {
    let source = "#include \"two.typ\"\n";
    assert_eq!(
        target(
            source,
            "two.typ",
            "entries/one.typ",
            &["entries/one.typ", "entries/two.typ"]
        ),
        Some("entries/two.typ".into())
    );
}

#[test]
fn a_path_that_starts_with_a_slash_is_read_from_the_project() {
    let source = "#import \"/lib/template.typ\": *\n";
    assert_eq!(
        target(
            source,
            "/lib/template.typ",
            "entries/one.typ",
            &["lib/template.typ"]
        ),
        Some("lib/template.typ".into())
    );
}

#[test]
fn a_called_import_and_an_image_are_paths_too() {
    let source = "#import(\"lib.typ\")\n#image(\"fig/model.png\")\n";
    assert_eq!(
        target(source, "lib.typ", "main.typ", &["lib.typ"]),
        Some("lib.typ".into())
    );
    assert_eq!(
        target(source, "fig/model.png", "main.typ", &["fig/model.png"]),
        Some("fig/model.png".into())
    );
}

// A review of this change found only `image` among the calls that read a
// project file.
#[test]
fn a_bibliography_and_a_data_file_are_paths_too() {
    let source = "#let runs = csv(\"data/runs.csv\")\n#let meta = json(\"meta.json\")\n#bibliography(\"refs.bib\")\n";
    let project = ["main.typ", "data/runs.csv", "meta.json", "refs.bib"];
    for path in ["data/runs.csv", "meta.json", "refs.bib"] {
        assert_eq!(
            target(source, path, "main.typ", &project),
            Some(path.into()),
            "{path}"
        );
    }
}

#[test]
fn an_image_written_bare_inside_a_figure_is_a_path_too() {
    let source =
        "#figure(\n  image(\"../assets/plot.png\", width: 95%),\n  caption: [A plot.],\n)\n";
    assert_eq!(
        target(
            source,
            "../assets/plot.png",
            "entries/one.typ",
            &["entries/one.typ", "assets/plot.png"]
        ),
        Some("assets/plot.png".into())
    );
}

#[test]
fn a_click_away_from_the_path_opens_nothing() {
    let source = "#include \"one.typ\"\n";
    assert_eq!(target(source, "#include", "main.typ", &["one.typ"]), None);
    assert_eq!(
        target_at(source, source.len() - 1, "main.typ", &paths(&["one.typ"])),
        None
    );
}

#[test]
fn a_path_that_climbs_out_of_the_project_opens_nothing() {
    let source = "#include \"../../etc/passwd\"\n";
    assert_eq!(target(source, "../../etc/passwd", "a/one.typ", &[]), None);
}

#[test]
fn a_path_the_project_lists_under_another_case_opens_that_file() {
    let source = "#include \"Entries/One.typ\"\n";
    assert_eq!(
        target(source, "Entries/One.typ", "main.typ", &["entries/one.typ"]),
        Some("entries/one.typ".into())
    );
}

#[test]
fn a_path_the_project_does_not_list_is_kept_as_written() {
    let source = "#include \"missing/one.typ\"\n";
    assert_eq!(
        target(source, "missing/one.typ", "main.typ", &["main.typ"]),
        Some("missing/one.typ".into())
    );
}

#[test]
fn a_url_is_no_path_in_the_project() {
    let source = "#image(\"https://example.com/fig.png\")\n";
    assert_eq!(
        target(source, "https://example.com/fig.png", "main.typ", &[]),
        None
    );
}

#[test]
fn a_package_import_is_no_path_in_the_project() {
    let source = "#import \"@local/satz:0.2.1\": *\n#import \"@preview/cetz:0.3.1\"\n";
    assert_eq!(
        target(source, "@local/satz:0.2.1", "main.typ", &["main.typ"]),
        None
    );
    assert_eq!(
        target(source, "@preview/cetz:0.3.1", "main.typ", &["main.typ"]),
        None
    );
}

#[test]
fn the_word_image_in_a_string_starts_no_path() {
    let source =
        "#show figure.where(kind: \"image\"): set align(left)\n#include \"chapters/one.typ\"";
    let project = ["main.typ", "chapters/one.typ"];
    assert_eq!(
        target(source, "chapters/one.typ", "main.typ", &project),
        Some("chapters/one.typ".into())
    );
    assert_eq!(target(source, "align", "main.typ", &project), None);
}

#[test]
fn a_quoted_word_after_image_in_prose_is_no_path() {
    let source = "Select the image \"Cover\" first.";
    assert_eq!(target(source, "Cover", "main.typ", &["main.typ"]), None);
}

#[test]
fn image_names_a_file_only_as_a_call_with_the_path_first_on_one_line() {
    let source =
        "#image \"fig.png\"\n#image(\"fig/\nplot.png\")\n#image(width: 50%, \"wide.png\")\n";
    let project = ["main.typ", "fig.png", "fig/plot.png", "wide.png"];
    assert_eq!(target(source, "fig.png", "main.typ", &project), None);
    assert_eq!(target(source, "plot.png", "main.typ", &project), None);
    assert_eq!(target(source, "wide.png", "main.typ", &project), None);
}

#[test]
fn a_path_in_a_comment_opens_nothing() {
    let source = "// #include \"old.typ\"\n/* #image(\"fig.png\") */\n";
    let project = ["main.typ", "old.typ", "fig.png"];
    assert_eq!(target(source, "old.typ", "main.typ", &project), None);
    assert_eq!(target(source, "fig.png", "main.typ", &project), None);
    let on_path = at(source, "old.typ", 0) + 2;
    assert_eq!(
        clickable_span_at(source, on_path, "main.typ", &paths(&project)),
        None
    );
}

#[test]
fn only_a_path_or_name_that_opens_is_underlined() {
    let source = "#include \"entries/one.typ\"\nplain words\n#let here = 1\n";
    let paths = vec!["entries/one.typ".to_string()];
    let at_path = source.find("entries/one.typ").unwrap() + 2;
    assert!(clickable_span_at(source, at_path, "main.typ", &paths).is_some());
    let at_word = source.find("words").unwrap();
    assert_eq!(clickable_span_at(source, at_word, "main.typ", &paths), None);
    let at_name = source.find("here").unwrap();
    assert!(clickable_span_at(source, at_name, "main.typ", &paths).is_some());
}

#[test]
fn a_path_the_project_does_not_hold_is_not_underlined() {
    let source = "#include \"gone/one.typ\"\n";
    let at = source.find("gone/one.typ").unwrap() + 2;
    assert_eq!(clickable_span_at(source, at, "main.typ", &[]), None);
}

#[test]
fn the_span_under_the_pointer_is_the_path_or_the_name() {
    let source =
        "#include \"entries/one.typ\"\n#let journal-entry(body) = body\n#show: journal-entry\n";
    let project = paths(&["main.typ", "entries/one.typ"]);
    let on_path = at(source, "entries/one.typ", 0) + 3;
    assert_eq!(
        clickable_span_at(source, on_path, "main.typ", &project),
        Some(10..25)
    );
    let on_name = at(source, "journal-entry", 1) + 2;
    assert_eq!(
        clickable_span_at(source, on_name, "main.typ", &project),
        Some(66..79)
    );
}

#[test]
fn a_kept_source_answers_past_the_places_it_keeps() {
    let filler = "x\n".repeat(70_000);
    let text =
        format!("#let entry = [x]\n{filler}Page #context here().page() of the entry.\n#entry\n");
    let mut source = Source::new(text);
    for _ in 0..2 {
        assert_eq!(source.clickable_span_at(140_052, "main.typ", &[]), None);
        assert_eq!(
            source.clickable_span_at(140_060, "main.typ", &[]),
            Some(140_060..140_065)
        );
        assert_eq!(source.clickable_span_at(5, "main.typ", &[]), Some(5..10));
    }
}
