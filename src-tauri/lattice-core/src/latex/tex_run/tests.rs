//! Every way a [`TexRun`] is made: what it refuses, what it lets a document
//! run, and how its time limit ends it.

use super::*;
use crate::test_support::TempDir;

type Made = Result<TexRun, String>;

/// Every constructor, on `document` in `root`. A converter reads no document
/// of its own, so it is made in the folder it writes under.
fn every_run(root: &Path, document: &str, manifest: &ProjectManifest) -> Vec<(String, Made)> {
    let folder = root.join(Path::new(document).parent().unwrap());
    let engine = &manifest.engine;
    let mut runs = vec![
        ("bibtex".to_string(), TexRun::bibtex(root, document)),
        ("pinned latexmk".to_string(), TexRun::pinned_latexmk(root, document, engine)),
        ("latexdiff".to_string(), TexRun::latexdiff(Path::new("latexdiff"), root, document)),
    ];
    for layout in [AuxFiles::Beside, AuxFiles::Hidden] {
        for mode in [Latexmk::Project(manifest), Latexmk::NoShell(engine), Latexmk::Clean] {
            let name = format!("latexmk {mode:?} {layout:?}");
            runs.push((name, TexRun::latexmk(root, layout, document, mode)));
        }
    }
    for engine in [Engine::Pdf, Engine::Xe, Engine::Lua] {
        for shell in [Shell::Off, Shell::Restricted] {
            let name = format!("{} {shell:?}", engine.program());
            runs.push((name, TexRun::engine(engine, root, document, shell)));
        }
    }
    for converter in [Converter::Repstopdf, Converter::Epstopdf] {
        runs.push((format!("{converter:?}"), TexRun::converter(converter, &folder)));
    }
    runs
}

#[cfg(windows)]
#[test]
fn no_run_is_made_in_a_folder_holding_a_tool_s_name() {
    let manifest = project::default_manifest("paper");
    for stand_in in ["perl.exe", "paper/kpsewhich.exe"] {
        let root = TempDir::new("tex-run-stand-in");
        root.write("paper/main.tex", "");
        root.write(stand_in, "");
        for (name, made) in every_run(&root, "paper/main.tex", &manifest) {
            // A converter is made in one folder, which holds only its own.
            if stand_in == "perl.exe" && name.ends_with("topdf") {
                continue;
            }
            let error = made.err().unwrap_or_else(|| panic!("{name} ran beside {stand_in}"));
            assert!(error.contains(".exe from the project"), "{name}: {error}");
        }
    }
    // A run moved to another folder is checked there too.
    let root = TempDir::new("tex-run-moved");
    let elsewhere = TempDir::new("tex-run-elsewhere");
    elsewhere.write("pdflatex.exe", "");
    let run = TexRun::engine(Engine::Pdf, &root, "main.tex", Shell::Off).unwrap();
    assert!(run.in_folder(&elsewhere).is_err());
}

#[cfg(windows)]
#[test]
fn a_stand_in_arriving_after_a_run_is_made_still_stops_it() {
    let root = TempDir::new("tex-run-late");
    let elsewhere = TempDir::new("tex-run-late-folder");
    root.write("paper/main.tex", "");
    let run = || TexRun::engine(Engine::Pdf, &root, "paper/main.tex", Shell::Off).unwrap();
    let (tracked, bounded, exported) = (run(), run(), run());
    let moved = run().in_folder(&elsewhere).unwrap();
    root.write("paper/pdflatex.exe", "");

    let (active, steps) = (ActiveBuild::default(), BuildSteps::new(|_, _| {}));
    let refused = |error: String| assert!(error.contains(".exe from the project"), "{error}");
    refused(tracked.tracked(&active, &steps, "start: ", "wait: ").unwrap_err());
    refused(moved.tracked(&active, &steps, "start: ", "wait: ").unwrap_err());
    let deadline = Instant::now() + Duration::from_secs(30);
    let ran = bounded.bounded(&active, &steps, deadline, &|| true, "start: ", "wait: ");
    refused(ran.unwrap_err());
    let limits = Limits { time: Duration::from_secs(30), memory: u64::MAX };
    let exports = ChangesExports::default();
    refused(exported.exported(&exports, 0, limits, &elsewhere, "late").err().unwrap());
}

/// The shell escape flags and variable a run is given.
fn shell_escape(run: TexRun) -> (Vec<String>, Option<String>) {
    let command = run.into_command();
    let flags = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .filter(|arg| arg.contains("shell"))
        .collect();
    let variable = command.get_envs().find_map(|(name, value)| {
        (name == "shell_escape").then(|| value.unwrap().to_string_lossy().into_owned())
    });
    (flags, variable)
}

#[test]
fn only_a_trusted_project_s_own_build_gets_shell_escape() {
    for trusted in [false, true] {
        for engine in ["pdf", "xelatex", "lualatex"] {
            for rc in [false, true] {
                let root = TempDir::new("tex-run-trust");
                if rc {
                    root.write("latexmkrc", "$pdf_mode = 1;");
                }
                let mut manifest = project::default_manifest("paper");
                manifest.engine = engine.to_string();
                manifest.trusted = trusted;
                for (name, made) in every_run(&root, "main.tex", &manifest) {
                    let expected: (&[&str], Option<&str>) = if name.starts_with("latexmk Project") {
                        if trusted {
                            (&["-shell-escape"], None)
                        } else {
                            (&["-shell-restricted"], Some("p"))
                        }
                    } else if name.starts_with("latexmk NoShell")
                        || name == "pinned latexmk"
                        || name.ends_with(" Off")
                    {
                        (&["-no-shell-escape"], None)
                    } else if name.ends_with(" Restricted") {
                        (&["-shell-restricted"], None)
                    } else {
                        (&[], None)
                    };
                    let (flags, variable) = shell_escape(made.unwrap());
                    assert_eq!(
                        (flags.iter().map(String::as_str).collect::<Vec<_>>(), variable.as_deref()),
                        (expected.0.to_vec(), expected.1),
                        "{name}, trusted {trusted}, {engine}, rc file {rc}"
                    );
                }
            }
        }
    }
}

/// A process that outlasts any limit set here.
fn endless() -> TexRun {
    #[cfg(unix)]
    let mut command = Command::new("sleep");
    #[cfg(unix)]
    command.arg("60");
    #[cfg(windows)]
    let mut command = Command::new("ping");
    #[cfg(windows)]
    command.args(["-n", "60", "127.0.0.1"]);
    TexRun { command, checked: Vec::new() }
}

fn ended(deadline: Duration, wanted: bool) -> Ended {
    let (active, steps) = (ActiveBuild::default(), BuildSteps::new(|_, _| {}));
    let deadline = Instant::now() + deadline;
    let ran = endless().bounded(&active, &steps, deadline, &|| wanted, "start: ", "wait: ");
    ran.unwrap().1
}

#[test]
fn a_run_past_its_deadline_is_stopped() {
    assert_eq!(ended(Duration::from_millis(300), true), Ended::TimedOut);
    // A deadline already gone when the process starts still ends it.
    assert_eq!(ended(Duration::ZERO, true), Ended::TimedOut);
}

#[test]
fn a_run_nobody_waits_for_is_stopped() {
    assert_eq!(ended(Duration::from_secs(30), false), Ended::Stopped);
}
