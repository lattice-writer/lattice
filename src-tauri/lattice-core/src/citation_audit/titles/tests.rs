use super::*;

const OLD: &str = r"\$\textbackslash{}eta\_0\$-RL \& {GR00T}";
const NEW: &str = r"{$\eta_0$}-RL \& {GR00T}";

/// The repair of the entry `key` in `source` changes the bytes of its title
/// value and no others, and taking it back gives the file as it was.
fn repairs_only_the_title(project: &TestProject, source: &str, before: &str, after: &str) {
    project.write_bib(source);
    let found = scan(&project.root).unwrap().title_repairs;
    let found: Vec<_> = found.iter().filter(|repair| repair.key == "mine").collect();
    assert_eq!(found.len(), 1, "{source:?}");
    assert_eq!((found[0].before.as_str(), found[0].after.as_str()), (before, after), "{source:?}");
    let at = source.find("@misc").unwrap();
    let at = at + source[at..].find(before).unwrap();
    let mut expected = source.to_string();
    expected.replace_range(at..at + before.len(), after);

    set_title(&project.root, "references.bib", "mine", before, after).unwrap();
    assert_eq!(project.read_bib(), expected, "{source:?}");
    assert!(scan(&project.root).unwrap().title_repairs.iter().all(|repair| repair.key != "mine"));
    set_title(&project.root, "references.bib", "mine", after, before).unwrap();
    assert_eq!(project.read_bib(), source, "{source:?}");
}

/// Every combination of line ending, delimiters, place of the title among the
/// fields and text around the entry.
#[test]
fn a_repair_changes_no_byte_outside_the_title_value_in_any_layout() {
    let project = TestProject::new();
    // A neighbour with the very same broken title stays as it is.
    let neighbour = format!("@article{{other, title = {{{OLD}}}, author={{B}}}}");
    for newline in ["\n", "\r\n"] {
        for (open, close) in [("{", "}"), ("\"", "\"")] {
            for name in ["title", "Title"] {
                for place in 0..3 {
                    for trailing in ["", ","] {
                        for around in ["", "% kept\n@string{J = \"J\"}\n\n", "\n\n\n  "] {
                            let mut fields = vec!["author = {Doe, Jane}", "year   = 2027"];
                            let title = format!("{name}={open}{OLD}{close}");
                            fields.insert(place, &title);
                            let fields = fields.join(&format!(",{newline}\t"));
                            let source = format!(
                                "{around}@misc{{mine,{newline}\t{fields}{trailing}{newline}}}{around}{neighbour}{newline}"
                            );
                            repairs_only_the_title(&project, &source, OLD, NEW);
                        }
                    }
                }
            }
        }
    }
    repairs_only_the_title(&project, "@misc{mine, title={$η_0$}}\n", "$η_0$", r"{$\eta_0$}");
}

#[test]
fn only_a_broken_title_of_one_entry_is_offered_and_written() {
    let project = TestProject::new();
    let fine = r"@misc{a, title={{$\eta_0$}-RL}}
@misc{b, title={Agents for \$5.82}}
@misc{c, title={A \& B}}
@misc{d, title=macro # {$η$}}
@misc{twice, title={$η$}}
@misc{twice, title={$η$}}
";
    project.write_bib(fine);
    assert_eq!(scan(&project.root).unwrap().title_repairs, []);

    project.write_bib("@misc{e, title={$η$}}\n");
    let write = |before, after| set_title(&project.root, "references.bib", "e", before, after);
    // Neither an arbitrary title nor a stale preview is written.
    assert!(write("$η$", "Another").is_err());
    assert!(write("$ζ$", r"{$\zeta$}").is_err());
    assert_eq!(project.read_bib(), "@misc{e, title={$η$}}\n");
}
