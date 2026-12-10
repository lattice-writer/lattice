use super::*;

/// What a ⌘-click at `position` in `main.typ` opens, the project listing it
/// and then `files` (path, text), and the files the lookup read.
fn opens_reading(
    source: &str,
    position: usize,
    files: &[(&str, &str)],
) -> (Option<Opens>, Vec<String>) {
    let mut project = paths(&["main.typ"]);
    project.extend(files.iter().map(|(path, _)| path.to_string()));
    let mut read = Vec::new();
    let opens = definition_at(source, position, "main.typ", &project, |path| {
        read.push(path.to_string());
        let (_, text) = files.iter().find(|(name, _)| *name == path)?;
        Some(text.to_string())
    });
    (opens, read)
}

fn opens(source: &str, position: usize, files: &[(&str, &str)]) -> Option<Opens> {
    opens_reading(source, position, files).0
}

fn line(path: &str, line: u32) -> Option<Opens> {
    Some(Opens::Line {
        path: path.into(),
        line,
    })
}

#[test]
fn a_later_let_hides_an_earlier_one() {
    let source = "#let title = \"Draft\"\n#title\n#let title = \"Final\"\n#title";
    assert_eq!(
        opens(source, at(source, "#title", 1) + 1, &[]),
        line("main.typ", 3)
    );
    assert_eq!(
        opens(source, at(source, "#title", 0) + 1, &[]),
        line("main.typ", 1)
    );
}

#[test]
fn a_parameter_hides_a_name_of_the_file() {
    let source = "#let body = [Global]\n#let wrap(body) = box(body)";
    assert_eq!(
        opens(source, at(source, "body", 2), &[]),
        line("main.typ", 2)
    );
    assert_eq!(
        opens(source, at(source, "body", 1), &[]),
        line("main.typ", 2)
    );
}

#[test]
fn a_field_a_key_and_an_argument_name_are_no_names() {
    let source = "#let title = [Title]\n#let size = 12pt\n#let entry = (title: [Entry])\n#entry.title\n#text(size: size)[x]\n";
    let project = paths(&["main.typ"]);
    for (needle, skip) in [(".title", 1), ("(title", 1), ("(size", 1)] {
        let position = at(source, needle, 0) + skip;
        assert_eq!(identifier_at(source, position), None, "{needle}");
        assert_eq!(
            clickable_span_at(source, position, "main.typ", &project),
            None,
            "{needle}"
        );
        assert_eq!(opens(source, position, &[]), None, "{needle}");
    }
    assert_eq!(
        opens(source, at(source, ": size", 0) + 2, &[]),
        line("main.typ", 2)
    );
    assert_eq!(
        opens(source, at(source, "#entry", 0) + 1, &[]),
        line("main.typ", 3)
    );
}

#[test]
fn a_loop_variable_is_bound_in_its_body() {
    let source = "#let x = 1\n#for x in (1, 2) [#x]\n";
    assert_eq!(
        opens(source, at(source, "#x]", 0) + 1, &[]),
        line("main.typ", 2)
    );
}

#[test]
fn a_let_in_raw_text_or_a_comment_defines_nothing() {
    let source = "```typ\n#let x = 1\n```\n#let x = 2\n#x";
    assert_eq!(opens(source, source.len() - 1, &[]), line("main.typ", 4));
    let source = "/*\n#let y = 1\n*/\n// #let y = 2\n#let y = 3\n#y\n";
    assert_eq!(
        opens(source, at(source, "#y\n", 0) + 1, &[]),
        line("main.typ", 5)
    );
}

