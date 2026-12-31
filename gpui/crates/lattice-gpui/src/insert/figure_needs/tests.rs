//! The intent: a changed entry's needs reach its roots as the classic app
//! gives them (docs/editable-figures.md, "When the drawing changes"). The
//! cases are `figure-needs.test.ts`'s and `figure-needs-actions.test.ts`'s.

use std::fs;

use super::*;

const SETTING: &str = r"\setchemfig{atom sep=2em}";
const ROOT: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\graphicspath{{figures/}}\n\\begin{document}\n\\input{figures/scheme}\n\\end{document}\n";

fn entry(packages: &str, preamble: &[&str]) -> String {
    let lines: String = preamble
        .iter()
        .map(|line| format!("% editable-figure preamble: {line}\n"))
        .collect();
    format!(
        "% editable-figure source: scheme.reactio\n% editable-figure packages: {packages}\n{lines}\\includegraphics{{scheme.pdf}}\n"
    )
}

#[test]
fn reads_what_the_entry_states_and_what_its_code_uses() {
    let marked = concat!(
        "% editable-figure source: scheme.reactio\r\n",
        "% editable-figure packages: graphicx, ok bad} x[y]\r\n",
        "% editable-figure preamble: \\providecommand\\rcmpd[1]{\\cmpd{#1}}\r\n",
        "% Made by a drawing program\r\n",
        "\\begin{tikzpicture}\\node {\\rcmpd{1} \\cmpd{a}};\\end{tikzpicture}\r\n",
        "% editable-figure preamble: not read, past the header\r\n",
    );
    assert_eq!(
        figure_needs_of(marked),
        Some(FigureNeeds {
            packages: ["graphicx", "ok", "tikz", "chemnum"]
                .map(String::from)
                .to_vec(),
            preamble: vec![r"\providecommand\rcmpd[1]{\cmpd{#1}}".into()],
        })
    );
    assert_eq!(figure_needs_of("\\section{Intro} \\cmpd{a}"), None);
    let long = format!(
        "% editable-figure source: s\n% editable-figure preamble: {}\n% editable-figure packages: tikz",
        "x".repeat(2000)
    );
    assert_eq!(
        figure_needs_of(&long),
        Some(FigureNeeds {
            packages: Vec::new(),
            preamble: Vec::new()
        })
    );
}

/// A definition may need a package added beside it, so it goes after.
#[test]
fn definitions_go_after_the_packages_added_with_them() {
    let root = "\\documentclass{article}\n\\begin{document}\n\\end{document}\n";
    let needs = FigureNeeds {
        packages: vec!["xcolor".into()],
        preamble: vec![r"\definecolor{c}{rgb}{1,0,0}".into()],
    };
    let done = complete_preamble(root, "", "scheme.tex", &needs);
    assert_eq!(
        done.text.as_deref(),
        Some(
            "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{c}{rgb}{1,0,0}\n\\begin{document}\n\\end{document}\n"
        )
    );
    assert_eq!(
        done.added,
        [r"\usepackage{xcolor}", r"\definecolor{c}{rgb}{1,0,0}"]
    );
}

#[test]
fn names_a_folder_a_preamble_files_graphics_path_leaves_out() {
    let root = "\\documentclass{article}\n\\input{preamble}\n\\begin{document}\n\\end{document}\n";
    let known = "\\usepackage{graphicx,tikz}\n\\graphicspath{{img/}}\n";
    let needs = FigureNeeds {
        packages: vec!["tikz".into()],
        preamble: Vec::new(),
    };
    let done = complete_preamble(root, known, "figures/scheme.tex", &needs);
    assert_eq!(done.text, None);
    assert_eq!(done.unlisted.as_deref(), Some("figures/"));
    let listed = known.replace("{img/}", "{img/}{./figures/}");
    let done = complete_preamble(root, &listed, "figures/scheme.tex", &needs);
    assert_eq!((done.text, done.unlisted), (None, None));
}

