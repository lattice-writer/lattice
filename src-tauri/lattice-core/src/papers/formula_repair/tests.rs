//! What the formula repair may change, from its own rules: an edited or
//! annotated paper is never rewritten, text holding no doubled formula
//! stays byte for byte, and repairing twice is repairing once.

use super::*;
use crate::papers::test_support::TestProject;
use crate::project::EditorComment;
use std::collections::BTreeMap;
use std::time::Duration;

const ID: &str = "2612.00001";
const OLD_CONVERTER: &str = "arxiv2markdown @ git+https://github.com/leo1oel/arxiv2md.git@a4bd5f876483cfce17daae5039f1b54f34092766";

// As an earlier arxiv2md and the import's own normalization stored a paper.
const OLD: &str = r##"---
title: "Why does π 0 \\pi_{0} forget? ✓"
url: "https://arxiv.org/abs/2612.00001"
---

## Contents
- [1 Top- k k spectra](#1-top-k-k-spectra)
  - [1.1 The case π 0.5 \pi_{0.5}](#1-1-the-case-π-0-5-pi-0-5)

## Abstract

Abstract We fix k k and study π 0 \pi_{0} , which costs $5 or less.

Nothing else here.

## 1 Top- k k spectra

With $k$ in hand, see [the case](#1-1-the-case-π-0-5-pi-0-5) and the filename file_name.

### 1.1 The case π 0.5 \pi_{0.5}
"##;

const FIXED: &str = r##"---
title: "Why does $\\pi_{0}$ forget? ✓"
url: "https://arxiv.org/abs/2612.00001"
---

## Contents
- [1 Top- $k$ spectra](#1-top-k-spectra)
  - [1.1 The case $\pi_{0.5}$](#1-1-the-case-pi-0-5)

## Abstract

Abstract We fix k k and study π 0 \pi_{0} , which costs $5 or less.

Nothing else here.

## 1 Top- $k$ spectra

With $k$ in hand, see [the case](#1-1-the-case-pi-0-5) and the filename file_name.

### 1.1 The case $\pi_{0.5}$
"##;

fn metadata(markdown: &str, converter: &str) -> PaperMetadata {
    let title = parse_title(markdown).unwrap_or_default();
    PaperMetadata::new(ID, ID, title, converter, "arxiv-html", "", markdown)
}

fn project(markdown: &str, converter: &str) -> TestProject {
    let project = TestProject::new("");
    project.write_bundle(markdown, &metadata(markdown, converter));
    project
}

fn read(project: &TestProject, file: &str) -> String {
    fs::read_to_string(project.root.join(format!(".research/papers/{ID}/{file}"))).unwrap()
}

/// Every file of the project but Lattice's cache, by path.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !path.ends_with(".research/cache") {
                    dirs.push(path);
                }
            } else {
                found.insert(path.strip_prefix(root).unwrap().into(), fs::read(&path).unwrap());
            }
        }
    }
    found
}

fn note(id: &str, text: &str, quote: &str) -> EditorComment {
    let at = text.find(quote).unwrap();
    let from = text[..at].encode_utf16().count() as u32;
    serde_json::from_value(serde_json::json!({
        "id": id, "path": format!(".research/papers/{ID}/paper.md"),
        "from": from, "to": from + quote.encode_utf16().count() as u32,
        "quote": quote, "body": "", "authorId": "a", "authorName": "A",
        "createdAt": "1", "updatedAt": "1",
    }))
    .unwrap()
}

fn annotate(project: &TestProject, comments: &[EditorComment]) {
    let file = serde_json::json!({"schemaVersion": 2, "rounds": [], "annotations": comments});
    project.write(".research/annotations.json", &file.to_string());
}

#[test]
fn an_untouched_paper_is_repaired_once_with_its_links_and_hash() {
    let project = project(OLD, OLD_CONVERTER);
    let mut named = metadata(OLD, OLD_CONVERTER);
    named.citation_key = "doe2026".into();
    project.write_bundle(OLD, &named);
    annotate(&project, &[]);
    let before = files(&project.root);
    assert_eq!(papers_awaiting_formula_repair(&project.root), [ID]);
    assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(true));

    // The abstract's second line says "costs $5", whose lone dollar leaves the
    // whole line as it was.
    assert_eq!(read(&project, "paper.md"), FIXED);
    // The two files and no others: no copy is kept, no annotation is written.
    let after = files(&project.root);
    let changed: Vec<_> = after
        .iter()
        .filter(|(path, bytes)| before.get(*path) != Some(*bytes))
        .map(|(path, _)| path.to_string_lossy().replace('\\', "/"))
        .collect();
    let bundle = format!(".research/papers/{ID}");
    assert_eq!(changed, [format!("{bundle}/metadata.json"), format!("{bundle}/paper.md")]);
    assert_eq!(after.len(), before.len());
    let stored = PaperMetadata::read(&project.root.join(format!(".research/papers/{ID}"))).unwrap();
    assert_eq!(stored.paper_sha256, sha256_hex(FIXED));
    assert_eq!(stored.title, r"Why does $\pi_{0}$ forget? ✓");
    assert!(papers_awaiting_formula_repair(&project.root).is_empty());

    // Tried once: the old text put back is left alone.
    project.write_bundle(OLD, &metadata(OLD, OLD_CONVERTER));
    assert!(papers_awaiting_formula_repair(&project.root).is_empty());
    assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(false));
    assert_eq!(read(&project, "paper.md"), OLD);
}

