//! The build as a whole: how its errors are classed, the log it reads, rc
//! files, the preamble format, and a build stopped or left holding its lock.

use super::*;
use crate::latex::engine_args::{engine_args, latexmk_pdf_default};
use crate::test_support::TempDir;

#[test]
fn build_errors_are_classified_with_a_fix() {
    let kind = |error: &str| classify_build_error(error).kind;
    assert_eq!(
        kind("Could not start latexmk. Install MacTeX or TeX Live. No such file"),
        "toolchain_missing"
    );
    assert_eq!(kind(ALREADY_RUNNING), "build_busy");
    assert_eq!(kind(&missing_root("main.tex")), "root_document_missing");
    assert_eq!(kind("The project changed before its build could start."), "project_changed");
    assert_eq!(kind("latexmk exited unexpectedly: signal"), "build_error");
}

#[test]
fn every_latexmk_run_writes_its_log_unwrapped() {
    let command = latexmk(Path::new("."));
    let wide = command.get_envs().any(|(name, value)| {
        name == "max_print_line" && value.is_some_and(|value| value == "10000")
    });
    assert!(wide);
}

#[test]
#[ignore = "requires latexmk and a working pdfLaTeX installation"]
fn asset_only_rc_builds_pdf_and_resolves_references() {
    let root = TempDir::new("latex");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write(".latexmkrc", "# Asset rules, no engine selection.\n");
    // The repair agent forced PDF output inside a DVI-targeted build.
    // Both citation and label resolution must converge, not just emit a PDF.
    let main = concat!(
        "\\pdfoutput=1\n\\documentclass{article}\n\\begin{document}\n",
        "See Section~\\ref{sec:test} and \\cite{paper}.\n",
        "\\section{Test}\\label{sec:test}\n",
        "\\begin{thebibliography}{1}\\bibitem{paper}A reference.\\end{thebibliography}\n",
        "\\end{document}\n",
    );
    root.write("main.tex", main);
    let result = run_latexmk(
        &root,
        &admit(&root, BuildTarget::Open(None)).unwrap(),
        false,
        &ActiveBuild::default(),
        &BuildSteps::silent(),
        AuxFiles::Beside,
    )
    .unwrap();
    assert!(result.success && result.has_pdf, "{}", result.log);
    let log = fs::read_to_string(root.join("main.log")).unwrap();
    assert!(!log.contains("undefined"), "{log}");
    assert!(!log.contains("Rerun to get"), "{log}");
    let database = fs::read_to_string(root.join("main.fdb_latexmk")).unwrap();
    assert!(database.contains("[\"pdflatex\"]"), "{database}");
}

#[test]
#[ignore = "requires latexmk"]
fn rc_pdf_pipeline_takes_priority_over_selected_engine() {
    let root = TempDir::new("latex");
    for (engine, fallback) in [("pdf", 1), ("xelatex", 5), ("lualatex", 4)] {
        for configured in [0, 1, 2, 3, 4, 5] {
            root.write(".latexmkrc", format!("$pdf_mode = {configured};\n"));
            let output = commands::command("latexmk")
                .current_dir(&root)
                .arg("-e")
                .arg(latexmk_pdf_default(engine))
                .arg("-e")
                .arg("print qq(LATTICE_MODE=$pdf_mode\\n); exit 0;")
                .output()
                .unwrap();
            let expected = if configured == 0 { fallback } else { configured };
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout)
                .contains(&format!("LATTICE_MODE={expected}\n")));
        }
    }
}

