use super::*;
use crate::latex::{
    build, clean, export_changes_pdf, export_journal, latexmk, review_changes_pdf, ActiveBuild,
    AuxFiles, BuildSteps, ChangesExports, ChangesPdfOptions, JournalOptions,
};
use crate::test_support::TempDir;
use crate::tex_setup::{detect_distribution, TexDistribution};
use crate::{commands, project};
use std::fs;
use std::process::Command;

/// A program that only leaves `ran.txt` in `root`, wherever it was copied to
/// or started from.
fn stand_in(root: &TempDir, name: &str) {
    let marker = root.join("ran.txt");
    let source = format!(
        "class P {{ static void Main() {{ System.IO.File.WriteAllText(@\"{}\", \"\"); }} }}",
        marker.display()
    );
    root.write("stand-in.cs", source);
    let windows = std::env::var("WINDIR").unwrap();
    let compiled =
        Command::new(format!("{windows}\\Microsoft.NET\\Framework64\\v4.0.30319\\csc.exe"))
            .current_dir(&**root)
            .args(["/nologo", &format!("/out:{name}"), "stand-in.cs"])
            .status()
            .unwrap();
    assert!(compiled.success());
}

#[test]
fn a_tool_s_name_in_either_folder_a_build_runs_in_refuses_it() {
    let root = TempDir::new("latex-project-programs");
    root.write("paper/main.tex", "");
    root.write("paper/figures/pdflatex.exe", "");
    root.write("make.bat", "");
    assert_eq!(check(&root, "paper/main.tex"), Ok(()));
    root.write("paper/BibTeX.EXE", "");
    assert!(check(&root, "paper/main.tex").unwrap_err().contains("paper/bibtex.exe"));
    root.write("perl.exe", "");
    assert!(check(&root, "paper/main.tex").unwrap_err().contains("run perl.exe from"));
}

#[test]
fn a_shell_lattice_starts_does_not_look_in_its_folder_first() {
    let root = TempDir::new("latex-project-shell");
    root.write("lattice-stand-in.bat", "@echo off\r\necho.>ran.txt\r\n");
    let output = commands::command("cmd")
        .current_dir(&*root)
        .args(["/c", "lattice-stand-in"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!root.join("ran.txt").exists());
}

const EPS: &str =
    "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n0 0 moveto 10 10 lineto stroke\n";
const WITH_EPS: &str =
    "\\documentclass{article}\\usepackage{graphicx}\\begin{document}\\includegraphics{fig.eps}\\end{document}";

#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn no_build_or_clean_runs_a_program_from_the_project() {
    for folder in ["", "paper/"] {
        let root = TempDir::new("latex-project-engine");
        let document = format!("{folder}main.tex");
        let mut manifest = project::default_manifest("paper");
        manifest.root_documents[0].path = document.clone();
        project::write_manifest(&root, &manifest).unwrap();
        root.write(&document, WITH_EPS);
        root.write(&format!("{folder}fig.eps"), EPS);
        // latexmk starts `pdflatex` from the folder on MiKTeX but not on TeX
        // Live, whose pdfTeX starts `cmd` from it for an EPS figure.
        stand_in(&root, &format!("{folder}pdflatex.exe"));
        let cmd = root.join(format!("{folder}cmd.exe"));
        fs::copy(root.join(format!("{folder}pdflatex.exe")), cmd).unwrap();

        let (active, steps) = (ActiveBuild::default(), BuildSteps::silent());
        let built = build(&root, false, false, &active, None, &steps, AuxFiles::Beside);
        let cleaned = clean(&root, None);
        assert!(!root.join("ran.txt").exists());
        assert!(built.unwrap_err().contains("pdflatex.exe"));
        assert!(cleaned.unwrap_err().contains("pdflatex.exe"));
        // A stand-in really is what Windows would start without the refusal.
        latexmk(&root).args(["-pdf", "-interaction=nonstopmode", &document]).output().unwrap();
        assert!(root.join("ran.txt").exists());
    }
}

