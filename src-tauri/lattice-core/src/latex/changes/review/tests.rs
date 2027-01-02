use super::*;
use crate::test_support::TempDir;
use std::collections::BTreeSet;

#[test]
fn the_newer_version_copies_the_latex_and_links_the_rest() {
    let root = TempDir::new("review-mirror");
    root.write("main.tex", "Hello.\n");
    root.write("figures/plot.pdf", "%PDF");
    root.write(".research/annotations.json", "{}");
    let target = TempDir::new("review-mirror-target");
    mirror(&root, &target, Some((Path::new(""), "main-changes.")), None).unwrap();
    assert!(!fs::symlink_metadata(target.join("main.tex")).unwrap().file_type().is_symlink());
    assert_eq!(
        fs::symlink_metadata(target.join("figures/plot.pdf")).unwrap().file_type().is_symlink(),
        cfg!(unix)
    );
    assert_eq!(fs::read(target.join("figures/plot.pdf")).unwrap(), b"%PDF");
    assert!(!target.join(".research").exists());

    // An edit since reaches the copy on the next build.
    root.write("main.tex", "Hello again.\n");
    mirror(&root, &target, Some((Path::new(""), "main-changes.")), None).unwrap();
    assert_eq!(fs::read_to_string(target.join("main.tex")).unwrap(), "Hello again.\n");
}

#[test]
fn the_build_never_writes_through_to_an_exported_pdf_in_the_project() {
    let root = TempDir::new("review-outputs");
    root.write("main.tex", "Hello.\n");
    // What "Export PDF with changes…" saved beside the paper.
    root.write("main-changes.pdf", "%PDF exported");
    root.write("main-changes.log", "exported log");
    let target = TempDir::new("review-outputs-target");
    // A link an earlier build left behind is taken away too.
    crate::test_support::symlink(root.join("main-changes.log"), target.join("main-changes.log"))
        .unwrap();
    mirror(&root, &target, Some((Path::new(""), "main-changes.")), None).unwrap();
    assert!(fs::symlink_metadata(target.join("main-changes.pdf")).is_err());
    assert!(fs::symlink_metadata(target.join("main-changes.log")).is_err());

    // latexmk writes its outputs by name in the build folder.
    fs::write(target.join("main-changes.pdf"), "%PDF review build").unwrap();
    fs::write(target.join("main-changes.log"), "review log").unwrap();
    assert_eq!(fs::read_to_string(root.join("main-changes.pdf")).unwrap(), "%PDF exported");
    assert_eq!(fs::read_to_string(root.join("main-changes.log")).unwrap(), "exported log");
}

#[test]
fn without_review_mode_there_is_nothing_to_mark_against() {
    let root = TempDir::new("review-off");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\n\\begin{document}x\\end{document}\n");
    let exports = ChangesExports::default();
    let error = review_changes_pdf(&root, &exports, exports.begin()).unwrap_err();
    assert_eq!(error, "Review mode is off in this project.");
}

#[test]
fn overrides_work_without_review_base_and_hit_zero_change_fast_path() {
    let root = TempDir::new("review-overrides");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let tex = "\\documentclass{article}\n\\begin{document}x\\end{document}\n";
    root.write("main.tex", tex);
    std::thread::sleep(std::time::Duration::from_millis(25));
    root.write("main.pdf", "%PDF-paper");
    let exports = ChangesExports::default();
    let overrides = vec![("./main.tex".to_string(), tex.to_string())];
    let result =
        review_changes_pdf_with_overrides(&root, &overrides, &exports, exports.begin()).unwrap();
    assert_eq!(result.pdf, b"%PDF-paper");
    assert_eq!(result.gap, None);
    assert!(root.join(".research/review/build/older/main.tex").is_file());
}

#[test]
fn overrides_reject_path_traversal_and_absolute_paths() {
    let root = TempDir::new("review-traversal");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\n\\begin{document}x\\end{document}\n");
    let exports = ChangesExports::default();
    for bad in [
        "../main.tex",
        "../../etc/passwd",
        "/tmp/evil.tex",
        ".research/secret.tex",
        "sub/.research/foo.tex",
        "a/.git/config",
    ] {
        let overrides = vec![(bad.to_string(), "evil".to_string())];
        let err = review_changes_pdf_with_overrides(&root, &overrides, &exports, exports.begin())
            .unwrap_err();
        assert!(err.contains("Invalid override path"), "got: {err}");
    }
}

#[test]
fn prune_removed_drops_deleted_sources_and_keeps_build_outputs() {
    let dir = TempDir::new("review-prune");
    dir.write("main.tex", "a");
    dir.write("deleted.tex", "b");
    dir.write("main-changes.aux", "aux");
    dir.write(".main-changes-finished/main-changes.aux", "saved");
    let kept = BTreeSet::from([PathBuf::from("main.tex")]);
    prune_removed(&dir, &kept, Some((Path::new(""), "main-changes."))).unwrap();
    assert!(dir.join("main.tex").is_file());
    assert!(!dir.join("deleted.tex").exists());
    assert!(dir.join("main-changes.aux").is_file());
    assert!(dir.join(".main-changes-finished/main-changes.aux").is_file());
}