#[test]
#[ignore = "requires latexmk"]
fn a_latexmkrc_playwright_failure_reaches_the_build_result_as_a_diagnostic() {
    // The user path: latexmk, run the way Lattice runs it, stops in the rc
    // file before any engine pass. A stale PDF from an earlier build is
    // still on disk, as it was for the report.
    let parent = TempDir::new("latex");
    let root = project::create(&parent, "Playwright probes").unwrap();
    fs::write(root.join("main.pdf"), b"%PDF-1.5 stale").unwrap();
    let traceback = super::super::rc_failure::PLAYWRIGHT_RC_FAILURE;
    fs::write(root.join("playwright-error.txt"), traceback.split("Latexmk:").next().unwrap())
        .unwrap();
    fs::write(
        root.join(".latexmkrc"),
        "system('cat playwright-error.txt >&2; exit 1') == 0\n  or die \"Probe SVG conversion failed\\n\";\n",
    )
    .unwrap();
    let result = build(
        &root,
        false,
        false,
        &ActiveBuild::default(),
        None,
        &BuildSteps::silent(),
        AuxFiles::Beside,
    )
    .unwrap();
    assert!(!result.success, "{}", result.log);
    assert!(result.log.contains("problem with rc file"), "{}", result.log);
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    let message = &result.diagnostics[0].message;
    assert!(message.contains("-m playwright install chromium"), "{message}");
}

#[test]
fn a_project_never_built_has_its_pdf_missing_rather_than_unreadable() {
    let parent = TempDir::new("latex");
    let root = project::create(&parent, "Unbuilt").unwrap();
    // Every project open reads the PDF already on disk; before the first
    // build there is none, and the read is not logged as an error.
    assert!(super::super::compiled_pdf_missing(&root));
    assert!(super::super::read_compiled_pdf(&root).is_err());
    std::fs::write(root.join("main.pdf"), b"not a pdf").unwrap();
    // A file that is there but not a PDF is a real failure, and stays logged.
    assert!(!super::super::compiled_pdf_missing(&root));
    assert!(super::super::read_compiled_pdf(&root).is_err());
}

#[test]
#[ignore = "requires a local latexmk installation"]
fn creates_and_builds_a_real_project() {
    let parent = TempDir::new("latex");
    let root = project::create(&parent, "R&D_100%").unwrap();
    let result = build(
        &root,
        false,
        false,
        &ActiveBuild::default(),
        None,
        &BuildSteps::silent(),
        AuxFiles::Beside,
    )
    .unwrap();
    assert!(result.success, "{}", result.log);
    assert_eq!(result.root_document, "main.tex");
    assert!(super::super::read_compiled_pdf(&root).unwrap().starts_with(b"%PDF-"));
}

#[test]
#[ignore = "requires latexmk, pdfLaTeX and mylatexformat"]
fn a_build_from_the_preamble_format_reports_what_the_plain_build_does() {
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../templates/iclr-2026");
    let build = |use_format| {
        let root = TempDir::new("latex");
        project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
        for file in ["iclr2026_conference.sty", "iclr2026_conference.bst"] {
            fs::copy(template.join(file), root.join(file)).unwrap();
        }
        let main = fs::read_to_string(template.join("main.tex")).unwrap();
        root.write("main.tex", main.replace("LATTICE_PROJECT_TITLE", "A Paper"));
        let steps = BuildSteps::silent();
        let result = run_latexmk_with(
            &root,
            &admit(&root, BuildTarget::Open(None)).unwrap(),
            false,
            &ActiveBuild::default(),
            &steps,
            AuxFiles::Beside,
            use_format,
        )
        .unwrap();
        let log = fs::read_to_string(root.join("main.log")).unwrap();
        (result, steps.take(), log.contains("CUSTOMISED FORMAT"))
    };
    let (plain, _, plain_format) = build(false);
    let (formatted, steps, from_format) = build(true);
    assert!(!plain_format && from_format, "only the second build ran from the format");
    assert_eq!(steps[0].tool, preamble_format::STEP);
    assert!(plain.success && formatted.success, "{}", formatted.log);
    assert_eq!(formatted.venue, Some("ICLR"));
    assert_eq!((formatted.venue, formatted.pages), (plain.venue, plain.pages));
    let messages = |result: &BuildResult| {
        let mut messages: Vec<_> = result.diagnostics.iter().map(|d| d.message.clone()).collect();
        messages.sort();
        messages
    };
    assert_eq!(messages(&formatted), messages(&plain));
}

