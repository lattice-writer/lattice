use super::super::{build, ActiveBuild, AuxFiles, BuildResult, BuildSteps};
use super::*;
use crate::test_support::TempDir;
use std::cell::RefCell;
use std::fs;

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
