use super::super::TexlabPool;
use super::{holds, write_blocker};
use crate::commands;
use crate::test_support::TempDir;
use std::time::{Duration, Instant};

/// The check before TexLab starts has to tell a latexmk that obeys the
/// blocking file from one that runs the project's rc anyway.
#[test]
#[ignore = "requires latexmk"]
fn texlab_does_not_start_behind_a_file_that_blocks_nothing() {
    assert_eq!(holds(&write_blocker().unwrap()), Ok(()));
    let root = TempDir::new("texlab-rc-idle");
    assert!(holds(&root.write("idle", "")).is_err());
    // A probe that fails confirms nothing either.
    assert!(holds(&root.write("broken", "die;\n")).is_err());
}

/// TexLab runs the rc files it finds as soon as a document opens. Its copy of
/// one runs in a folder of its own, so the mark is named by its full path.
#[test]
#[ignore = "requires an installed TexLab and latexmk"]
fn texlab_opening_a_document_runs_no_project_rc() {
    let root = TempDir::new("texlab-rc");
    let mark = root.join("ran");
    let perl = format!(
        "open(my $mark, '>', '{}'); close $mark;\n",
        mark.to_string_lossy().replace('\\', "/")
    );
    root.write(".latexmkrc", &perl);
    root.write("sub/latexmkrc", &perl);
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";
    // Without it the pool answers with nothing, and nothing runs.
    assert!(commands::available("texlab"));
    let mut pool = TexlabPool::default();
    for document in ["main.tex", "sub/paper.tex"] {
        root.write(document, text);
        pool.diagnostics(&root, document, text, |_| {}).unwrap();
    }
    // TexLab says nothing when its latexmk runs end, so this watches for as
    // long as they take on a loaded runner; without the block the mark shows
    // within a second.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !mark.exists() {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!mark.exists(), "TexLab ran the project's latexmkrc");
    pool.reset();
}