/// Export for arXiv ships the local class and packages the document loads,
/// and not the template's unused sample beside them (lattice-writer/lattice#2255).
#[test]
#[ignore = "requires latexmk, pdfLaTeX and mylatexformat"]
fn the_arxiv_pack_of_a_build_from_the_preamble_format_has_its_class_and_packages() {
    use crate::latex::arxiv::{self, ArxivCheck, ArxivChecks, ArxivOptions, CompileOutcome};

    let root = TempDir::new("latex");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("venue.cls", "\\ProvidesClass{venue}\n\\LoadClass{article}\n");
    root.write(
        "neurips_2026.sty",
        "\\ProvidesPackage{neurips_2026}\n\\DeclareOption{main}{}\n\\DeclareOption{final}{}\n\\ProcessOptions\n",
    );
    root.write(
        "neurips_2026.tex",
        "\\documentclass{article}\n\\begin{document}\nSample\n\\end{document}\n",
    );
    root.write("macros.tex", "\\newcommand\\greeting{Hello}\n");
    root.write(
        "main.tex",
        concat!(
            "\\documentclass{venue}\n",
            "% \\usepackage[preprint]{neurips_2026}\n",
            "  \\usepackage[main, final]{neurips_2026}\n",
            "\\input{macros}\n",
            "\\begin{document}\n\\greeting.\n\\end{document}\n",
        ),
    );
    let built = run_latexmk_with(
        &root,
        &admit(&root, BuildTarget::Open(None)).unwrap(),
        false,
        &ActiveBuild::default(),
        &BuildSteps::silent(),
        AuxFiles::Beside,
        true,
    )
    .unwrap();
    assert!(built.success, "{}", built.log);
    let log = fs::read_to_string(root.join("main.log")).unwrap();
    assert!(log.contains("CUSTOMISED FORMAT"), "the build ran from the format");

    let options = ArxivOptions { strip_comments: true, merge_inputs: true };
    let checked = arxiv::check(&root, options, &ArxivChecks::default(), |_| {}).unwrap();
    let ArxivCheck::Package(pack) = checked else { panic!("the project was built") };
    let files: Vec<&str> = pack.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(files, ["main.tex", "neurips_2026.sty", "venue.cls"]);
    assert_eq!(pack.merged, ["macros.tex"]);
    assert_eq!(pack.left_out, ["neurips_2026.tex"]);
    let compile = pack.compile.expect("the test build ran");
    assert_eq!(compile.outcome, CompileOutcome::Ok, "{:?}", compile.log);
}

#[test]
#[ignore = "requires latexmk, pdfLaTeX and mylatexformat"]
fn a_build_only_the_preamble_format_breaks_is_built_plain_and_the_format_dropped() {
    let root = TempDir::new("latex");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n");
    let build = || {
        run_latexmk(
            &root,
            &admit(&root, BuildTarget::Open(None)).unwrap(),
            false,
            &ActiveBuild::default(),
            &BuildSteps::silent(),
            AuxFiles::Beside,
        )
    };
    assert!(build().unwrap().success);
    let format = preamble_format::format_file(&root).unwrap();
    fs::write(&format, b"not a format").unwrap();

    root.write("main.tex", "\\documentclass{article}\n\\begin{document}\nHey\n\\end{document}\n");
    let result = build().unwrap();
    assert!(result.success, "{}", result.log);
    assert!(!format.exists(), "the format that broke the build is gone");
    assert!(build().unwrap().success);
    assert!(!format.exists(), "and is not made again for the same inputs");
}

#[test]
fn a_poisoned_build_lock_does_not_masquerade_as_a_cancelled_build() {
    let active = ActiveBuild::default();
    // An unrelated panic taken while this lock is held poisons it for the
    // rest of the session; that must not turn every later build into
    // "cancelled".
    let poisoner = std::sync::Arc::clone(&active);
    let _ = std::thread::spawn(move || {
        let _guard = poisoner.lock().unwrap();
        panic!("poison the build lock");
    })
    .join();
    assert!(active.lock().is_err(), "the lock should now be poisoned");

    assert!(!finish_active(&active), "a poisoned lock is not a cancellation");
    assert!(!abort(&active).unwrap(), "nothing is running, so there is nothing to abort");

    // And the state machine is still usable afterwards. No pid is aborted
    // here on purpose: abort() signals a whole process group, and a made-up
    // pid would signal whatever real group happens to hold that number.
    begin_active(&active, std::process::id()).unwrap();
    assert!(
        begin_active(&active, std::process::id()).is_err(),
        "a second build is still refused while one is registered",
    );
    assert!(!finish_active(&active), "an uncancelled build reports its own result");
}

