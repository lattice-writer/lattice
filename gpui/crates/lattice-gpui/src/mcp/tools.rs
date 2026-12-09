//! The workspace tools, each described once: name, description, input
//! schema and what a call does.
//!
//! An agent already reads, writes and creates files with its own tools, so
//! what is here is what only Lattice can say: the projects and documents
//! open in its windows, where the caret is, what is selected in an editor, a
//! PDF, a paper, a sheet, the annotations on the passages, the build, and
//! the citations Lattice verifies. `read_file` and `write_file` stay for an
//! agent sandboxed away from the project's folder, which can reach it only
//! through them.
//!
//! A call reads a [`World`] — what Lattice's windows showed when the request
//! arrived, gathered on the main thread — and answers with a value or with an
//! [`Effect`] the app performs (a write, a reveal in a window, a bibliography
//! request, an annotations read). Nothing here touches a window, so every
//! rule this registry enforces is testable without one: the project a call is
//! for, the path scoping that keeps a tool inside that project, and the
//! refusal to write a bibliography or the `.research` folder.
//!
//! Every tool takes an optional `project`, the folder or the name of an open
//! project. Without it a call is for the project in front in the window used
//! last; a project that is not open is refused ([`World::resolve`]).
//!
//! The bibliography tools are names only here: `search_literature`, `cite`
//! and `upgrade_bibliography` carry the same names the Agent's panel uses and
//! run through the same implementation (`lattice_core::agent_literature`), so
//! a native CLI gets the citations Lattice verified rather than its own.

use std::path::Path;

use lattice_core::agent_literature::LiteratureRequest;
use serde_json::{Map, Value, json};

pub use super::world::{Build, BuildState, Site, Survey, Target, World};

/// Which annotations `list_annotations` returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationFilter {
    Open,
    Resolved,
    All,
}

/// What a call that changes or reads something asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Write `content` to the project file `relative`, which the registry has
    /// already resolved and checked.
    WriteFile { relative: String, content: String },
    /// Open the project file `path` in the window if it is not open, and put
    /// the caret at the start of the 1-based `line` and scroll it into view.
    Reveal { path: String, line: u32 },
    /// Run a bibliography request against the project.
    Literature(LiteratureRequest),
    /// Read the project's annotations from its `.research` file, which a
    /// project in a background tab has as much as one on screen.
    ListAnnotations {
        status: AnnotationFilter,
        path: Option<String>,
    },
}

impl Action {
    /// The path the call touched, for the log.
    pub fn touched(&self) -> Option<&str> {
        match self {
            Self::WriteFile { relative, .. } => Some(relative),
            Self::Reveal { path, .. } => Some(path),
            Self::ListAnnotations { path, .. } => path.as_deref(),
            Self::Literature(_) => None,
        }
    }
}

/// An action, and the project and window it is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub site: Site,
    pub action: Action,
}

/// A call's answer.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Value(Value),
    Effect(Effect),
}

/// One tool, as both surfaces describe it.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    handler: fn(&World, &Value) -> Result<Answer, String>,
}

impl Tool {
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }

    pub fn call(&self, world: &World, arguments: &Value) -> Result<Answer, String> {
        (self.handler)(world, arguments)
    }
}

/// The `project` argument every tool but `list_open` takes.
fn project_property() -> Value {
    json!({
        "type": "string",
        "description": "The open project this call is for: its folder, or its name when \
            only one open project has it (list_open names them). Without it, the \
            project in front in the window used last."
    })
}