#[test]
fn an_abstract_and_a_label_are_read_with_care() {
    let old = "## Abstract\n\nAbstract We fix k k and π 0 \\pi_{0} .\n\n## Appendix A A bound on A A\n\nHere $k$ and $A$ .\n";
    let fixed = "## Abstract\n\nAbstract We fix $k$ and $\\pi_{0}$ .\n\n## Appendix A A bound on $A$\n\nHere $k$ and $A$ .\n";
    assert_eq!(text::apply(old, &text::repairs(old, heading_slug)), fixed);
}

/// A repair that leaves an abstract line starting with maths must not turn it
/// into body text, whose `$k$` would then vouch for "k k" on a second pass.
#[test]
fn a_repaired_abstract_line_stays_abstract() {
    let old = "## Notes k k\n\n## Abstract\n\nπ 0 \\pi_{0} has $k$ .\n";
    let once = text::apply(old, &text::repairs(old, heading_slug));
    assert_eq!(once, "## Notes k k\n\n## Abstract\n\n$\\pi_{0}$ has $k$ .\n");
    assert_eq!(text::repairs(&once, heading_slug), []);
}

#[test]
fn a_title_an_earlier_version_recorded_with_its_escapes_is_updated() {
    let old = OLD.replace("π 0 \\\\pi_{0}", "β \\\\beta");
    let project = project(&old, OLD_CONVERTER);
    let mut named = metadata(&old, OLD_CONVERTER);
    named.citation_key = "doe2026".into();
    named.title = r"Why does β \\beta forget? ✓".into();
    project.write_bundle(&old, &named);
    assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(true));
    let stored = PaperMetadata::read(&project.root.join(format!(".research/papers/{ID}"))).unwrap();
    assert_eq!(stored.title, r"Why does $\beta$ forget? ✓");
}