#[test]
fn stopping_a_build_keeps_what_latexmk_had_already_printed() {
    let partial = "Running 'pdflatex ...'\nProcessing figures/large.pdf\n";
    let stopped = cancelled_build(Instant::now(), partial, "main.tex");

    assert!(!stopped.success && !stopped.has_pdf);
    assert!(stopped.log.contains("Processing figures/large.pdf"));
    assert_eq!(stopped.diagnostics.len(), 1);
    assert!(
        stopped.diagnostics[0].message.contains("stopped after"),
        "the message should say it was stopped, not read as a failure: {}",
        stopped.diagnostics[0].message,
    );

    // And a build stopped before latexmk said anything still explains itself.
    let immediate = cancelled_build(Instant::now(), "   \n", "main.tex");
    assert!(immediate.log.contains("before latexmk produced any output"));
}

/// The approved engine plan: a retry admitted before its file was deleted and
/// recreated starts no latexmk on the new file.
#[test]
fn a_retry_whose_file_was_replaced_after_admission_is_not_typeset() {
    let root = TempDir::new("retry-replaced");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}");
    let change = project::set_document_engine(&root, "main.tex", Some("xelatex")).unwrap().change;
    let admitted = admit(&root, BuildTarget::Retry("main.tex", change)).unwrap();
    project::delete_entry(&root, "main.tex").unwrap();
    root.write("main.tex", "\\documentclass{article}");

    let active = ActiveBuild::default();
    let steps = BuildSteps::silent();
    let refused =
        run_latexmk_with(&root, &admitted, false, &active, &steps, AuxFiles::Beside, false);
    assert!(refused.unwrap_err().contains("has changed since"));
}

/// The approved engine plan: a retry whose file is replaced while the preamble
/// format is being prepared starts no pdfLaTeX for it, and a standing one does.
#[test]
#[ignore = "requires pdfLaTeX and mylatexformat"]
fn a_retry_gone_stale_during_format_preparation_starts_no_pdflatex() {
    let root = TempDir::new("retry-format");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let source =
        "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nx\n\\end{document}\n";
    root.write("main.tex", source);
    let manifest = project::read_manifest(&root).unwrap();
    let change = project::set_document_engine(&root, "main.tex", Some("pdf")).unwrap().change;
    let admitted = admit(&root, BuildTarget::Retry("main.tex", change)).unwrap();
    let started = |still_asked: &dyn Fn() -> bool| {
        let (active, steps) = (ActiveBuild::default(), BuildSteps::silent());
        let document = root.join("main.tex");
        preamble_format::prepare(
            &root,
            &manifest,
            "main.tex",
            &document,
            &active,
            &steps,
            still_asked,
        );
        steps.take().len()
    };
    let format = preamble_format::format_file(&root.canonicalize().unwrap()).unwrap();
    let replaced_while_preparing = || {
        assert!(format.parent().unwrap().is_dir(), "asked before the preparation");
        project::delete_entry(&root, "main.tex").unwrap();
        root.write("main.tex", source);
        admitted.check(&root).is_ok()
    };
    assert_eq!(started(&replaced_while_preparing), 0);
    let standing = admit(&root, BuildTarget::Current("main.tex")).unwrap();
    assert_eq!(started(&|| standing.check(&root).is_ok()), 1);
}

/// The approved engine plan: a stale retry starts no TeX at all, not even the
/// cold build's draft passes or the preamble format.
#[test]
#[ignore = "requires latexmk, pdfLaTeX and BibTeX"]
fn a_stale_retry_of_a_cold_project_starts_no_tex_process() {
    let root = TempDir::new("retry-cold");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    let source = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    root.write("main.tex", source);
    // Large enough graphics for the draft passes.
    root.write("figure.png", vec![0_u8; 9 * 1024 * 1024]);
    let change = project::set_document_engine(&root, "main.tex", Some("pdf")).unwrap().change;
    let admitted = admit(&root, BuildTarget::Retry("main.tex", change)).unwrap();
    project::delete_entry(&root, "main.tex").unwrap();
    root.write("main.tex", source);

    let active = ActiveBuild::default();
    let steps = BuildSteps::silent();
    let mut admitted = admitted;
    let refused =
        build_passes(&root, false, false, &active, &mut admitted, &steps, AuxFiles::Beside);
    assert!(refused.unwrap_err().contains("has changed since"));
    let started: Vec<String> = steps.take().into_iter().map(|step| step.tool).collect();
    assert_eq!(started, Vec::<String>::new());
}