/// A schema of `properties`, each with the `project` argument beside them.
fn schema(properties: Value, required: &[&str]) -> Value {
    let mut properties = properties.as_object().cloned().unwrap_or_default();
    properties.insert("project".into(), project_property());
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

/// Every tool. No canvas, slides, figure preview or Overleaf tool is here: a
/// native CLI gets the context only Lattice has, and nothing that could
/// change a figure or a shared project behind the writer's back.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "list_open",
        description: "Every Lattice window and the projects open in each, which \
            window was used last, which project tab is in front, each project's \
            folder, and the documents open in the project on screen with their \
            kind (latex, markdown, html, bib, sheet, board, deck, pdf, image, \
            paper). A project in a background tab is only a name and a folder.",
        schema: || json!({ "type": "object", "properties": {} }),
        handler: list_open,
    },
    Tool {
        name: "read_file",
        description: "Read a text file of a project. The path is \
            project-relative; anything outside the project is refused. Works \
            for any open project, background tabs included.",
        schema: || {
            schema(
                json!({ "path": { "type": "string", "description": "Project-relative path, such as chapters/intro.tex." } }),
                &["path"],
            )
        },
        handler: read_file,
    },
    Tool {
        name: "read_document",
        description: "What is in front in the project on screen: the file, its \
            kind, the surface the writer is working in (editor, pdf or paper), \
            the editor's text (unsaved edits included) and caret, the compiled \
            PDF's page, an Open Slide deck's slide, the cells selected in a \
            sheet, the entry selected in a .bib form.",
        schema: || schema(json!({}), &[]),
        handler: read_document,
    },
    Tool {
        name: "read_selection",
        description: "What the writer has selected, from whichever surface owns \
            the selection: the source or visual editor (an HTML file included), \
            a PDF with its page, a paper, or the cells of a sheet with their \
            values. Empty when nothing is selected.",
        schema: || schema(json!({}), &[]),
        handler: read_selection,
    },
    Tool {
        name: "list_annotations",
        description: "The writer's annotations on the project's passages: each \
            with its number, file and line, the quoted passage, the note, its \
            status and its replies. Works for any open project, background \
            tabs included.",
        schema: || {
            schema(
                json!({
                    "status": { "type": "string", "enum": ["open", "resolved", "all"], "description": "Which annotations; open by default." },
                    "path": { "type": "string", "description": "Only the annotations on this project-relative file." }
                }),
                &[],
            )
        },
        handler: list_annotations,
    },
    Tool {
        name: "compile_status",
        description: "How the last build of the project on screen ended, and its \
            diagnostics with file, line, severity and message.",
        schema: || schema(json!({}), &[]),
        handler: compile_status,
    },
    Tool {
        name: "pdf_position",
        description: "The page of the compiled PDF on screen and how many \
            pages it has.",
        schema: || schema(json!({}), &[]),
        handler: pdf_position,
    },
    Tool {
        name: "search_literature",
        description: "Search the literature services Lattice is configured \
            with (OpenAlex, Crossref and the rest) for papers matching a \
            query. Returns candidates; nothing is added to the project.",
        schema: || {
            schema(
                json!({
                    "query": { "type": "string", "description": "A title, author, DOI or arXiv id, or words to search." },
                    "precise": { "type": "boolean", "description": "Only exact metadata matches (a DOI or arXiv id)." },
                    "page": { "type": "integer", "minimum": 1, "description": "Page of results, 1-based." }
                }),
                &["query"],
            )
        },
        handler: search_literature,
    },
    Tool {
        name: "cite",
        description: "Add a paper to the project's bibliography from a DOI, \
            arXiv id, title or URL, verified by Lattice. The entry goes into \
            the project's own citations bibliography.",
        schema: || {
            schema(
                json!({ "query": { "type": "string", "description": "A DOI, arXiv id, title, or URL of the paper to cite." } }),
                &["query"],
            )
        },
        handler: cite,
    },
    Tool {
        name: "upgrade_bibliography",
        description: "Replace the bibliography's preprint entries with their \
            published records where a DOI resolves. A dry run reports what \
            would change without writing.",
        schema: || {
            schema(
                json!({ "dryRun": { "type": "boolean", "description": "Report what would change without writing it." } }),
                &[],
            )
        },
        handler: upgrade_bibliography,
    },
    Tool {
        name: "write_file",
        description: "Write a text file of a project, overwriting what is \
            there. The path is project-relative. For an agent that cannot \
            reach the project's folder itself: one that can writes files \
            directly. The bibliography is changed with cite and \
            upgrade_bibliography instead, and .research is never written.",
        schema: || {
            schema(
                json!({
                    "path": { "type": "string", "description": "Project-relative path to write." },
                    "content": { "type": "string", "description": "The file's whole new text." }
                }),
                &["path", "content"],
            )
        },
        handler: write_file,
    },
    Tool {
        name: "reveal",
        description: "Show the writer a place in the project on screen: open the \
            file in Lattice when it is not open, put the caret at the start of \
            the line and scroll it into view.",
        schema: || {
            schema(
                json!({
                    "path": { "type": "string", "description": "Project-relative path of the file." },
                    "line": { "type": "integer", "minimum": 1, "description": "1-based line number." }
                }),
                &["path", "line"],
            )
        },
        handler: reveal,
    },
];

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
pub fn call(world: &World, name: &str, arguments: &Value) -> Result<Answer, String> {
    tool(name)
        .ok_or_else(|| format!("Lattice has no tool named {name}."))?
        .call(world, arguments)
}