#[test]
fn a_name_opens_in_the_file_it_is_imported_from() {
    let files = [
        ("a.typ", "#let name = [A]\n"),
        ("b.typ", "#let name = [B]\n"),
    ];
    let source = "#import \"b.typ\": name\n#name\n";
    let (found, read) = opens_reading(source, at(source, "#name", 0) + 1, &files);
    assert_eq!(found, line("b.typ", 1));
    assert_eq!(read, vec!["b.typ".to_string()]);
    assert_eq!(
        opens(source, at(source, ": name", 0) + 2, &files),
        line("b.typ", 1)
    );
    let source = "#import \"b.typ\": name as other\n#other\n";
    assert_eq!(
        opens(source, at(source, "#other", 0) + 1, &files),
        line("b.typ", 1)
    );
    let source = "#import \"b.typ\": *\n#name\n";
    assert_eq!(
        opens(source, at(source, "#name", 0) + 1, &files),
        line("b.typ", 1)
    );
}

#[test]
fn a_name_this_file_defines_reads_no_other_file() {
    let source = "#let note = [N]\n#note\n";
    let files = [("other.typ", "#let note = [O]\n")];
    let (found, read) = opens_reading(source, at(source, "#note", 0) + 1, &files);
    assert_eq!(found, line("main.typ", 1));
    assert_eq!(read, Vec::<String>::new());
}

#[test]
fn prose_after_an_inline_context_if_for_or_while_is_no_name() {
    for source in [
        "#let entry = [x]\nPrinted on page #context here().page() of the entry.",
        "#let entry = [x]\n#if true [Draft.] else [Final.] Then the entry follows.\n",
        "#let entry = [x]\n#for i in range(2) [#i ] and the entry follows.\n",
        "#let entry = [x]\n#while false [x] and the entry follows.\n",
    ] {
        let prose = at(source, "the entry", 0) + "the ".len();
        assert_eq!(identifier_at(source, prose), None, "{source}");
        assert_eq!(
            clickable_span_at(source, prose, "main.typ", &[]),
            None,
            "{source}"
        );
        assert_eq!(opens(source, prose, &[]), None, "{source}");
    }
}

#[test]
fn a_caret_just_past_a_name_is_on_it() {
    let style = [("journal-style.typ", "#let journal-entry(body) = body\n")];
    let source = "#show: journal-entry";
    assert_eq!(
        identifier_at(source, source.len()),
        Some("journal-entry".into())
    );
    assert_eq!(
        opens(source, source.len(), &style),
        line("journal-style.typ", 1)
    );
    let source = "#show: journal-entry\n";
    assert_eq!(
        opens(source, source.len() - 1, &style),
        line("journal-style.typ", 1)
    );
}

#[test]
fn a_name_may_hold_any_letter() {
    let source = "#let größe = 12pt\n#text(size: größe)[x]\n";
    let on_r = at(source, "größe", 1) + 1;
    assert_eq!(identifier_at(source, on_r), Some("größe".into()));
    assert_eq!(
        clickable_span_at(source, on_r, "main.typ", &[]),
        Some(32..39)
    );
    assert_eq!(opens(source, on_r, &[]), line("main.typ", 1));
}

#[test]
fn a_file_whose_extension_is_upper_case_is_searched_too() {
    let source = "#show: entry\n";
    let files = [("LIB.TYP", "#let entry(body) = body\n")];
    assert_eq!(
        opens(source, at(source, "entry", 0), &files),
        line("LIB.TYP", 1)
    );
}

#[test]
fn a_word_of_prose_spelled_as_a_name_is_no_name() {
    let source = "#let entry = [x]\nThe entry the journal includes.\n#entry\n";
    let prose = source.find("The entry").unwrap() + "The ".len();
    assert_eq!(identifier_at(source, prose), None);
    assert_eq!(clickable_span_at(source, prose, "main.typ", &[]), None);
    let called = source.rfind("entry").unwrap();
    assert_eq!(identifier_at(source, called), Some("entry".into()));
    assert_eq!(
        clickable_span_at(source, called, "main.typ", &[]),
        Some(called..called + "entry".len())
    );
}