/// The captain's narrower scope: switching engine typesets again. Undone before
/// any build, the PDF is newer than every source, and latexmk left alone would
/// keep it, so the document would have no PDF until an edit.
#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn an_engine_change_and_back_typesets_again() {
    let root = TempDir::new("engine-and-back");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    let run = || {
        let (active, steps) = (ActiveBuild::default(), BuildSteps::silent());
        build(&root, false, false, &active, None, &steps, AuxFiles::Beside).unwrap()
    };
    assert!(run().has_pdf);
    let change = project::set_document_engine(&root, "main.tex", Some("xelatex")).unwrap().change;
    project::undo_document_engine(&root, "main.tex", change).unwrap();
    let rebuilt = run();
    assert!(rebuilt.has_pdf, "{}", rebuilt.log);
}

/// The captain's narrower scope: a build stopped after writing part of a PDF,
/// or one whose copy could not be replaced, shows nothing from the old engine.
#[test]
fn a_held_pdf_is_released_only_once_no_older_copy_can_be_read() {
    let root = TempDir::new("publish-release");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}");
    let finish = |bytes: &str, has_pdf: bool| {
        let ticket = project::rebuild_ticket(&root, "main.tex");
        root.write("main.pdf", bytes);
        let result = BuildResult {
            has_pdf,
            root_document: "main.tex".to_string(),
            ..cancelled_build(std::time::Instant::now(), "", "main.tex")
        };
        publish(&root, &result, AuxFiles::Beside, true, ticket);
    };
    finish("%PDF-1.5 pdflatex", true);
    project::set_document_engine(&root, "main.tex", Some("xelatex")).unwrap();
    // The beside trial was stopped: the hidden run's bytes are back, unclaimed.
    finish("%PDF-1.5 partial", false);
    assert!(crate::latex::read_kept_pdf(&root, "main.tex").is_err());
    // It left no PDF, so the earlier one is put back beside the document.
    fs::remove_file(root.join("main.pdf")).unwrap();
    let result = BuildResult {
        has_pdf: false,
        root_document: "main.tex".to_string(),
        ..cancelled_build(std::time::Instant::now(), "", "main.tex")
    };
    let ticket = project::rebuild_ticket(&root, "main.tex");
    publish(&root, &result, AuxFiles::Beside, true, ticket);
    let refused = crate::latex::read_compiled_pdf(&root).unwrap_err();
    assert_eq!(refused, crate::latex::AWAITS_REBUILD);
    assert!(project::pdf_awaits_rebuild(&root, "main.tex"));
    finish("%PDF-1.5 xelatex", true);
    assert_eq!(crate::latex::read_kept_pdf(&root, "main.tex").unwrap(), b"%PDF-1.5 xelatex");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let copies = root.join(".research/cache/shown-pdf");
        let copy = copies.join("main.pdf");
        // Neither removed, for the folder, nor written over, for the file.
        let lock = |folder, file| {
            fs::set_permissions(&copy, fs::Permissions::from_mode(file)).unwrap();
            fs::set_permissions(&copies, fs::Permissions::from_mode(folder)).unwrap();
        };
        project::set_document_engine(&root, "main.tex", Some("lualatex")).unwrap();
        lock(0o555, 0o444);
        finish("%PDF-1.5 lualatex", true);
        assert_eq!(fs::read(&copy).unwrap(), b"%PDF-1.5 xelatex");
        let awaits = Err(crate::latex::AWAITS_REBUILD.to_string());
        assert_eq!(crate::latex::read_kept_pdf(&root, "main.tex"), awaits);
        assert_eq!(crate::latex::read_compiled_pdf(&root), awaits);
        lock(0o755, 0o644);
        finish("%PDF-1.5 lualatex", true);
        assert_eq!(crate::latex::read_kept_pdf(&root, "main.tex").unwrap(), b"%PDF-1.5 lualatex");
    }
}