/// The kind a project file is, as `list_open` and the context name it.
pub fn kind_of(path: &str, is_paper: bool) -> &'static str {
    use crate::structured::StructuredKind;

    if is_paper {
        return "paper";
    }
    match StructuredKind::of(path) {
        Some(StructuredKind::Sheet) => return "sheet",
        Some(StructuredKind::Board) => return "board",
        Some(StructuredKind::Deck) => return "deck",
        _ => {}
    }
    let extension = Path::new(path)
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "tex" | "ltx" | "sty" | "cls" | "dtx" => "latex",
        "md" | "markdown" | "mdx" => "markdown",
        "html" | "htm" => "html",
        "bib" | "bibtex" => "bib",
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tif" | "tiff" | "eps" => "image",
        _ => "text",
    }
}

/// Whether a kind is edited as text in the source editor, so its buffer and
/// caret mean something.
fn is_text(kind: &str) -> bool {
    !matches!(kind, "sheet" | "board" | "deck" | "pdf" | "image" | "paper")
}

/// The project a call is for, and what its window shows of it when it is
/// on screen.
fn live<'a>(world: &'a World, arguments: &Value) -> Result<(Target<'a>, &'a Survey), String> {
    let target = world.resolve(project_arg(arguments))?;
    let survey = world.live(target)?;
    Ok((target, survey))
}

fn project_arg(arguments: &Value) -> Option<&str> {
    arguments.get("project").and_then(Value::as_str)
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

fn list_open(world: &World, _: &Value) -> Result<Answer, String> {
    let last = world.windows.len().checked_sub(1);
    let windows: Vec<Value> = world
        .windows
        .iter()
        .enumerate()
        .rev()
        .map(|(index, window)| {
            let projects: Vec<Value> = window
                .projects
                .iter()
                .enumerate()
                .map(|(position, project)| {
                    let on_screen = window.shown == Some(position);
                    let mut entry = json!({
                        "name": project.name,
                        "root": project.root.display().to_string(),
                        "onScreen": on_screen,
                    });
                    if let Some(survey) = &project.live {
                        entry["documents"] = survey
                            .documents
                            .iter()
                            .map(|document| {
                                json!({
                                    "path": document.path,
                                    "kind": document.kind,
                                    "front": document.front,
                                })
                            })
                            .collect();
                        entry["front"] = json!(front_file(survey));
                    }
                    entry
                })
                .collect();
            json!({ "window": window.id, "lastUsed": Some(index) == last, "projects": projects })
        })
        .collect();
    Ok(Answer::Value(json!({ "windows": windows })))
}

fn read_file(world: &World, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "read_file")?;
    let target = world.resolve(project_arg(arguments))?;
    let text = lattice_core::project::read_file(&target.project.root, path)?;
    Ok(Answer::Value(Value::String(text)))
}

/// The file in front in the project on screen.
fn front_file(survey: &Survey) -> Option<String> {
    survey
        .context
        .get("activeFile")
        .and_then(Value::as_str)
        .filter(|file| !file.is_empty())
        .map(str::to_string)
        .or_else(|| {
            survey
                .document
                .as_ref()
                .map(|document| document.path.clone())
        })
}