/// A save under way when the repair reaches its last look: the repair waits for
/// it, then sees what it wrote, an edit or a new annotation.
#[test]
fn a_save_under_way_holds_the_repair_off_and_is_kept() {
    let newer = format!("{OLD}\nTyped meanwhile.\n");
    for annotated in [false, true] {
        let project = project(OLD, OLD_CONVERTER);
        let repair = prepare_formula_repair(&project.root, ID).unwrap().unwrap();
        let saves = crate::project::saves_lock(&project.root);
        let saving = saves.lock().unwrap();
        let root = project.root.clone();
        let commit = std::thread::spawn(move || commit_formula_repair(&root, &repair));
        std::thread::sleep(Duration::from_millis(200));
        let expected = if annotated {
            annotate(&project, &[note("n", OLD, "Nothing")]);
            OLD
        } else {
            project.write(&format!(".research/papers/{ID}/paper.md"), &newer);
            &newer
        };
        drop(saving);
        assert_eq!(commit.join().unwrap(), Ok(false), "{annotated}");
        assert_eq!(read(&project, "paper.md"), expected, "{annotated}");
    }
}

/// An editor's save, a written file and the annotations wait while their own
/// project's saves are held, and another project's do not.
#[test]
fn only_the_same_projects_saves_wait() {
    let held = project(OLD, OLD_CONVERTER);
    let other = project(OLD, OLD_CONVERTER);
    let save = |root: PathBuf| {
        let (edit, write) = (root.clone(), root.clone());
        [
            std::thread::spawn(move || {
                crate::project::apply_editor_transaction(
                    &edit,
                    "main.tex".into(),
                    "new".into(),
                    None,
                    None,
                )
                .map(|_| ())
            }),
            std::thread::spawn(move || crate::project::write_text(&write, "notes.tex", "written")),
            std::thread::spawn(move || {
                crate::project::write_annotations(&root, Vec::new(), Vec::new(), 1)
            }),
        ]
    };
    held.write("main.tex", "old");
    other.write("main.tex", "old");
    let saves = crate::project::saves_lock(&held.root);
    let saving = saves.lock().unwrap();
    let waiting = save(held.root.clone());
    let free = save(other.root.clone());
    // Bounded, so a lock shared between projects fails here rather than hangs.
    for _ in 0..500 {
        if free.iter().all(|save| save.is_finished()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(free.iter().all(|save| save.is_finished()));
    assert!(waiting.iter().all(|save| !save.is_finished()));
    for save in free {
        assert_eq!(save.join().unwrap(), Ok(()));
    }
    drop(saving);
    for save in waiting {
        assert_eq!(save.join().unwrap(), Ok(()));
    }
}

#[test]
fn a_write_that_fails_leaves_the_text_and_its_record() {
    for failing in ["paper.md", "metadata.json"] {
        let project = project(OLD, OLD_CONVERTER);
        let before = files(&project.root);
        FAILING.with(|cell| cell.set(Some(failing)));
        assert!(repair_formulas_unasked(&project.root, ID).is_err(), "{failing}");
        FAILING.with(|cell| cell.set(None));
        assert_eq!(files(&project.root), before, "{failing}");
        // The failure was the one try.
        assert!(papers_awaiting_formula_repair(&project.root).is_empty(), "{failing}");
    }
}

/// Every combination of what the writer may have done to a paper and who
/// wrote it: 3 converters × edited × 3 states of the annotations × tried.
#[test]
fn only_an_untouched_earlier_conversion_is_rewritten_unasked() {
    for converter in [OLD_CONVERTER, ARXIV2MD.requirement, "pdf-inspector@1.17.0"] {
        for edited in [false, true] {
            for annotations in ["none", "on the paper", "unreadable"] {
                for tried in [false, true] {
                    let project = project(OLD, converter);
                    let mut stored = OLD.to_string();
                    if edited {
                        stored.push_str("\nMy own note.\n");
                        project.write(&format!(".research/papers/{ID}/paper.md"), &stored);
                    }
                    match annotations {
                        "on the paper" => annotate(&project, &[note("n", &stored, "Nothing")]),
                        "unreadable" => {
                            project.write(".research/annotations.json", "{");
                        }
                        _ => {}
                    }
                    if tried {
                        record_attempt(&project.root, TRIED, ID, REPAIR);
                    }
                    let expected =
                        converter == OLD_CONVERTER && !edited && annotations == "none" && !tried;
                    let case = format!("{converter} {edited} {annotations} {tried}");
                    let before = files(&project.root);
                    let listed = !papers_awaiting_formula_repair(&project.root).is_empty();
                    assert_eq!(listed, expected, "{case}");
                    assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(expected), "{case}");
                    assert_eq!(read(&project, "paper.md") != stored, expected, "{case}");
                    // A paper left alone keeps every file, its record and notes too.
                    assert!(expected || files(&project.root) == before, "{case}");
                }
            }
        }
    }
}

#[test]
fn a_paper_changed_since_it_was_read_is_not_written() {
    let path = format!(".research/papers/{ID}/paper.md");
    for change in ["text", "record", "note"] {
        let project = project(OLD, OLD_CONVERTER);
        let repair = prepare_formula_repair(&project.root, ID).unwrap().unwrap();
        match change {
            "text" => {
                project.write(&path, &format!("{OLD}\nTyped meanwhile.\n"));
            }
            "record" => {
                let mut named = metadata(OLD, OLD_CONVERTER);
                named.citation_key = "meanwhile".into();
                named.write(&project.root.join(format!(".research/papers/{ID}"))).unwrap();
            }
            _ => annotate(&project, &[note("n", OLD, "url")]),
        }
        let kept = files(&project.root);
        assert_eq!(commit_formula_repair(&project.root, &repair), Ok(false), "{change}");
        assert_eq!(files(&project.root), kept, "{change}");
    }
}

#[cfg(unix)]
#[test]
fn a_linked_text_or_record_is_left_alone_and_other_links_stay() {
    for linked in ["paper.md", "metadata.json", "figure.png"] {
        let project = project(OLD, OLD_CONVERTER);
        let dir = project.root.join(format!(".research/papers/{ID}"));
        let target = project.root.join("elsewhere");
        match linked {
            "figure.png" => fs::write(&target, "png").unwrap(),
            _ => fs::rename(dir.join(linked), &target).unwrap(),
        }
        std::os::unix::fs::symlink(&target, dir.join(linked)).unwrap();
        let before = fs::read(&target).unwrap();

        let expected = linked == "figure.png";
        assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(expected), "{linked}");
        assert!(dir.join(linked).is_symlink(), "{linked}");
        assert_eq!(fs::read(&target).unwrap(), before, "{linked}");
    }
}

