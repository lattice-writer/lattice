use super::super::{self as latex, build, ActiveBuild, AuxFiles, BuildResult, BuildSteps};
use super::*;
use crate::test_support::TempDir;
use std::cell::RefCell;
use std::fs;
use std::process::Command;

thread_local! {
    static HOME: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Look for the user's rc file under `home` on this thread.
pub(crate) fn use_home(home: &Path) {
    HOME.with(|own| *own.borrow_mut() = Some(home.to_path_buf()));
}

pub(super) fn stand_in(name: &str) -> Option<OsString> {
    let home = matches!(name, "HOME" | "USERPROFILE");
    HOME.with(|own| own.borrow().clone()).filter(|_| home).map(PathBuf::into_os_string)
}

/// The review's rule: a user's rc file that leads to the project's is the
/// project's, so it is not named to latexmk a second time.
#[test]
fn a_users_rc_that_links_to_the_projects_is_left_out() {
    let parent = TempDir::new("rc-link");
    let root = project::create(&parent, "Paper").unwrap();
    fs::write(root.join("latexmkrc"), "# the project's\n").unwrap();
    let home = TempDir::new("rc-link-home");
    let linked = home.join(".latexmkrc");
    use_home(&home);
    let named = || latex::latexmk(&root, &root).get_args().any(|arg| arg == linked.as_os_str());

    crate::test_support::symlink(root.join("latexmkrc"), &linked).unwrap();
    assert!(!named(), "a link to the project's rc was named as the user's");
    // The user's own dotfile, linked from elsewhere, is still theirs.
    fs::remove_file(&linked).unwrap();
    let dotfile = home.write("dotfiles/latexmkrc", "# the user's\n");
    crate::test_support::symlink(dotfile, &linked).unwrap();
    assert!(named(), "the user's own linked rc was left out");
}

/// latexmk's own search, read from latexmk 4.90: one system file, then one of
/// the user's, `$XDG_CONFIG_HOME` before `~/.latexmkrc`.
#[test]
fn the_users_own_rc_files_are_the_ones_latexmk_would_read() {
    let home = TempDir::new("rc-files-home");
    let system = home.write("system-rc", "");
    let dot = home.write(".latexmkrc", "");
    let config = home.write(".config/latexmk/latexmkrc", "");
    let found = |variables: &[(&str, &Path)], windows| {
        own_files(
            &|name| {
                variables
                    .iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|(_, value)| value.as_os_str().to_os_string())
            },
            windows,
        )
    };
    let named: &[(&str, &Path)] = &[("HOME", &home), ("LATEXMKRCSYS", &system)];
    assert_eq!(found(named, false), [system.clone(), config.clone()]);
    fs::remove_file(&config).unwrap();
    assert_eq!(found(named, false), [system.clone(), dot.clone()]);
    let windows: &[(&str, &Path)] = &[("USERPROFILE", &home), ("LATEXMKRCSYS", &system)];
    assert_eq!(found(windows, true), [system, dot]);
}

const PAPER: &str = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";

/// Perl that leaves `ran` behind in the folder latexmk starts in.
fn marks(ran: &str) -> String {
    format!("open(my $mark, '>', '{ran}'); close $mark;\n")
}

fn rebuild(root: &Path) -> BuildResult {
    let result = build(
        root,
        true,
        false,
        &ActiveBuild::default(),
        None,
        &BuildSteps::silent(),
        AuxFiles::Beside,
    )
    .unwrap();
    assert!(result.success, "{}", result.log);
    result
}

fn asks(result: &BuildResult) -> Option<&str> {
    let notice = result.diagnostics.iter().find(|item| item.code == Some("latexmkrc-not-run"))?;
    notice.params.get("ask").map(String::as_str)
}

/// The approved plan's rule, on real latexmk: no build runs a project's rc
/// file the writer has not allowed, their own rc files are still read, and
/// one in a document's subfolder is never read.
#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn a_project_rc_runs_only_as_allowed_and_the_users_own_always() {
    let home = TempDir::new("rc-run-home");
    home.write(".latexmkrc", marks("users-ran"));
    use_home(&home);
    let parent = TempDir::new("rc-run");
    let root = project::create(&parent, "Rc").unwrap();
    fs::write(root.join(".latexmkrc"), marks("project-ran")).unwrap();
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("sub/.latexmkrc"), marks("subfolder-ran")).unwrap();
    fs::write(root.join("sub/paper.tex"), PAPER).unwrap();
    project::choose_root_document(&root, "sub/paper.tex").unwrap();
    let ran = |name: &str| root.join(name).exists() || root.join("sub").join(name).exists();

    let refused = rebuild(&root);
    assert!(!ran("project-ran"));
    assert!(ran("users-ran"));
    assert_eq!(asks(&refused), Some("true"));

    project::allow_latexmkrc(&root);
    let allowed = rebuild(&root);
    assert!(ran("project-ran"));
    assert_eq!(asks(&allowed), None);

    fs::remove_file(root.join("project-ran")).unwrap();
    fs::write(root.join(".latexmkrc"), format!("{}# pulled\n", marks("project-ran"))).unwrap();
    assert_eq!(asks(&rebuild(&root)), Some("true"));
    assert!(!ran("project-ran"));
    assert!(!ran("subfolder-ran"));
}

/// A file of its own for each rc to leave behind, wherever its build runs:
/// the review, export and arXiv builds typeset copies they remove.
fn marker(folder: &Path, name: &str) -> String {
    marks(&folder.join(name).to_string_lossy())
}