/// The fields `read_document` and `read_selection` share: the project, the
/// file in front and its kind, the surface, and what only some kinds have.
fn front(
    target: Target<'_>,
    survey: &Survey,
) -> Result<(Map<String, Value>, Option<String>), String> {
    let path =
        front_file(survey).ok_or_else(|| "No document is open in front in Lattice.".to_string())?;
    let paper = survey
        .context
        .get("activePaper")
        .is_some_and(|paper| !paper.is_null());
    let kind = kind_of(&path, paper);
    let mut out = Map::new();
    out.insert("project".into(), json!(target.project.name));
    out.insert("path".into(), json!(path));
    out.insert("kind".into(), json!(kind));
    out.insert(
        "surface".into(),
        survey
            .context
            .get("activeSurface")
            .cloned()
            .unwrap_or_else(|| json!("editor")),
    );
    if let Some(sheet) = survey.sheet.clone().filter(|_| kind == "sheet") {
        out.insert("sheet".into(), sheet);
    }
    if let Some(entry) = survey.bib_entry.clone().filter(|_| kind == "bib") {
        out.insert("bibEntry".into(), json!(entry));
    }
    Ok((out, Some(path)))
}

fn read_document(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, survey) = live(world, arguments)?;
    let (mut out, path) = front(target, survey)?;
    let kind = out["kind"].as_str().unwrap_or("text").to_string();
    if let Some(document) = survey
        .document
        .as_ref()
        .filter(|document| Some(&document.path) == path.as_ref() && is_text(&kind))
    {
        out.insert("text".into(), json!(document.text));
        out.insert(
            "caret".into(),
            json!({ "line": document.caret.0, "column": document.caret.1 }),
        );
    }
    if let Some(pages) = survey
        .context
        .get("pdfPageCount")
        .filter(|pages| !pages.is_null())
    {
        out.insert(
            "pdf".into(),
            json!({ "page": survey.context["pdfPage"], "pageCount": pages }),
        );
    }
    for (key, field) in [("presentation", "presentation"), ("paper", "activePaper")] {
        if let Some(value) = survey.context.get(field).filter(|value| !value.is_null()) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(view) = survey
        .context
        .get("paperView")
        .filter(|_| out.contains_key("paper"))
    {
        out.insert("paperView".into(), view.clone());
    }
    Ok(Answer::Value(Value::Object(out)))
}

fn read_selection(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (target, survey) = live(world, arguments)?;
    let (mut out, _) = front(target, survey)?;
    let context = &survey.context;
    // The window's shared selection names its owner; before the window has
    // reported one, the editor's own is what there is.
    let from_context = context
        .get("selectionSource")
        .and_then(Value::as_str)
        .map(|source| {
            (
                source.to_string(),
                context["selection"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                context["selectionLength"]
                    .as_u64()
                    .map(|length| length as usize),
                context
                    .get("selectionLines")
                    .filter(|lines| !lines.is_null())
                    .cloned(),
            )
        });
    let (source, text, length, lines) = match from_context {
        Some(found) => found,
        None => match &survey.selection {
            Some(selection) => (
                "editor".to_string(),
                selection.text.clone(),
                Some(selection.length),
                Some(json!({ "start": selection.lines.0, "end": selection.lines.1 })),
            ),
            None => (String::new(), String::new(), None, None),
        },
    };
    out.insert(
        "source".into(),
        if source.is_empty() {
            Value::Null
        } else {
            json!(source)
        },
    );
    out.insert(
        "length".into(),
        json!(length.unwrap_or_else(|| text.chars().count())),
    );
    out.insert("text".into(), json!(text));
    out.insert("lines".into(), lines.unwrap_or(Value::Null));
    if let Some(pdf) = context
        .get("selectionPdfDocument")
        .filter(|pdf| !pdf.is_null())
    {
        out.insert("pdfDocument".into(), pdf.clone());
    }
    Ok(Answer::Value(Value::Object(out)))
}

fn list_annotations(world: &World, arguments: &Value) -> Result<Answer, String> {
    let status = match arguments.get("status").and_then(Value::as_str) {
        None | Some("open") => AnnotationFilter::Open,
        Some("resolved") => AnnotationFilter::Resolved,
        Some("all") => AnnotationFilter::All,
        Some(other) => {
            return Err(format!(
                "list_annotations takes status open, resolved or all, not {other}."
            ));
        }
    };
    let target = world.resolve(project_arg(arguments))?;
    let path = match arguments.get("path").and_then(Value::as_str) {
        Some(path) => {
            let relative = path.replace('\\', "/");
            lattice_core::project::safe_path(&target.project.root, &relative)?;
            Some(relative)
        }
        None => None,
    };
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::ListAnnotations { status, path },
    }))
}