#[cfg(unix)]
#[test]
fn mirror_and_review_base_refuse_symlinks_and_keep_nested_same_prefix_files() {
    let root = TempDir::new("review-symlink-parent");
    let outside = TempDir::new("review-outside");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\\begin{document}x\\end{document}\n");
    root.write("chapters/intro.tex", "hello\n");
    root.write("sub/main-changes.tex", "nested source\n");
    outside.write("intro.tex", "untouched\n");

    // Pre-existing symlink directory inside build/newer/chapters must be refused.
    let newer = root.join(".research/review/build/newer");
    fs::create_dir_all(&newer).unwrap();
    std::os::unix::fs::symlink(&*outside, newer.join("chapters")).unwrap();
    let err = mirror(&root, &newer, Some((Path::new(""), "main-changes.")), None).unwrap_err();
    assert!(err.contains("symlink"), "got: {err}");
    assert_eq!(fs::read_to_string(outside.join("intro.tex")).unwrap(), "untouched\n");

    // Clean target mirrors sub/main-changes.tex (only root main-changes.* is excluded).
    let clean = TempDir::new("review-nested-prefix");
    let mut kept = BTreeSet::new();
    mirror(&root, &clean, Some((Path::new(""), "main-changes.")), Some(&mut kept)).unwrap();
    assert!(kept.contains(Path::new("sub/main-changes.tex")));
    let digest = inputs_digest(
        &clean,
        &clean,
        "main.tex",
        &project::default_manifest("paper"),
        &[],
        Path::new(""),
        "main-changes.",
    )
    .unwrap();
    // Changing sub/main-changes.tex changes the digest.
    let clean2 = TempDir::new("review-nested-prefix-2");
    mirror(&root, &clean2, Some((Path::new(""), "main-changes.")), None).unwrap();
    fs::write(clean2.join("sub/main-changes.tex"), "nested source MODIFIED\n").unwrap();
    let digest2 = inputs_digest(
        &clean,
        &clean2,
        "main.tex",
        &project::default_manifest("paper"),
        &[],
        Path::new(""),
        "main-changes.",
    )
    .unwrap();
    assert_ne!(digest.hash, digest2.hash);
    assert!(!digest2.same_content);

    // Symlinked .research/review/base must be refused.
    let root2 = TempDir::new("review-base-symlink");
    project::write_manifest(&root2, &project::default_manifest("paper")).unwrap();
    root2.write("main.tex", "\\documentclass{article}\\begin{document}x\\end{document}\n");
    fs::create_dir_all(root2.join(".research/review")).unwrap();
    std::os::unix::fs::symlink(&*outside, root2.join(".research/review/base")).unwrap();
    let exports = ChangesExports::default();
    let err =
        review_changes_pdf_with_overrides(&root2, &[], &exports, exports.begin()).unwrap_err();
    assert!(err.contains("symlink"), "got: {err}");

    // Symlinked build/.marked-digest and newer/main-changes.pdf must be refused.
    let root3 = TempDir::new("review-cache-symlink");
    project::write_manifest(&root3, &project::default_manifest("paper")).unwrap();
    root3.write("main.tex", "\\documentclass{article}\\begin{document}x\\end{document}\n");
    project::start_review(&root3).unwrap();
    let build3 = root3.join(".research/review/build");
    fs::create_dir_all(build3.join("newer")).unwrap();
    std::os::unix::fs::symlink(outside.join("intro.tex"), build3.join(".marked-digest")).unwrap();
    let err_digest =
        review_changes_pdf_with_overrides(&root3, &[], &exports, exports.begin()).unwrap_err();
    assert!(err_digest.contains("symlink"), "got: {err_digest}");
    fs::remove_file(build3.join(".marked-digest")).unwrap();
    std::os::unix::fs::symlink(outside.join("intro.tex"), build3.join("newer/main-changes.pdf"))
        .unwrap();
    let err_pdf =
        review_changes_pdf_with_overrides(&root3, &[], &exports, exports.begin()).unwrap_err();
    assert!(err_pdf.contains("symlink"), "got: {err_pdf}");
    fs::remove_file(build3.join("newer/main-changes.pdf")).unwrap();
    std::os::unix::fs::symlink(outside.join("intro.tex"), build3.join("newer/main-changes.tex"))
        .unwrap();
    let err_tex =
        review_changes_pdf_with_overrides(&root3, &[], &exports, exports.begin()).unwrap_err();
    assert!(err_tex.contains("symlink"), "got: {err_tex}");
    fs::remove_file(build3.join("newer/main-changes.tex")).unwrap();
    std::os::unix::fs::symlink(&*outside, build3.join("newer/.main-changes-finished")).unwrap();
    let err_fin =
        review_changes_pdf_with_overrides(&root3, &[], &exports, exports.begin()).unwrap_err();
    assert!(err_fin.contains("symlink"), "got: {err_fin}");
}

