//! The workspace tools, each described once: name, description, input
//! schema and what a call does.
//!
//! A call reads a [`Survey`] — what the window showed when the request
//! arrived, gathered on the main thread — and answers with a value or with an
//! [`Action`] the app performs (a write, a reveal in the editor, a
//! bibliography request). Nothing here touches a window, so every rule this
//! registry enforces is testable without one: the argument checks, the path
//! scoping that keeps a tool inside the open project, and the refusal to
//! write a bibliography.
//!
//! The bibliography tools are names only here: `search_literature`, `cite`
//! and `upgrade_bibliography` carry the same names the Agent's panel uses and
//! run through the same implementation (`lattice_core::agent_literature`), so
//! a native CLI gets the citations Lattice verified rather than its own.

use std::path::{Path, PathBuf};

use lattice_core::agent_literature::LiteratureRequest;
use serde_json::{Value, json};

/// What the window showed when a call arrived.
#[derive(Clone, Debug, Default)]
pub struct Survey {
    /// The open project's folder, when one is open.
    pub root: Option<PathBuf>,
    /// The document in front of the writer.
    pub document: Option<Document>,
    /// The selection the Agent's panel would see (`agent::workspace`).
    pub selection: Option<Selection>,
    /// The last build, or the one running.
    pub build: Option<Build>,
    /// The compiled PDF's page, when a build has one.
    pub pdf: Option<Pdf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    /// Project-relative, forward slashes.
    pub path: String,
    pub text: String,
    /// 1-based line, 0-based column from the line's start.
    pub caret: (u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub text: String,
    /// The whole selection's length in characters, when `text` was cut.
    pub length: usize,
    /// 1-based, inclusive.
    pub lines: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildState {
    /// No build since the project opened.
    Idle,
    Running,
    Succeeded,
    Failed,
}

impl BuildState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub state: BuildState,
    /// The root document the build compiled, project-relative.
    pub root_document: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub file: Option<String>,
    pub line: Option<u32>,
    /// `error`, `warning` or `info`.
    pub severity: &'static str,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pdf {
    /// 1-based.
    pub page: usize,
    pub page_count: usize,
}

/// What a call that changes something asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Write `content` to the project file `relative`, which the registry has
    /// already resolved and checked.
    WriteFile { relative: String, content: String },
    /// Put the caret at the start of the 1-based `line` of the open document
    /// and scroll it into view.
    RevealLine { line: u32, document: Option<String> },
    /// Run a bibliography request against the open project.
    Literature(LiteratureRequest),
}

impl Action {
    /// The path the call touched, for the log.
    pub fn touched(&self) -> Option<&str> {
        match self {
            Self::WriteFile { relative, .. } => Some(relative),
            Self::RevealLine { document, .. } => document.as_deref(),
            Self::Literature(_) => None,
        }
    }
}

/// A call's answer.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Value(Value),
    Effect(Action),
}

/// One tool, as both surfaces describe it.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    handler: fn(&Survey, &Value) -> Result<Answer, String>,
}

impl Tool {
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }

    pub fn call(&self, survey: &Survey, arguments: &Value) -> Result<Answer, String> {
        (self.handler)(survey, arguments)
    }
}