#[test]
fn an_older_download_with_no_key_stays_joined_by_its_title() {
    let title = r"Why does π 0 \pi_{0} forget? ✓";
    let project = TestProject::new(&format!("@misc{{doe, title={{{title}}}}}\n"));
    project.write_bundle(OLD, &metadata(OLD, OLD_CONVERTER));
    let joined = || {
        let listed = crate::papers::list_papers(&project.root).unwrap();
        listed
            .iter()
            .map(|paper| (paper.citation_key.clone(), paper.has_full_text))
            .collect::<Vec<_>>()
    };
    let before = joined();
    assert_eq!(before, [(Some("doe".to_string()), true)]);
    assert_eq!(repair_formulas_unasked(&project.root, ID), Ok(true));
    assert_eq!(joined(), before);
}

fn repaired(old: &str) -> String {
    text::apply(old, &text::repairs(old, heading_slug))
}

#[test]
fn only_the_doubled_formula_is_replaced() {
    // A mark the LaTeX does not draw is the title's own, joined to it or not,
    // and a group is never cut short.
    assert_eq!(repaired("## Models & π 0 \\pi_{0}\n"), "## Models & $\\pi_{0}$\n");
    assert_eq!(repaired("## Models &π 0 \\pi_{0}\n"), "## Models &π 0 \\pi_{0}\n");
    assert_eq!(repaired("## Square x 2 x^{ 2 }\n"), "## Square $x^{ 2 }$\n");
    // A space beside the formula stays, and a table's bar is not part of it.
    assert_eq!(repaired("## Model  π 0 \\pi_{0}\n"), "## Model  $\\pi_{0}$\n");
    assert_eq!(repaired("## The α \\alpha  case\n"), "## The $\\alpha$  case\n");
    let table = "## Abstract\n\nα \\alpha| Result\n";
    assert_eq!(repaired(table), table);
    // Inside display maths and code nothing is read or relinked. The body's
    // `$A$` would vouch for "A A" anywhere else.
    let body = "\n## Notes\n\nHere $A$ .\n";
    assert_eq!(
        repaired(&format!("## Abstract\n\nA A\n{body}")),
        format!("## Abstract\n\n$A$\n{body}")
    );
    for protected in [
        "$$\nA A\n$$",
        "`a code span\nA A`",
        "``keep ` A A ` here``",
        "````\n```\nA A\n````",
        "~~~~\n~~~\nA A\n~~~~",
        "    A A",
    ] {
        let kept = format!("## Abstract\n\n{protected}\n{body}");
        assert_eq!(repaired(&kept), kept, "{protected}");
    }
    // A formula written only as code says nothing of the words above it.
    for code in ["Run `$Bye$` now.", "    $Bye$", "> ```\n> $Bye$\n> ```"] {
        let kept = format!("## Bye Bye\n\n{code}\n");
        assert_eq!(repaired(&kept), kept, "{code}");
    }
    assert_eq!(repaired("## Bye Bye\n\nHere $Bye$ .\n"), "## $Bye$\n\nHere $Bye$ .\n");
    // A `$$` the converter left unpaired does not hide the headings after it.
    assert_eq!(
        repaired("$$\nx.$$\\end{array}\n$$\n\n## Order α \\alpha\n"),
        "$$\nx.$$\\end{array}\n$$\n\n## Order $\\alpha$\n"
    );
    assert_eq!(
        repaired("## The k k case\n\n``[a](#the-k-k-case)`` and [a](#the-k-k-case), $k$\n"),
        "## The $k$ case\n\n``[a](#the-k-k-case)`` and [a](#the-k-case), $k$\n"
    );
    // A label's capital stays a label once the label itself was repaired.
    let once = repaired("## Model Model A A bound\n\n$Model$ and $A$\n");
    assert_eq!(once, "## $Model$ A A bound\n\n$Model$ and $A$\n");
    assert_eq!(repaired(&once), once);
    // In the title line only the formula changes, and a link there is text.
    let old = "---\ntitle: \"A \\\"b\\\" k k [ref](#test-k-k)\"\n---\n\n## Test k k\n\n$k$\n";
    let edits = text::repairs(old, heading_slug);
    assert!(edits.iter().all(|edit| !edit.text.contains("ref")), "{edits:?}");
    let new = text::apply(old, &edits);
    assert!(new.contains("[ref](#test-k-k)\"\n"), "{new}");
    assert!(new.contains("## Test $k$\n"), "{new}");
}

