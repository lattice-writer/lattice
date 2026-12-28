use super::*;

const TITLE: &str = "Debates of the Platonic Representation Hypothesis";

fn run(x: f32, y: f32, width: f32, size: f32, text: &str) -> Run {
    Run { x, y, width, size, bold: false, text: text.to_string() }
}

/// The head of a two-column LaTeX essay, positions as the text reader gave
/// them: a page number above, one author row, affiliations, a date, then prose.
fn title_page() -> Vec<Run> {
    vec![
        run(549.9, 751.9, 4.5, 9.0, "1"),
        run(57.6, 711.6, 400.9, 17.2, TITLE),
        run(57.6, 692.1, 72.9, 10.0, "Sophie L. Wang¹"),
        run(140.9, 692.1, 72.5, 10.0, "R. Preston Hess¹"),
        run(223.8, 692.1, 64.8, 10.0, "Brian Cheung²"),
        run(299.1, 692.1, 56.4, 10.0, "Phillip Isola¹"),
        run(57.4, 677.0, 3.6, 7.3, "1"),
        run(61.6, 673.7, 150.7, 9.0, "Massachusetts Institute of Technology"),
        run(57.6, 664.6, 3.6, 7.3, "2"),
        run(61.7, 661.3, 151.8, 9.0, "University of California, San Francisco"),
        run(57.6, 649.9, 69.4, 9.0, "December 8, 2026"),
        run(72.5, 623.6, 227.0, 10.0, "Perhapsthemostthrillingaspectofscientificresearch"),
        run(420.5, 626.0, 23.5, 8.0, "Events"),
    ]
}

/// A title, then one line under it per entry of `rows`, then the abstract.
fn page(rows: &[&str]) -> Vec<Run> {
    let mut runs = vec![run(100.0, 700.0, 300.0, 17.0, "A Study")];
    let mut y = 660.0;
    for row in rows.iter().chain(&["Abstract"]) {
        runs.push(run(100.0, y, 200.0, 10.0, row));
        y -= 14.0;
    }
    runs
}

fn read(rows: &[&str]) -> Byline {
    byline(page(rows), &["A Study"])
}

#[test]
fn reads_the_authors_and_date_under_the_title() {
    let read = byline(title_page(), &[TITLE]);
    assert_eq!(
        read.authors,
        ["Sophie L. Wang", "R. Preston Hess", "Brian Cheung", "Phillip Isola"]
    );
    assert_eq!(read.year.as_deref(), Some("2026"));
    // Another title means this is not the page's title block.
    assert_eq!(byline(title_page(), &["Another Paper"]), Byline::default());

    let comma_list = read_rows(&["Albert Gu and Tri Dao", "Carnegie Mellon University"]);
    assert_eq!(comma_list, ["Albert Gu", "Tri Dao"]);
    assert_eq!(read_rows(&["Qwen Team"]), ["Qwen Team"]);
}

fn read_rows(rows: &[&str]) -> Vec<String> {
    read(rows).authors
}

#[test]
fn leaves_authors_blank_when_the_title_block_is_not_understood() {
    for rows in [
        // Nothing says the line holds people.
        &["Lessons Learned"][..],
        &["Lessons Learned", "December 2026"],
        // The second row reads like a name and may be an affiliation.
        &["Ada Lovelace", "Analytical Engines", "Example University"],
        // A line that is not understood may hold the rest of the authors.
        &["Ada Lovelace, Alan Turing", "Grace Hopper Kurt Godel Emmy Noether Kay McNulty"],
        &["Example Technical Report", "Example University"],
        &["The Example Organization"],
    ] {
        assert_eq!(read_rows(rows), Vec::<String>::new(), "{rows:?}");
    }
}

#[test]
fn only_a_whole_date_line_gives_the_year() {
    for (line, year) in [
        ("8 December 2026", Some("2026")),
        ("Date: September 7, 2026", Some("2026")),
        ("2026-12-08", Some("2026")),
        ("Received 3 May 2025", None),
        ("Updated December 2026", None),
        ("Published as a conference paper at ICLR 2021", None),
        ("2026", None),
    ] {
        assert_eq!(read(&[line]).year.as_deref(), year, "{line}");
    }
}
