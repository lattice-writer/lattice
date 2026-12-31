use super::*;
use crate::latex::{build, clean, latexmk, ActiveBuild, AuxFiles, BuildSteps};
use crate::test_support::TempDir;
use crate::{commands, project};
use std::fs;
use std::process::Command;

/// A program that only leaves `ran.txt` in the folder it was started in.
fn stand_in(root: &TempDir, name: &str) {
    root.write(
        "stand-in.cs",
        "class P { static void Main() { System.IO.File.WriteAllText(\"ran.txt\", \"\"); } }",
    );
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

#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn no_build_or_clean_runs_a_program_from_the_project() {
    for folder in ["", "paper/"] {
        let root = TempDir::new("latex-project-engine");
        let document = format!("{folder}main.tex");
        let mut manifest = project::default_manifest("paper");
        manifest.root_documents[0].path = document.clone();
        project::write_manifest(&root, &manifest).unwrap();
        root.write(&document, "\\documentclass{article}\\begin{document}Hello\\end{document}");
        stand_in(&root, &format!("{folder}pdflatex.exe"));

        let (active, steps) = (ActiveBuild::default(), BuildSteps::silent());
        let built = build(&root, false, false, &active, None, &steps, AuxFiles::Beside);
        let cleaned = clean(&root, None);
        assert!(!root.join(folder).join("ran.txt").exists());
        assert!(built.unwrap_err().contains("pdflatex.exe"));
        assert!(cleaned.unwrap_err().contains("pdflatex.exe"));
        // The stand-in really is what Windows would start without the refusal.
        latexmk(&root).args(["-pdf", "-interaction=nonstopmode", &document]).output().unwrap();
        assert!(root.join(folder).join("ran.txt").exists());

        fs::remove_file(root.join(format!("{folder}pdflatex.exe"))).unwrap();
    }
}