#[test]
fn a_dollar_written_as_code_opens_no_maths() {
    let kept = "## Abstract\n\n`$` and $x A A y$ then `$`\n\n## Notes\n\nHere $A$ .\n";
    assert_eq!(repaired(kept), kept);
}

#[test]
fn code_indented_in_a_quote_vouches_for_nothing() {
    let kept = "## Bye Bye\n\n>     $Bye$\n";
    assert_eq!(repaired(kept), kept);
}

#[test]
fn a_link_written_as_an_indented_example_stays() {
    // A nested list entry, indented as deep, still follows its heading.
    assert_eq!(
        repaired("## The k k case\n\n    [a](#the-k-k-case)\n    - [a](#the-k-k-case)\n\n$k$\n"),
        "## The $k$ case\n\n    [a](#the-k-k-case)\n    - [a](#the-k-case)\n\n$k$\n"
    );
}

/// A fixed xorshift generator, so every run reads the same documents.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

const SEED: u64 = 0x1314;
const CASES: usize = 4000;

/// Words a paper holds that are not a doubled formula, however they repeat,
/// then two letters that are one when they stand twice.
const PROSE: [&str; 15] = [
    "the",
    "Appendix",
    "filename",
    "file_name",
    "22,000",
    "$k$",
    "$A$",
    "`x x_1`",
    "\\$5",
    "(2024)",
    "-",
    "A",
    "k",
    "Model",
    "$Model$",
];
const NEVER_DOUBLED: usize = 11;
/// Formulas as a page shows them and as LaTeX.
const SHOWN: [&str; 5] = ["π 0", "β", "S 2", "O ( n )", "α → β"];
const TEX: [&str; 5] = ["\\pi_{0}", "\\beta", "S^{2}", "\\mathcal{O}(n)", "\\alpha\\to\\beta"];