// What the draft passes would start by name differs between TeX distributions
// (TeX Live's starts `cmd` for an EPS figure, MiKTeX's nothing), so this asks
// whether they started at all.
#[test]
#[ignore = "requires latexmk, pdfLaTeX and BibTeX"]
fn a_cold_build_is_refused_before_its_draft_passes() {
    let root = TempDir::new("latex-project-prewarm");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\\begin{document}Hello\\end{document}");
    // Enough graphics for the draft passes to be worth running.
    fs::File::create(root.join("large.png")).unwrap().set_len(9 * 1024 * 1024).unwrap();
    root.write("cmd.exe", "");

    let (active, steps) = (ActiveBuild::default(), BuildSteps::silent());
    let built = build(&root, false, false, &active, None, &steps, AuxFiles::Beside);
    assert!(built.unwrap_err().contains("cmd.exe"));
    assert_eq!(steps.take(), []);
    // Without the program this project does get them.
    fs::remove_file(root.join("cmd.exe")).unwrap();
    let built = build(&root, false, false, &active, None, &steps, AuxFiles::Beside).unwrap();
    assert!(built.steps.iter().any(|step| step.draft));
}

/// XeTeX's PDF driver starts Ghostscript by name for an EPS figure, as
/// `rungs` on TeX Live and `mgs` on MiKTeX.
#[test]
#[ignore = "requires XeLaTeX"]
fn a_journal_export_runs_no_program_from_the_project() {
    let root = TempDir::new("latex-project-journal");
    let mut manifest = project::default_manifest("paper");
    manifest.engine = "xelatex".to_string();
    project::write_manifest(&root, &manifest).unwrap();
    root.write("main.tex", WITH_EPS);
    root.write("fig.eps", EPS);
    root.write("figures/scheme.tex", "% editable-figure source: figures/scheme.cdxml\n");
    stand_in(&root, "rungs.exe");
    fs::copy(root.join("rungs.exe"), root.join("mgs.exe")).unwrap();

    let parent = TempDir::new("latex-project-journal-out");
    let options = JournalOptions { tiff: false, dpi: 600, article: false };
    let exported = export_journal(&root, &parent, options);
    assert!(!root.join("ran.txt").exists());
    assert!(exported.unwrap_err().contains("rungs.exe"));
    commands::command("xelatex")
        .current_dir(&*root)
        .args(["-interaction=nonstopmode", "-no-shell-escape", "main.tex"])
        .output()
        .unwrap();
    assert!(root.join("ran.txt").exists());
}

fn git(root: &TempDir, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(&**root)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

#[test]
#[ignore = "requires git and latexdiff"]
fn no_marked_changes_pdf_runs_a_program_from_the_project() {
    let root = TempDir::new("latex-project-latexdiff");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let older = "\\documentclass{article}\\begin{document}Hello\\end{document}";
    root.write("main.tex", older);
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "older"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    root.write("main.tex", older.replace("Hello", "Goodbye"));
    root.write(project::review_base_directory(&root).join("main.tex").to_str().unwrap(), older);
    stand_in(&root, "kpsewhich.exe");

    let exports = ChangesExports::default();
    let options = ChangesPdfOptions {
        colour: true,
        keep_deleted: true,
        margin_bars: false,
        only_changed_pages: false,
    };
    let exported =
        export_changes_pdf(&root, &head, None, options, &exports, exports.begin()).map(|_| ());
    let reviewed = review_changes_pdf(&root, &exports, exports.begin()).map(|_| ());
    assert!(!root.join("ran.txt").exists());
    assert!(exported.unwrap_err().contains("kpsewhich.exe"));
    assert!(reviewed.unwrap_err().contains("kpsewhich.exe"));
    // Without the refusal, MiKTeX's latexdiff starts the stand-in. TeX Live's
    // launcher keeps the folder out of the lookup by itself.
    commands::command("latexdiff")
        .current_dir(&*root)
        .args(["--type=UNDERLINE", "main.tex", "main.tex"])
        .output()
        .unwrap();
    let miktex = detect_distribution() == Some(TexDistribution::Miktex);
    assert_eq!(root.join("ran.txt").exists(), miktex);
}
