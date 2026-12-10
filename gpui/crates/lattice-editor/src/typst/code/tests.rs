use super::*;

/// The mode at the first character of the `nth` (from 0) `needle`.
fn mode(source: &str, needle: &str, nth: usize) -> Mode {
    let at = source
        .match_indices(needle)
        .nth(nth)
        .expect("the needle is in the source")
        .0;
    mode_at(source, at)
}

#[test]
fn prose_is_markup_and_a_name_after_a_hash_is_code() {
    let source = "#let entry = [x]\nThe entry the journal includes.\n#entry\n";
    assert_eq!(mode(source, "entry", 0), Mode::Code);
    assert_eq!(mode(source, "entry", 1), Mode::Markup);
    assert_eq!(mode(source, "entry", 2), Mode::Code);
}

#[test]
fn a_statement_runs_to_the_end_of_its_line() {
    let source = "#show: journal-entry\njournal-entry in prose\n";
    assert_eq!(mode(source, "journal-entry", 0), Mode::Code);
    assert_eq!(mode(source, "journal-entry", 1), Mode::Markup);
}

#[test]
fn an_expression_runs_as_far_as_its_fields_and_arguments() {
    let source = "#entry.title(full: true) and the title, #entry, entry\n";
    assert_eq!(mode(source, "title", 0), Mode::Code);
    assert_eq!(mode(source, "full", 0), Mode::Code);
    assert_eq!(mode(source, "title", 1), Mode::Markup);
    assert_eq!(mode(source, "entry", 1), Mode::Code);
    assert_eq!(mode(source, "entry", 2), Mode::Markup);
}

#[test]
fn a_content_block_in_code_is_markup_again() {
    let source = "#figure(\n  image(\"plot.png\", width: 95%),\n  caption: [A plot of the entry.],\n)\nentry\n";
    assert_eq!(mode(source, "image", 0), Mode::Code);
    assert_eq!(mode(source, "caption", 0), Mode::Code);
    assert_eq!(mode(source, "entry", 0), Mode::Markup);
    assert_eq!(mode(source, "entry", 1), Mode::Markup);
}

// A review of this change found the block ended at the phrase's `]`;
// Typst pairs a `[` in prose with the next `]`.
#[test]
fn a_bracketed_phrase_in_a_content_block_is_prose() {
    let source = "#figure(caption: [See [1] for details], kind)\n";
    assert_eq!(mode(source, "details", 0), Mode::Markup);
    assert_eq!(mode(source, "kind", 0), Mode::Code);
}

#[test]
fn a_code_block_is_code_over_its_lines() {
    let source =
        "#let journal-entry(body) = {\n  set text(size: 11pt)\n  helper(body)\n}\nhelper\n";
    assert_eq!(mode(source, "helper", 0), Mode::Code);
    assert_eq!(mode(source, "helper", 1), Mode::Markup);
}

#[test]
fn strings_comments_and_raw_text_hold_no_names() {
    let source = "#let s = \"a [ helper\"\nhelper\n// #helper\n/* #helper */ `#helper` https://example.com #helper\n";
    assert_eq!(mode(source, "helper", 0), Mode::Text);
    assert_eq!(mode(source, "helper", 1), Mode::Markup);
    assert_eq!(mode(source, "helper", 2), Mode::Text);
    assert_eq!(mode(source, "helper", 3), Mode::Text);
    assert_eq!(mode(source, "helper", 4), Mode::Text);
    // The link's `//` starts no comment, so the `#` after it embeds.
    assert_eq!(mode(source, "helper", 5), Mode::Code);
}

#[test]
fn maths_is_its_own_mode() {
    let source = "$ alpha + #entry $ entry\n";
    assert_eq!(mode(source, "alpha", 0), Mode::Math);
    assert_eq!(mode(source, "entry", 0), Mode::Code);
    assert_eq!(mode(source, "entry", 1), Mode::Markup);
}

#[test]
fn a_statement_in_a_content_block_ends_with_it() {
    let source = "#box[#let y = 1] y\n";
    assert_eq!(mode(source, "y", 0), Mode::Code);
    assert_eq!(mode(source, "y", 1), Mode::Markup);
}

#[test]
fn prose_after_an_inline_context_if_for_or_while_is_markup() {
    // Only `let`, `set`, `show`, `import`, `include` and `return` run to
    // their line's end; these end with their body or expression.
    let source = "#let entry = [x]\nPrinted on page #context here().page() of the entry.\n";
    assert_eq!(mode(source, "here", 0), Mode::Code);
    assert_eq!(mode(source, "page", 1), Mode::Code);
    assert_eq!(mode(source, "entry", 1), Mode::Markup);
    let source = "#if true [Draft.] else [Final.] Then the entry follows.\n";
    assert_eq!(mode(source, "true", 0), Mode::Code);
    assert_eq!(mode(source, "Draft", 0), Mode::Markup);
    assert_eq!(mode(source, "entry", 0), Mode::Markup);
    let source = "#for i in range(2) [#i ] and the entry follows.\n";
    assert_eq!(mode(source, "range", 0), Mode::Code);
    assert_eq!(mode(source, "entry", 0), Mode::Markup);
    let source = "#while false [x] and the entry follows.\n";
    assert_eq!(mode(source, "false", 0), Mode::Code);
    assert_eq!(mode(source, "entry", 0), Mode::Markup);
}

#[test]
fn a_nested_block_comment_ends_with_its_last_close() {
    let source = "/* a /* b */ #let fake = 1 */\nfake\n";
    assert_eq!(mode(source, "fake", 0), Mode::Text);
    assert_eq!(mode(source, "fake", 1), Mode::Markup);
}