/// A paper of headings, Contents, abstract and body, each line drawn by `line`.
fn paper(random: &mut Random, line: &mut dyn FnMut(&mut Random) -> String) -> String {
    let mut out = format!("---\ntitle: {}\n---\n", serde_json::to_string(&line(random)).unwrap());
    out.push_str("\n## Contents\n");
    let headings: Vec<String> = (0..random.below(3) + 1).map(|_| line(random)).collect();
    for heading in &headings {
        out.push_str(&format!("- [{heading}](#{})\n", heading_slug(heading)));
    }
    out.push_str(&format!("\n## Abstract\n\n{}\n", line(random)));
    for heading in &headings {
        out.push_str(&format!("\n## {heading}\n\n{}\n", line(random)));
    }
    out
}

#[test]
fn a_paper_with_no_doubled_formula_keeps_every_byte() {
    let mut random = Random(SEED);
    for case in 0..CASES {
        // A line holds formulas in one spelling only, so none is doubled.
        let paper = paper(&mut random, &mut |random| {
            let formulas = if random.below(2) == 0 { SHOWN } else { TEX };
            let words: Vec<&str> = (0..random.below(8) + 1)
                .map(|_| match random.below(3) {
                    0 => random.pick(&formulas),
                    _ => random.pick(&PROSE[..NEVER_DOUBLED]),
                })
                .collect();
            words.join(" ")
        });
        assert_eq!(text::repairs(&paper, heading_slug), [], "case {case} of seed {SEED}: {paper}");
    }
}

#[test]
fn repairing_twice_is_repairing_once() {
    let mut random = Random(SEED);
    let mut changed = 0;
    for case in 0..CASES {
        let paper = paper(&mut random, &mut |random| {
            let words: Vec<String> = (0..random.below(6) + 1)
                .map(|_| {
                    let at = random.below(SHOWN.len());
                    match random.below(6) {
                        0 => format!("{} {}", SHOWN[at], TEX[at]),
                        1 => SHOWN[at].to_string(),
                        2 => TEX[at].to_string(),
                        3 => "k k".to_string(),
                        _ => random.pick(&PROSE).to_string(),
                    }
                })
                .collect();
            words.join(" ")
        });
        let once = text::apply(&paper, &text::repairs(&paper, heading_slug));
        changed += usize::from(once != paper);
        let again = text::repairs(&once, heading_slug);
        assert_eq!(again, [], "case {case} of seed {SEED}: {paper}\n=> {once}");
    }
    assert!(changed > CASES / 2, "only {changed} papers held anything to repair");
}

/// arXiv's abstract page can fail while the conversion succeeds; the title is
/// then the converter's own, here as it wrote it for 2410.24164.
#[test]
fn an_unlisted_title_holds_each_formula_once() {
    let markdown = concat!(
        "---\ntitle: \"π 0 \\\\pi_{0} : A Vision-Language-Action Flow Model\"\n---\n\n",
        "## IV The $\\pi_{0}$ Model\n",
    );
    let (markdown, title) = titled(markdown.to_string(), None, "2410.24164");
    assert_eq!(title, r"$\pi_{0}$ : A Vision-Language-Action Flow Model");
    assert_eq!(parse_title(&markdown), Some(title));
}