/// The whole path: review mode on, an edit, and the marked PDF built
/// under `.research/review/` with the paper's own files untouched.
#[test]
#[ignore = "requires latexdiff and a working pdfLaTeX installation"]
fn marks_the_changes_since_review_mode_was_turned_on() {
    let root = TempDir::new("review-pdf");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let paper = |body: &str| {
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    root.write("main.tex", paper("Attention lets a decoder look at encoder states."));
    project::start_review(&root).unwrap();
    root.write("main.tex", paper("Attention lets a decoder retrieve encoder states."));
    let exports = ChangesExports::default();
    let pdf = review_changes_pdf(&root, &exports, exports.begin()).unwrap().pdf;
    assert!(pdf.starts_with(b"%PDF-"));
    let marked =
        fs::read_to_string(root.join(".research/review/build/newer/main-changes.tex")).unwrap();
    assert!(
        marked.contains(r"\DIFadd{retrieve") && marked.contains(r"\DIFdel{look at"),
        "{marked}"
    );
    assert!(!root.join("main-changes.pdf").exists() && !root.join("main.pdf").exists());
}

/// The captain's paper: the base has no `.bbl` (review mode keeps only
/// `.tex` and `.bib`), the project has the one its last build wrote, and
/// latexdiff flattened that in as added text, marking natbib's
/// `\csname urlstyle\endcsname`: "Missing \endcsname inserted", with
/// plainer markup too. Both sides now flatten the same bibliography.
#[test]
#[ignore = "requires latexdiff and a working pdfLaTeX installation"]
fn a_bibliography_the_base_lacks_is_not_marked() {
    let root = TempDir::new("review-bbl");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let paper = |body: &str| {
        format!("\\documentclass{{article}}\n\\usepackage[numbers]{{natbib}}\n\\begin{{document}}\n{body}~\\citep{{he2016}}.\n\\bibliographystyle{{plainnat}}\n\\bibliography{{refs}}\n\\end{{document}}\n")
    };
    root.write("main.tex", paper("Residual networks train deep models"));
    root.write("refs.bib", "@article{he2016,title={Deep residual learning},author={He, Kaiming},journal={CVPR},year={2016}}\n");
    project::start_review(&root).unwrap();
    root.write("main.tex", paper("Residual networks train very deep models"));
    // What BibTeX wrote for the paper's own build, natbib's header first.
    root.write("main.bbl", "\\begin{thebibliography}{1}\n\\providecommand{\\natexlab}[1]{#1}\n\\providecommand{\\url}[1]{\\texttt{#1}}\n\\expandafter\\ifx\\csname urlstyle\\endcsname\\relax\n  \\providecommand{\\doi}[1]{doi: #1}\\else\n  \\providecommand{\\doi}{doi: \\begingroup \\urlstyle{rm}\\Url}\\fi\n\n\\bibitem[He(2016)]{he2016}\nKaiming He.\n\\newblock Deep residual learning.\n\\newblock \\emph{CVPR}, 2016.\n\n\\end{thebibliography}\n");
    let exports = ChangesExports::default();
    let pdf = review_changes_pdf(&root, &exports, exports.begin()).unwrap().pdf;
    assert!(pdf.starts_with(b"%PDF-"));
    let marked =
        fs::read_to_string(root.join(".research/review/build/newer/main-changes.tex")).unwrap();
    assert!(marked.contains(r"\DIFadd{very }"), "{marked}");
    // The bibliography is BibTeX's, so none of it is marked.
    let bibliography = &marked[marked.find("\\begin{thebibliography}").unwrap()..];
    assert!(!bibliography.contains("\\DIF"), "{bibliography}");
}

/// A removed package leaves its commands in the last build's `.aux`, which
/// stops TeX. That once fell through to the plainer markup, unannounced,
/// with the changed maths unmarked.
#[test]
#[ignore = "requires latexdiff and a working pdfLaTeX installation"]
fn a_stale_aux_does_not_cost_the_maths_its_marks() {
    let root = TempDir::new("review-stale-aux");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let paper = |preamble: &str, body: &str| {
        format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    // What such a package does: its own command, written into the .aux.
    let package = "\\makeatletter\\def\\note{}\\AtBeginDocument{\\immediate\\write\\@auxout{\\string\\note}}\\makeatother";
    root.write("main.tex", paper(package, "Old.\n\\[ a + b \\]"));
    project::start_review(&root).unwrap();
    let exports = ChangesExports::default();
    for preamble in [package, ""] {
        root.write("main.tex", paper(preamble, "New.\n\\[ a + c \\]"));
        let review = review_changes_pdf(&root, &exports, exports.begin()).unwrap();
        assert_eq!(review.gap, None);
        let marked =
            fs::read_to_string(root.join(".research/review/build/newer/main-changes.tex")).unwrap();
        assert!(marked.contains(r"\DIFadd{a + c }"), "{marked}");
    }
}