/// Every tool of this phase. No canvas, slides, figure preview or Overleaf
/// tool is here yet: a native CLI gets the writing surface and nothing that
/// could change a figure or a shared project behind the writer's back.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "read_file",
        description: "Read a text file of the open project. The path is \
            project-relative; anything outside the project is refused.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Project-relative path, such as chapters/intro.tex." }
                },
                "required": ["path"]
            })
        },
        handler: read_file,
    },
    Tool {
        name: "read_document",
        description: "The text of the document open in front, its \
            project-relative path and its caret. The text is the editor's \
            buffer, unsaved edits included.",
        schema: no_arguments,
        handler: read_document,
    },
    Tool {
        name: "read_selection",
        description: "The text selected in the document in front, with the \
            lines it spans. Empty when nothing is selected.",
        schema: no_arguments,
        handler: read_selection,
    },
    Tool {
        name: "compile_status",
        description: "How the last build of the open project ended, and its \
            diagnostics with file, line, severity and message.",
        schema: no_arguments,
        handler: compile_status,
    },
    Tool {
        name: "pdf_position",
        description: "The page of the compiled PDF on screen and how many \
            pages it has.",
        schema: no_arguments,
        handler: pdf_position,
    },
    Tool {
        name: "search_literature",
        description: "Search the literature services Lattice is configured \
            with (OpenAlex, Crossref and the rest) for papers matching a \
            query. Returns candidates; nothing is added to the project.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "A title, author, DOI or arXiv id, or words to search." },
                    "precise": { "type": "boolean", "description": "Only exact metadata matches (a DOI or arXiv id)." },
                    "page": { "type": "integer", "minimum": 1, "description": "Page of results, 1-based." }
                },
                "required": ["query"]
            })
        },
        handler: search_literature,
    },
    Tool {
        name: "cite",
        description: "Add a paper to the project's bibliography from a DOI, \
            arXiv id, title or URL, verified by Lattice. The entry goes into \
            the project's own citations bibliography.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "A DOI, arXiv id, title, or URL of the paper to cite." }
                },
                "required": ["query"]
            })
        },
        handler: cite,
    },
    Tool {
        name: "upgrade_bibliography",
        description: "Replace the bibliography's preprint entries with their \
            published records where a DOI resolves. A dry run reports what \
            would change without writing.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "dryRun": { "type": "boolean", "description": "Report what would change without writing it." }
                }
            })
        },
        handler: upgrade_bibliography,
    },
    Tool {
        name: "write_file",
        description: "Write a text file of the open project, overwriting what \
            is there. The path is project-relative. The bibliography is \
            changed with cite and upgrade_bibliography instead.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Project-relative path to write." },
                    "content": { "type": "string", "description": "The file's whole new text." }
                },
                "required": ["path", "content"]
            })
        },
        handler: write_file,
    },
    Tool {
        name: "reveal_line",
        description: "Put the caret at the start of a line of the open \
            document and scroll it into view, so the writer sees it.",
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "line": { "type": "integer", "minimum": 1, "description": "1-based line number." },
                    "path": { "type": "string", "description": "The document's project-relative path, when more than one could be meant." }
                },
                "required": ["line"]
            })
        },
        handler: reveal_line,
    },
];

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {} })
}

/// The tool named `name`, when this registry has one.
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// Every tool as `tools/list` answers it.
pub fn listed() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input_schema(),
            })
        })
        .collect()
}

/// Run the tool `name` as `arguments` asks it.
pub fn call(survey: &Survey, name: &str, arguments: &Value) -> Result<Answer, String> {
    tool(name)
        .ok_or_else(|| format!("Lattice has no tool named {name}."))?
        .call(survey, arguments)
}

fn root(survey: &Survey) -> Result<&Path, String> {
    survey
        .root
        .as_deref()
        .ok_or_else(|| "No project is open in Lattice.".to_string())
}

/// The longest query the literature tools take, as the sandboxed Agent's own
/// path bounds it (`agent_literature::AgentBibliographyMutation`).
const MAX_QUERY_CHARS: usize = 4_096;

fn query_arg(arguments: &Value, tool: &str) -> Result<String, String> {
    let query = string_arg(arguments, "query", tool)?.trim();
    if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "{tool} needs a query of between 1 and {MAX_QUERY_CHARS} characters."
        ));
    }
    Ok(query.to_string())
}

fn string_arg<'a>(arguments: &'a Value, key: &str, tool: &str) -> Result<&'a str, String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{tool} needs a `{key}` string."))
}

fn count_arg(arguments: &Value, key: &str, tool: &str) -> Result<u32, String> {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| format!("{tool} needs a `{key}` positive integer."))
}

fn read_file(survey: &Survey, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "read_file")?;
    let root = root(survey)?;
    let text = lattice_core::project::read_file(root, path)?;
    Ok(Answer::Value(Value::String(text)))
}

fn read_document(survey: &Survey, _: &Value) -> Result<Answer, String> {
    let document = survey
        .document
        .as_ref()
        .ok_or_else(|| "No document is open in front in Lattice.".to_string())?;
    Ok(Answer::Value(json!({
        "path": document.path,
        "text": document.text,
        "caret": { "line": document.caret.0, "column": document.caret.1 },
    })))
}