#[test]
fn an_identifier_under_the_pointer_is_found() {
    let source = "#show: journal-entry\n";
    let at = source.find("journal-entry").unwrap() + 4;
    assert_eq!(identifier_at(source, at), Some("journal-entry".into()));
    // A digit is no name's first character.
    let source = "#let one = 1\n";
    assert_eq!(identifier_at(source, source.find('1').unwrap()), None);
}

#[test]
fn a_let_definition_opens_where_it_is_written() {
    let journal = "#show: journal-entry\n";
    let style = [(
        "journal-style.typ",
        "// The style.\n#let journal-entry(body) = {\n  body\n}\n",
    )];
    assert_eq!(
        opens(journal, at(journal, "journal-entry", 0), &style),
        line("journal-style.typ", 2)
    );
}

#[test]
fn a_name_opens_its_own_let_and_not_a_longer_name_it_starts() {
    let source = "#let journal-entry(body) = body\n#let journal = [The journal]\n#journal\n#journal-entry[x]\n";
    assert_eq!(
        opens(source, at(source, "#journal\n", 0) + 1, &[]),
        line("main.typ", 2)
    );
    assert_eq!(
        opens(source, at(source, "#journal-entry", 0) + 1, &[]),
        line("main.typ", 1)
    );
}

#[test]
fn a_name_the_project_never_defines_opens_nothing() {
    let source = "#show: journal-entry\n";
    assert_eq!(opens(source, at(source, "journal-entry", 0), &[]), None);
}

// The tests below each hold a lookup a review of this change found wrong.

#[test]
fn a_let_after_a_bracketed_phrase_stays_in_its_content_block() {
    let source = "#box[\n  Note [1].\n  #let n = 1\n  #n\n]\n#n\n";
    assert_eq!(
        opens(source, at(source, "#n", 0) + 1, &[]),
        line("main.typ", 3)
    );
    assert_eq!(opens(source, at(source, "#n", 1) + 1, &[]), None);
}

#[test]
fn a_closure_parameter_opens_itself() {
    let source = "#let x = 5\n#let f = (x) => x + 1\n#let g = y => y\n#let h = (x)\n";
    assert_eq!(
        opens(source, at(source, "(x)", 0) + 1, &[]),
        line("main.typ", 2)
    );
    assert_eq!(
        opens(source, at(source, "x + 1", 0), &[]),
        line("main.typ", 2)
    );
    assert_eq!(
        opens(source, at(source, "y =>", 0), &[]),
        line("main.typ", 3)
    );
    assert_eq!(
        opens(source, at(source, "(x)", 1) + 1, &[]),
        line("main.typ", 1)
    );
}

#[test]
fn the_name_an_import_renames_opens_in_the_file_it_is_imported_from() {
    let files = [
        ("a.typ", "#let name = [A]\n"),
        ("b.typ", "#let name = [B]\n"),
    ];
    let source = "#import \"b.typ\": name as other\n#other\n";
    assert_eq!(
        opens(source, at(source, ": name", 0) + 2, &files),
        line("b.typ", 1)
    );
}

#[test]
fn a_file_already_read_for_one_name_is_asked_for_another() {
    let files = [("lib.typ", "#let helper = 1\n")];
    let source = "#import \"lib.typ\": helper as h\n#import \"lib.typ\": *\n#h()\n";
    let (found, read) = opens_reading(source, at(source, "#h()", 0) + 1, &files);
    assert_eq!(found, line("lib.typ", 1));
    assert_eq!(read, vec!["lib.typ".to_string()]);
}

#[test]
fn a_destructuring_key_binds_the_name_after_it() {
    let source = "#let books = (Homer: \"Iliad\")\n#let (Homer: h) = books\n#h\n";
    assert_eq!(
        opens(source, at(source, "#h\n", 0) + 1, &[]),
        line("main.typ", 2)
    );
    assert_eq!(opens(source, at(source, "(Homer", 1) + 1, &[]), None);
}