/// The captain's narrower scope, over every order of up to eight events: the
/// PDF is handed on only when a build admitted after the latest engine change
/// published it. One build runs at a time, as `ActiveBuild` allows.
#[test]
fn a_pdf_is_shown_only_from_a_build_that_read_the_latest_engine() {
    let root = TempDir::new("engine-order");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}");
    let store = root.join(".research/document-engines");
    for order in 0..3_u32.pow(8) {
        let _ = std::fs::remove_dir_all(&store);
        root.write("main.pdf", "%PDF-1.5 before");
        let (mut changes, mut written_at, mut running) = (0, 0, None);
        let mut events = order;
        for _ in 0..8 {
            match events % 3 {
                0 => {
                    let engine = (changes % 2 == 0).then_some("xelatex");
                    project::set_document_engine(&root, "main.tex", engine).unwrap();
                    changes += 1;
                }
                1 if running.is_none() => {
                    let inputs = admit(&root, BuildTarget::Open(None)).unwrap();
                    running = Some((inputs, changes));
                }
                2 => {
                    if let Some((inputs, admitted_at)) = running.take() {
                        root.write("main.pdf", "%PDF-1.5 built");
                        project::pdf_rebuilt(&root, "main.tex", inputs.rebuild).unwrap();
                        written_at = admitted_at;
                    }
                }
                _ => {}
            }
            events /= 3;
            let shown = crate::latex::read_compiled_pdf(&root).is_ok();
            assert_eq!(shown, written_at == changes, "order {order}");
        }
    }
}

/// Changing the engine and back while a real build typesets leaves that build's
/// PDF held back; the next build publishes one.
#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn a_build_overtaken_by_an_engine_change_publishes_nothing() {
    let root = TempDir::new("engine-overtaken");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    root.write("main.tex", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    project::set_document_engine(&root, "main.tex", Some("pdf")).unwrap();
    let folder = root.to_path_buf();
    let once = std::sync::Once::new();
    let steps = BuildSteps::new(move |_, _| {
        once.call_once(|| {
            let other = project::set_document_engine(&folder, "main.tex", Some("xelatex"));
            project::undo_document_engine(&folder, "main.tex", other.unwrap().change).unwrap();
        });
    });
    let active = ActiveBuild::default();
    let overtaken = build(&root, false, false, &active, None, &steps, AuxFiles::Beside).unwrap();
    assert!(!overtaken.has_pdf, "{}", overtaken.log);
    assert!(crate::latex::read_compiled_pdf(&root).is_err());
    let steps = BuildSteps::silent();
    let next = build(&root, false, false, &active, None, &steps, AuxFiles::Beside).unwrap();
    assert!(next.has_pdf, "{}", next.log);
}

/// The rule lattice#2154's fix keeps: without the permission, no engine gets
/// the unrestricted flag, with or without an rc file.
#[test]
fn trusted_projects_pass_shell_escape_and_untrusted_only_the_restricted_one() {
    for (engine, flag, default) in [
        ("pdf", "-pdf", "$pdf_mode ||= 1;"),
        ("xelatex", "-pdfxe", "$pdf_mode ||= 5;"),
        ("lualatex", "-pdflua", "$pdf_mode ||= 4;"),
    ] {
        let root = TempDir::new("shell-escape-args");
        let mut manifest = project::default_manifest("paper");
        manifest.engine = engine.to_string();

        manifest.trusted = false;
        assert_eq!(engine_args(&root, &manifest), vec![flag, "-shell-restricted"]);
        manifest.trusted = true;
        assert_eq!(engine_args(&root, &manifest), vec![flag, "-shell-escape"]);

        root.write(".latexmkrc", "$pdf_mode = 1;\n");
        manifest.trusted = false;
        assert_eq!(engine_args(&root, &manifest), vec!["-e", default, "-shell-restricted"]);
        manifest.trusted = true;
        assert_eq!(engine_args(&root, &manifest), vec!["-e", default, "-shell-escape"]);
    }
}