/// The approved plan's rule, "no build may run it", at every other entry that
/// starts latexmk: a clean, the review-mode build, the changes export and the
/// arXiv check. Each must still read the user's own rc file, which also shows
/// latexmk ran.
#[test]
#[ignore = "requires git, latexmk, latexdiff and pdfLaTeX"]
fn every_latexmk_entry_leaves_an_unallowed_project_rc_out() {
    let ran = TempDir::new("rc-entries-ran");
    let home = TempDir::new("rc-entries-home");
    home.write(".latexmkrc", marker(&ran, "users"));
    use_home(&home);
    let parent = TempDir::new("rc-entries");
    let root = project::create(&parent, "Entries").unwrap();
    let paper = |body: &str| PAPER.replace("Hello.", body);
    let git = |args: &[&str]| {
        let status = Command::new("git").current_dir(&root).args(args).status().unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "lattice@example.com"]);
    git(&["config", "user.name", "Lattice"]);
    fs::write(root.join(".gitignore"), ".research/\n").unwrap();
    let commit = |rc: &str, body: &str| {
        fs::write(root.join(".latexmkrc"), marker(&ran, rc)).unwrap();
        fs::write(root.join("main.tex"), paper(body)).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", body]);
        let head = Command::new("git").current_dir(&root).args(["rev-parse", "HEAD"]).output();
        String::from_utf8(head.unwrap().stdout).unwrap().trim().to_string()
    };
    let earlier = commit("earlier", "Attention looks at encoder states.");
    let later = commit("project", "Attention retrieves encoder states.");
    project::start_review(&root).unwrap();
    fs::write(root.join("main.tex"), paper("Attention weighs encoder states.")).unwrap();

    let took = |name: &str| fs::remove_file(ran.join(name)).is_ok();
    let exports = latex::ChangesExports::default();
    let plain = latex::ChangesPdfOptions {
        colour: true,
        keep_deleted: true,
        margin_bars: false,
        only_changed_pages: false,
    };
    let export = |from: &str, to: Option<&str>| {
        latex::export_changes_pdf(&root, from, to, plain, &exports, exports.begin()).unwrap();
    };
    let entries: [(&str, &dyn Fn()); 4] = [
        ("clean", &|| {
            latex::clean(&root, latex::BuildTarget::Current("main.tex")).unwrap();
        }),
        ("review build", &|| {
            latex::review_changes_pdf(&root, &exports, exports.begin()).unwrap();
        }),
        ("changes export", &|| export(&earlier, None)),
        ("arXiv check", &|| {
            // It compiles only a paper with a build of its own to pack from.
            rebuild(&root);
            let _ = (took("users"), took("project"));
            let options = latex::ArxivOptions { strip_comments: false, merge_inputs: false };
            let check = latex::check_arxiv(&root, options, &latex::ArxivChecks::default(), |_| {});
            assert!(
                matches!(&check, Ok(latex::ArxivCheck::Package(package))
                if package.compile.as_ref().is_some_and(|compile| {
                    compile.outcome == latex::CompileOutcome::Ok
                })),
                "the arXiv check did not compile the pack"
            );
        }),
    ];
    for (entry, run) in entries {
        run();
        assert!(!took("project"), "{entry} ran a project rc nobody allowed");
        assert!(took("users"), "{entry} did not read the user's own rc");
    }

    project::allow_latexmkrc(&root);
    export(&earlier, None);
    assert!(took("project"), "the allowed bytes run in the export's copy");
    // The same project, a copy whose rc file has other bytes.
    export(&later, Some(&earlier));
    assert!(!took("earlier"), "an earlier version's rc ran");
    assert!(took("users"));

    // A file latexmk would read before the allowed one arrives after the
    // command was put together.
    fs::remove_file(root.join(".latexmkrc")).unwrap();
    fs::write(root.join("latexmkrc"), marker(&ran, "allowed")).unwrap();
    project::allow_latexmkrc(&root);
    let (mut command, _rc) = latex::latexmk_run(&root, &root, AuxFiles::Beside, "");
    fs::write(root.join(".latexmkrc"), marker(&ran, "late")).unwrap();
    let ran_it = command.args(["-interaction=nonstopmode", "-pdf", "-g", "main.tex"]).output();
    assert!(ran_it.unwrap().status.success());
    assert!(took("allowed") && !took("late"));

    // A file latexmk reads before the allowed one arrives.
    fs::remove_file(root.join(".latexmkrc")).unwrap();
    fs::write(root.join("latexmkrc"), marker(&ran, "allowed")).unwrap();
    project::allow_latexmkrc(&root);
    rebuild(&root);
    assert!(took("allowed"));
    fs::write(root.join(".latexmkrc"), marker(&ran, "late")).unwrap();
    rebuild(&root);
    assert!(!took("late") && !took("allowed"));
}

/// The rule holds for a project that is also the user's home folder, where
/// latexmk's search for the user's rc file finds the project's.
#[test]
#[ignore = "requires latexmk and pdfLaTeX"]
fn a_project_rc_that_is_also_the_users_own_runs_only_as_allowed() {
    let ran = TempDir::new("rc-alias-ran");
    let parent = TempDir::new("rc-alias");
    let root = project::create(&parent, "Home").unwrap();
    fs::write(root.join(".latexmkrc"), marker(&ran, "project")).unwrap();
    fs::write(root.join("main.tex"), PAPER).unwrap();
    use_home(&root);

    rebuild(&root);
    assert!(!ran.join("project").exists());
    project::allow_latexmkrc(&root);
    rebuild(&root);
    assert!(ran.join("project").exists());
}