/// Every preamble block of one to three of these statements, each in every
/// state the document can have it: the document gets the lines it lacks; if
/// one of them does more than define, it is shown them and nothing of the
/// block is written.
#[test]
fn adds_or_shows_exactly_the_lacking_lines_and_never_writes_one_that_runs() {
    struct Kind {
        runs: bool,
        line: fn(char) -> String,
        /// Another way a document has it.
        other: Option<fn(char) -> String>,
    }
    let kinds = [
        Kind {
            runs: false,
            line: |id| format!("\\providecommand\\m{id}[1]{{#1}}"),
            other: Some(|id| format!("\\renewcommand{{\\m{id}}}[1]{{}}")),
        },
        Kind {
            runs: false,
            line: |id| format!("\\NewDocumentCommand\\d{id}{{m}}{{#1}}"),
            other: Some(|id| format!("\\DeclareDocumentCommand\\d{id}{{m}}{{}}")),
        },
        Kind {
            runs: false,
            line: |id| format!("\\definecolor{{c{id}}}{{rgb}}{{1,0,0}}"),
            other: Some(|id| format!("\\definecolor{{c{id}}}{{gray}}{{0.5}}")),
        },
        Kind {
            runs: false,
            line: |id| format!("\\usepackage{{p{id}}}"),
            other: Some(|id| format!("\\usepackage{{p{id},xcolor}}")),
        },
        Kind {
            runs: true,
            line: |id| format!("\\setchemfig{{{id} sep=2em}}"),
            other: None,
        },
        Kind {
            runs: true,
            line: |id| format!("\\setchemfig{{\n  {id} sep=2em,\n}}"),
            other: None,
        },
        Kind {
            runs: true,
            line: |id| format!("\\input{{{id}-extra}}"),
            other: None,
        },
        Kind {
            runs: true,
            line: |id| format!("\\renewcommand\\the{id}{{S}}"),
            other: None,
        },
    ];
    // Kind, state (absent, commented out, as written, by name), and whether a
    // preamble file holds it rather than the root.
    let variants: Vec<(usize, usize, bool)> = (0..kinds.len())
        .flat_map(|kind| (0..4).map(move |state| (kind, state)))
        .flat_map(|(kind, state)| [(kind, state, false), (kind, state, true)])
        .collect();
    let mut blocks: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new()];
    let mut last = blocks.clone();
    for _ in 0..3 {
        last = last
            .iter()
            .flat_map(|block| {
                variants
                    .iter()
                    .map(move |variant| [block.as_slice(), &[*variant]].concat())
            })
            .collect();
        blocks.extend(last.iter().cloned());
    }
    blocks.remove(0);
    assert_eq!(blocks.len(), 64 + 64 * 64 + 64 * 64 * 64);
    for block in blocks {
        let (mut root, mut known) = (String::new(), String::new());
        let (mut preamble, mut lacking, mut asks) = (Vec::new(), Vec::new(), false);
        for (ix, &(kind, state, loaded)) in block.iter().enumerate() {
            let kind = &kinds[kind];
            let id = ['a', 'b', 'c'][ix];
            let text = (kind.line)(id);
            let lines: Vec<String> = text.split('\n').map(String::from).collect();
            let written = match state {
                2 => Some(text.clone()),
                3 => kind.other.map(|other| other(id)),
                _ => None,
            };
            let held = match &written {
                Some(written) => written.clone(),
                None if state == 1 => format!("% {}", text.replace('\n', "\n% ")),
                None => String::new(),
            };
            let holder = if loaded { &mut known } else { &mut root };
            holder.push_str(&held);
            holder.push('\n');
            if written.is_none() {
                lacking.extend(lines.clone());
                asks |= kind.runs;
            }
            preamble.extend(lines);
        }
        let source = ROOT.replace("\\begin{document}", &format!("{root}\\begin{{document}}"));
        let needs = FigureNeeds {
            packages: Vec::new(),
            preamble,
        };
        let done = complete_preamble(&source, &known, "figures/scheme.tex", &needs);
        let expected = (!asks && !lacking.is_empty()).then(|| {
            source.replace(
                "\\begin{document}",
                &format!("{}\n\\begin{{document}}", lacking.join("\n")),
            )
        });
        assert_eq!(done.text, expected, "{block:?}");
        let (added, withheld) = if asks {
            (Vec::new(), lacking)
        } else {
            (lacking, Vec::new())
        };
        assert_eq!(done.added, added, "{block:?}");
        assert_eq!(done.withheld, withheld, "{block:?}");
    }
}