fn read_selection(survey: &Survey, _: &Value) -> Result<Answer, String> {
    let document = survey
        .document
        .as_ref()
        .ok_or_else(|| "No document is open in front in Lattice.".to_string())?;
    let selected = survey.selection.clone().unwrap_or(Selection {
        text: String::new(),
        length: 0,
        lines: (0, 0),
    });
    Ok(Answer::Value(json!({
        "path": document.path,
        "text": selected.text,
        "length": selected.length,
        "lines": { "start": selected.lines.0, "end": selected.lines.1 },
    })))
}

fn compile_status(survey: &Survey, _: &Value) -> Result<Answer, String> {
    root(survey)?;
    let build = survey.build.clone().unwrap_or(Build {
        state: BuildState::Idle,
        root_document: None,
        diagnostics: Vec::new(),
    });
    let diagnostics: Vec<Value> = build
        .diagnostics
        .iter()
        .map(|diagnostic| {
            json!({
                "file": diagnostic.file,
                "line": diagnostic.line,
                "severity": diagnostic.severity,
                "message": diagnostic.message,
            })
        })
        .collect();
    Ok(Answer::Value(json!({
        "state": build.state.name(),
        "rootDocument": build.root_document,
        "diagnostics": diagnostics,
    })))
}

fn pdf_position(survey: &Survey, _: &Value) -> Result<Answer, String> {
    root(survey)?;
    let Some(pdf) = survey.pdf else {
        return Ok(Answer::Value(json!({ "open": false })));
    };
    Ok(Answer::Value(json!({
        "open": true,
        "page": pdf.page,
        "pageCount": pdf.page_count,
    })))
}

fn search_literature(_: &Survey, arguments: &Value) -> Result<Answer, String> {
    let query = query_arg(arguments, "search_literature")?;
    let precise = arguments
        .get("precise")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let page = match arguments.get("page") {
        Some(_) => count_arg(arguments, "page", "search_literature")?.max(1),
        None => 1,
    };
    Ok(Answer::Effect(Action::Literature(
        LiteratureRequest::SearchLiterature {
            query,
            precise,
            page,
        },
    )))
}

fn cite(_: &Survey, arguments: &Value) -> Result<Answer, String> {
    let query = query_arg(arguments, "cite")?;
    Ok(Answer::Effect(Action::Literature(
        LiteratureRequest::Cite { query },
    )))
}

fn upgrade_bibliography(_: &Survey, arguments: &Value) -> Result<Answer, String> {
    let dry_run = arguments
        .get("dryRun")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Answer::Effect(Action::Literature(
        LiteratureRequest::UpgradeBibliography { dry_run },
    )))
}

fn write_file(survey: &Survey, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "write_file")?;
    let content = string_arg(arguments, "content", "write_file")?;
    let root = root(survey)?;
    // The same resolution the write itself uses, so a path outside the
    // project, a `..` escape or a symlink is refused before anything runs.
    lattice_core::project::writable_path(root, path)?;
    Ok(Answer::Effect(Action::WriteFile {
        relative: path.replace('\\', "/"),
        content: content.to_string(),
    }))
}