/// lattice#2154. The preamble also covers the precompiled format a pdfLaTeX
/// build of an untrusted project starts from.
#[test]
#[ignore = "requires latexmk, pdfLaTeX and LuaLaTeX"]
fn an_eps_figure_reaches_the_pdf_without_shell_escape() {
    for engine in ["pdf", "lualatex"] {
        let root = TempDir::new("eps-untrusted");
        let mut manifest = project::default_manifest("paper");
        manifest.engine = engine.to_string();
        project::write_manifest(&root, &manifest).unwrap();
        root.write(
            "figure.eps",
            "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n\
             0 0 1 setrgbcolor\n10 10 80 80 rectfill\nshowpage\n%%EOF\n",
        );
        root.write(
            "main.tex",
            "\\documentclass{article}\n\
             \\usepackage{graphicx}\n\
             \\begin{document}\n\
             \\includegraphics{figure.eps}\n\
             \\end{document}\n",
        );
        let built = build(
            &root,
            false,
            false,
            &ActiveBuild::default(),
            None,
            &BuildSteps::silent(),
            AuxFiles::Hidden,
        )
        .unwrap();
        assert!(built.success, "{engine}: {}", built.log);
        assert!(root.join("figure-eps-converted-to.pdf").is_file(), "{engine}: {}", built.log);
    }
}

/// A project written for Overleaf names its figures from the project folder,
/// also from a main file below it. The second build is of a changed figure,
/// whose older PDF TeX would otherwise go on using.
#[test]
#[ignore = "requires latexmk, pdfLaTeX and LuaLaTeX"]
fn an_eps_figure_named_from_the_top_reaches_a_subfolder_document() {
    for engine in ["pdf", "lualatex"] {
        let root = TempDir::new("eps-subfolder");
        let mut manifest = project::default_manifest("paper");
        manifest.engine = engine.to_string();
        manifest.root_documents[0].path = "paper/main.tex".to_string();
        project::write_manifest(&root, &manifest).unwrap();
        root.write(
            "paper/main.tex",
            "\\documentclass{article}\n\
             \\usepackage{graphicx}\n\
             \\begin{document}\n\
             \\includegraphics{figs/figure.eps}\n\
             \\end{document}\n",
        );
        let converted = root.join("figs/figure-eps-converted-to.pdf");
        let mut first = Vec::new();
        for side in [80, 40] {
            root.write(
                "figs/figure.eps",
                format!(
                    "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n\
                     10 10 {side} {side} rectfill\nshowpage\n%%EOF\n"
                ),
            );
            let built = build(
                &root,
                false,
                false,
                &ActiveBuild::default(),
                None,
                &BuildSteps::silent(),
                AuxFiles::Hidden,
            )
            .unwrap();
            assert!(built.success, "{engine}: {}", built.log);
            let pdf = fs::read(&converted).unwrap();
            assert_ne!(pdf, first, "{engine}: {}", built.log);
            first = pdf;
        }
    }
}

#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn allow_shell_escape_enables_unrestricted_write18() {
    let root = TempDir::new("shell-escape-live");
    project::write_manifest(&root, &project::default_manifest("paper")).unwrap();
    project::allow_shell_escape(&root);
    root.write(
        "main.tex",
        "\\documentclass{article}\n\
         \\begin{document}\n\
         \\ifnum\\pdfshellescape=1 ok\\else\\errmessage{shell escape not enabled}\\fi\n\
         \\end{document}\n",
    );
    let run = |force| {
        build(
            &root,
            force,
            false,
            &ActiveBuild::default(),
            None,
            &BuildSteps::silent(),
            AuxFiles::Hidden,
        )
        .unwrap()
    };
    let trusted = run(false);
    assert!(trusted.success, "{}", trusted.log);
    let tex_log = fs::read_to_string(aux_files::file(&root, "main.tex", "log")).unwrap();
    assert!(tex_log.contains(" \\write18 enabled."), "{tex_log}");
    assert!(!tex_log.contains("restricted \\write18 enabled."), "{tex_log}");

    let id = project::read_manifest(&root).unwrap().project_id;
    project::answer_shell_escape(&root, &id, false).unwrap();
    let untrusted = run(true);
    assert!(!untrusted.success, "{}", untrusted.log);
}