/// A project folder of `files`, removed when dropped.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "lattice-figure-needs-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        for (path, text) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        Self(root)
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn run(&self, entry: &str) -> Vec<(String, Completion)> {
        self.run_under(entry, Ok(Permit::agent()))
    }

    fn run_under(&self, entry: &str, leave: Result<Permit, Refusal>) -> Vec<(String, Completion)> {
        let roots = [("paper/main.tex".to_string(), leave)];
        let (done, error) = complete_figure_needs(&self.0, entry, &roots);
        assert_eq!(error, None);
        done
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn completes_a_root_that_includes_the_entry_through_other_files() {
    let root = "\\documentclass{article}\n\\input{preamble}\n\\begin{document}\n\\include{chapters/one}\n\\end{document}\n";
    let define = r"\providecommand\mark[1]{#1}";
    let changed = entry("graphicx tikz", &[define]);
    let project = Project::new(
        "includes",
        &[
            ("paper/main.tex", root),
            // Two files down, each found beside the root.
            ("paper/preamble.tex", "\\input{settings}\n"),
            (
                "paper/settings.tex",
                "\\usepackage{graphicx}\n\\graphicspath{{figures/}}\n",
            ),
            // Read from the including file's folder, `paper/chapters/`.
            ("paper/chapters/one.tex", "\\input{scheme}\n"),
            ("paper/chapters/scheme.tex", &changed),
        ],
    );
    // A drafted or read-only root keeps its text; what it lacks is listed.
    let refusal = Refusal::Drafted(project.0.join("paper/main.tex"));
    let held = project.run_under("paper/chapters/scheme.tex", Err(refusal));
    assert_eq!(held[0].1.withheld, [r"\usepackage{tikz}", define]);
    assert!(held[0].1.added.is_empty() && held[0].1.refused.is_some());
    assert_eq!(project.read("paper/main.tex"), root);
    let done = project.run("paper/chapters/scheme.tex");
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].1.added, [r"\usepackage{tikz}", define]);
    assert!(project.read("paper/main.tex").contains(define));
    // Complete once: nothing more the second time.
    assert_eq!(project.run("paper/chapters/scheme.tex")[0].1.text, None);
}

/// Every order of up to six saves of two entries, each lacking nothing or one
/// of two settings: lines are shown when they differ from what that entry
/// lacked at its save before, so a dismissed notice stays away and a line
/// added by hand and removed again is shown anew.
#[test]
fn withheld_lines_are_shown_once_until_what_is_lacking_changes() {
    let steps: Vec<(&str, Vec<String>)> = ["figures/a.tex", "figures/b.tex"]
        .into_iter()
        .flat_map(|entry| {
            [vec![], vec![SETTING], vec![r"\setchemfig{atom sep=3em}"]]
                .map(|lines| (entry, lines.into_iter().map(String::from).collect()))
        })
        .collect();
    for code in 0..steps.len().pow(6) {
        let saves: Vec<usize> = (0..6)
            .map(|place| code / steps.len().pow(place) % steps.len())
            .collect();
        let mut shown = Shown::default();
        for (ix, &save) in saves.iter().enumerate() {
            let (entry, lines) = &steps[save];
            let before = saves[..ix]
                .iter()
                .rev()
                .map(|&save| &steps[save])
                .find(|(earlier, _)| earlier == entry);
            let expected = !lines.is_empty() && before.is_none_or(|(_, before)| before != lines);
            assert_eq!(
                shown.is_news(Path::new("/p"), "main.tex", entry, lines),
                expected,
                "{saves:?} at {ix}"
            );
        }
    }
}