fn reveal_line(survey: &Survey, arguments: &Value) -> Result<Answer, String> {
    let line = count_arg(arguments, "line", "reveal_line")?.max(1);
    let document = survey
        .document
        .as_ref()
        .ok_or_else(|| "No document is open in front in Lattice.".to_string())?;
    let asked = arguments.get("path").and_then(Value::as_str);
    if let Some(path) = asked
        && path.replace('\\', "/") != document.path
    {
        return Err(format!(
            "{path} is not the document in front ({}).",
            document.path
        ));
    }
    Ok(Answer::Effect(Action::RevealLine {
        line,
        document: Some(document.path.clone()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
        std::fs::write(dir.path().join("main.tex"), "\\documentclass{article}\n").unwrap();
        std::fs::write(dir.path().join("chapters/intro.tex"), "Hello\n").unwrap();
        std::fs::write(dir.path().join("references.bib"), "@article{a}\n").unwrap();
        dir
    }

    fn survey(dir: &tempfile::TempDir) -> Survey {
        Survey {
            root: Some(dir.path().to_path_buf()),
            document: Some(Document {
                path: "chapters/intro.tex".into(),
                text: "Hello\n".into(),
                caret: (1, 2),
            }),
            selection: Some(Selection {
                text: "Hell".into(),
                length: 4,
                lines: (1, 1),
            }),
            build: Some(Build {
                state: BuildState::Failed,
                root_document: Some("main.tex".into()),
                diagnostics: vec![Diagnostic {
                    file: Some("main.tex".into()),
                    line: Some(3),
                    severity: "error",
                    message: "Undefined control sequence.".into(),
                }],
            }),
            pdf: Some(Pdf {
                page: 2,
                page_count: 7,
            }),
        }
    }

    fn text(answer: Answer) -> String {
        match answer {
            Answer::Value(Value::String(text)) => text,
            other => panic!("expected a text answer, got {other:?}"),
        }
    }

    #[test]
    fn every_tool_is_described_with_a_valid_schema() {
        let mut names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "two tools share a name");
        for tool in TOOLS {
            let schema = tool.input_schema();
            assert_eq!(schema["type"], "object", "{}", tool.name);
            assert!(schema["properties"].is_object(), "{}", tool.name);
            assert!(!tool.description.trim().is_empty(), "{}", tool.name);
            // A schema that requires nothing must accept `{}`; a tool that
            // needs an argument names it, and the handler refuses without it.
            let required: Vec<&str> = schema["required"]
                .as_array()
                .map(|names| names.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let handler = tool.call(&Survey::default(), &json!({}));
            match required.first() {
                Some(first) => {
                    let error = handler.expect_err(tool.name);
                    assert!(
                        error.contains(first),
                        "{} names `{first}` in its schema but its handler says {error}",
                        tool.name
                    );
                }
                None => {
                    // Tools with no arguments read the window, which this
                    // empty survey has nothing of; the bibliography ones
                    // answer with the request they would run.
                    if let Err(error) = &handler {
                        assert!(
                            !error.contains("needs a"),
                            "{} needs an argument its schema does not require: {error}",
                            tool.name
                        );
                    }
                }
            }
        }
        let listed = listed();
        assert_eq!(listed.len(), TOOLS.len());
        assert_eq!(listed[0]["inputSchema"]["type"], "object");
    }

    #[test]
    fn a_file_reads_and_a_path_outside_the_project_does_not() {
        let dir = project();
        let survey = survey(&dir);
        let read = |path: &str| call(&survey, "read_file", &json!({ "path": path }));
        assert_eq!(text(read("chapters/intro.tex").unwrap()), "Hello\n");
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.tex"), "no").unwrap();
        for refused in [
            "../secret.tex",
            "chapters/../../secret.tex",
            outside.path().to_str().unwrap(),
            "/etc/hosts",
            "",
        ] {
            assert!(
                read(refused).is_err(),
                "{refused} was read from outside the project"
            );
        }
        // A file that is not there says so rather than pretending.
        assert!(read("chapters/missing.tex").is_err());
        // The project's own root is what a call without one refuses.
        let none = Survey::default();
        assert!(call(&none, "read_file", &json!({ "path": "main.tex" })).is_err());
    }

    #[test]
    fn a_read_refuses_a_traversal_the_platform_would_resolve() {
        let dir = project();
        let survey = survey(&dir);
        // The escape in the middle of a path is refused, not normalised away.
        let error = call(
            &survey,
            "read_file",
            &json!({ "path": "chapters/../main.tex" }),
        )
        .expect_err("a path with `..` is refused");
        assert!(
            error.contains("outside the project") || error.contains("no longer exists"),
            "{error}"
        );
    }

    #[test]
    fn the_window_is_reported_as_the_writer_sees_it() {
        let dir = project();
        let survey = survey(&dir);
        let document = match call(&survey, "read_document", &json!({})).unwrap() {
            Answer::Value(value) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(document["path"], "chapters/intro.tex");
        assert_eq!(document["text"], "Hello\n");
        assert_eq!(document["caret"]["line"], 1);
        assert_eq!(document["caret"]["column"], 2);
        let selection = match call(&survey, "read_selection", &json!({})).unwrap() {
            Answer::Value(value) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(selection["text"], "Hell");
        assert_eq!(selection["lines"]["end"], 1);
        let build = match call(&survey, "compile_status", &json!({})).unwrap() {
            Answer::Value(value) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(build["state"], "failed");
        assert_eq!(build["rootDocument"], "main.tex");
        assert_eq!(build["diagnostics"][0]["file"], "main.tex");
        assert_eq!(build["diagnostics"][0]["line"], 3);
        assert_eq!(build["diagnostics"][0]["severity"], "error");
        let pdf = match call(&survey, "pdf_position", &json!({})).unwrap() {
            Answer::Value(value) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(pdf["page"], 2);
        assert_eq!(pdf["pageCount"], 7);
        // A window with nothing open says so instead of inventing a state.
        let empty = Survey {
            root: Some(dir.path().to_path_buf()),
            ..Survey::default()
        };
        assert!(call(&empty, "read_document", &json!({})).is_err());
        let idle = match call(&empty, "compile_status", &json!({})).unwrap() {
            Answer::Value(value) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(idle["state"], "idle");
        assert_eq!(idle["diagnostics"].as_array().unwrap().len(), 0);
        assert_eq!(
            call(&empty, "pdf_position", &json!({})).unwrap(),
            Answer::Value(json!({ "open": false }))
        );
    }

    #[test]
    fn a_write_is_scoped_and_never_reaches_the_bibliography() {
        let dir = project();
        let survey = survey(&dir);
        let write = |path: &str, content: &str| {
            call(
                &survey,
                "write_file",
                &json!({ "path": path, "content": content }),
            )
        };
        assert_eq!(
            write("chapters/new.tex", "x").unwrap(),
            Answer::Effect(Action::WriteFile {
                relative: "chapters/new.tex".into(),
                content: "x".into(),
            })
        );
        for refused in ["../escape.tex", "/tmp/escape.tex", "references.bib"] {
            let error = write(refused, "x").expect_err(refused);
            assert!(!error.is_empty());
        }
        assert!(!dir.path().parent().unwrap().join("escape.tex").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("references.bib")).unwrap(),
            "@article{a}\n"
        );
        // A tool that needs its arguments refuses an incomplete call.
        assert!(call(&survey, "write_file", &json!({ "path": "a.tex" })).is_err());
    }

    #[test]
    fn the_bibliography_tools_ask_lattice_to_run_them() {
        let survey = Survey::default();
        let search = call(
            &survey,
            "search_literature",
            &json!({ "query": "attention", "precise": true, "page": 2 }),
        )
        .unwrap();
        assert_eq!(
            search,
            Answer::Effect(Action::Literature(LiteratureRequest::SearchLiterature {
                query: "attention".into(),
                precise: true,
                page: 2,
            }))
        );
        assert_eq!(
            call(&survey, "cite", &json!({ "query": "1706.03762" })).unwrap(),
            Answer::Effect(Action::Literature(LiteratureRequest::Cite {
                query: "1706.03762".into(),
            }))
        );
        assert_eq!(
            call(&survey, "upgrade_bibliography", &json!({ "dryRun": true })).unwrap(),
            Answer::Effect(Action::Literature(LiteratureRequest::UpgradeBibliography {
                dry_run: true
            }))
        );
        assert!(call(&survey, "search_literature", &json!({})).is_err());
        assert!(
            call(
                &survey,
                "search_literature",
                &json!({ "query": "x", "page": "two" })
            )
            .is_err()
        );
        assert!(call(&survey, "no_such_tool", &json!({})).is_err());
    }

    #[test]
    fn a_reveal_names_the_document_it_is_for() {
        let dir = project();
        let survey = survey(&dir);
        assert_eq!(
            call(&survey, "reveal_line", &json!({ "line": 12 })).unwrap(),
            Answer::Effect(Action::RevealLine {
                line: 12,
                document: Some("chapters/intro.tex".into()),
            })
        );
        assert_eq!(
            call(
                &survey,
                "reveal_line",
                &json!({ "line": 12, "path": "chapters/intro.tex" })
            )
            .unwrap(),
            Answer::Effect(Action::RevealLine {
                line: 12,
                document: Some("chapters/intro.tex".into()),
            })
        );
        assert!(
            call(
                &survey,
                "reveal_line",
                &json!({ "line": 12, "path": "main.tex" })
            )
            .is_err()
        );
        assert!(call(&survey, "reveal_line", &json!({ "line": 0 })).is_ok());
        assert!(call(&survey, "reveal_line", &json!({ "line": -3 })).is_err());
    }
}