fn compile_status(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (_, survey) = live(world, arguments)?;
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

fn pdf_position(world: &World, arguments: &Value) -> Result<Answer, String> {
    let (_, survey) = live(world, arguments)?;
    let Some(pdf) = survey.pdf else {
        return Ok(Answer::Value(json!({ "open": false })));
    };
    Ok(Answer::Value(json!({
        "open": true,
        "page": pdf.page,
        "pageCount": pdf.page_count,
    })))
}

fn literature(
    world: &World,
    arguments: &Value,
    request: LiteratureRequest,
) -> Result<Answer, String> {
    let target = world.resolve(project_arg(arguments))?;
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::Literature(request),
    }))
}

fn search_literature(world: &World, arguments: &Value) -> Result<Answer, String> {
    let query = query_arg(arguments, "search_literature")?;
    let precise = arguments
        .get("precise")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let page = match arguments.get("page") {
        Some(_) => count_arg(arguments, "page", "search_literature")?.max(1),
        None => 1,
    };
    literature(
        world,
        arguments,
        LiteratureRequest::SearchLiterature {
            query,
            precise,
            page,
        },
    )
}

fn cite(world: &World, arguments: &Value) -> Result<Answer, String> {
    let query = query_arg(arguments, "cite")?;
    literature(world, arguments, LiteratureRequest::Cite { query })
}

fn upgrade_bibliography(world: &World, arguments: &Value) -> Result<Answer, String> {
    let dry_run = arguments
        .get("dryRun")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    literature(
        world,
        arguments,
        LiteratureRequest::UpgradeBibliography { dry_run },
    )
}

fn write_file(world: &World, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "write_file")?;
    let content = string_arg(arguments, "content", "write_file")?;
    let target = world.resolve(project_arg(arguments))?;
    // The same resolution the write itself uses, so a path outside the
    // project, a `..` escape or a symlink is refused before anything runs;
    // it is the same one that refuses a bibliography and `.research`.
    // The path is checked as it will be written, with `/` for `\`: checked
    // raw, a name that is one file on this platform could be another once
    // normalised.
    let relative = path.replace('\\', "/");
    if relative
        .split('/')
        .all(|piece| piece.is_empty() || piece == ".")
    {
        return Err(format!("{path} does not name a file."));
    }
    lattice_core::project::writable_path(&target.project.root, &relative)?;
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::WriteFile {
            relative,
            content: content.to_string(),
        },
    }))
}

fn reveal(world: &World, arguments: &Value) -> Result<Answer, String> {
    let path = string_arg(arguments, "path", "reveal")?;
    let line = count_arg(arguments, "line", "reveal")?.max(1);
    let (target, _) = live(world, arguments)?;
    // A file that is not there, or is outside the project, is refused here,
    // so the window is asked to open only a real file of this project.
    let relative = path.replace('\\', "/");
    let resolved = lattice_core::project::safe_path(&target.project.root, &relative)?;
    if !resolved.is_file() {
        return Err(format!("{path} is not a file of the project."));
    }
    Ok(Answer::Effect(Effect {
        site: target.site(),
        action: Action::Reveal {
            path: relative,
            line,
        },
    }))
}

#[cfg(test)]
mod rules;
#[cfg(test)]
pub(crate) mod tests;
