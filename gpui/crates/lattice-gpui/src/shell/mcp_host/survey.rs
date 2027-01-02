//! What the window shows, as the host's tools read it: every project tab, and
//! for the one on screen its document, caret, selection, build, PDF page and
//! the Agent's own context (`mcp::world`).

use gpui::{App, Context, Entity, Window};

use crate::build::explain::agent_message;
use crate::editor_panel::EditorPanel;
use crate::mcp::{
    tools::kind_of,
    world::{
        Build, BuildState, Diagnostic, Document, OpenDocument, Pdf, ProjectView, Selection, Survey,
        WindowView,
    },
};
use crate::shell::Shell;

impl Shell {
    /// This window as the host sees it, under `id`. `None` when it holds no
    /// project, as a window on the welcome screen.
    pub(crate) fn mcp_window(&self, id: u64, cx: &App) -> Option<WindowView> {
        let shown_root = self.root(cx)?;
        let mut projects: Vec<ProjectView> = self
            .projects
            .iter()
            .map(|project| ProjectView {
                name: project.name.to_string(),
                root: project.root.clone(),
                live: None,
            })
            .collect();
        // A window whose tabs do not list the project it shows still has
        // that project.
        if !projects.iter().any(|project| project.root == shown_root) {
            projects.push(ProjectView {
                name: shown_root
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                root: shown_root.clone(),
                live: None,
            });
        }
        let shown = projects
            .iter()
            .position(|project| project.root == shown_root);
        if let Some(at) = shown {
            projects[at].live = Some(self.mcp_survey(cx));
        }
        Some(WindowView {
            id,
            projects,
            shown,
        })
    }

    /// What the project on screen shows.
    fn mcp_survey(&self, cx: &App) -> Survey {
        let editor = self.editor_in_front(cx);
        let (document, selection) = match &editor {
            Some(editor) => {
                let panel = editor.read(cx);
                let state = crate::agent::workspace::of_editor(panel, cx);
                let text = panel
                    .editor()
                    .read(cx)
                    .buffer()
                    .read(cx)
                    .snapshot(cx)
                    .text()
                    .to_string();
                let line = state.position["line"].as_u64().unwrap_or(1) as u32;
                let column = state.position["column"].as_u64().unwrap_or(0) as u32;
                let selection = (!state.selected.text.is_empty()).then(|| Selection {
                    text: state.selected.text.clone(),
                    length: state
                        .selected
                        .length
                        .unwrap_or_else(|| state.selected.text.chars().count()),
                    lines: state.selected.lines.unwrap_or((line, line)),
                });
                (
                    Some(Document {
                        path: state.relative,
                        text,
                        caret: (line, column),
                    }),
                    selection,
                )
            }
            None => (None, None),
        };
        let front = self.active_document(cx);
        let sheet = self.sheet_in_front(front.as_deref(), cx);
        let bib_entry = editor.as_ref().and_then(|editor| {
            let bib = editor.read(cx).bib_editor()?;
            bib.read(cx).selected_key().map(str::to_string)
        });
        Survey {
            document,
            selection,
            build: Some(self.mcp_build(cx)),
            pdf: self.mcp_pdf(cx),
            context: self.agent_surface(cx).read(cx).workspace().clone(),
            sheet,
            bib_entry,
            documents: self.mcp_documents(front.as_deref(), cx),
        }
    }

    pub(super) fn mcp_build(&self, cx: &App) -> Build {
        let panel = self.build_panel.read(cx);
        let state = if panel.running().is_some() {
            BuildState::Running
        } else {
            match panel.outcome() {
                Some(outcome) if outcome.succeeded => BuildState::Succeeded,
                Some(_) => BuildState::Failed,
                None => BuildState::Idle,
            }
        };
        let diagnostics = panel
            .last()
            .into_iter()
            .flat_map(|last| last.diagnostics.iter().zip(&last.explained))
            .map(|(diagnostic, explained)| Diagnostic {
                file: diagnostic.file.clone(),
                line: diagnostic.line,
                severity: match crate::build::diagnostics::severity(&diagnostic.level) {
                    crate::build::diagnostics::Severity::Error => "error",
                    crate::build::diagnostics::Severity::Warning => "warning",
                    crate::build::diagnostics::Severity::Info => "info",
                },
                message: agent_message(diagnostic, explained.as_ref()),
            })
            .collect();
        Build {
            state,
            root_document: panel
                .outcome()
                .and_then(|outcome| outcome.root_document.clone()),
            diagnostics,
        }
    }

    fn mcp_pdf(&self, cx: &App) -> Option<Pdf> {
        let view = self.pdf.read(cx).live_view().read(cx);
        let page_count = view.page_count();
        (page_count > 0).then(|| Pdf {
            page: (view.current_page() + 1).min(page_count),
            page_count,
        })
    }

    /// The selected cells of the sheet in front, when one is.
    fn sheet_in_front(&self, front: Option<&str>, cx: &App) -> Option<serde_json::Value> {
        let front = front?;
        self.editors
            .iter()
            .filter_map(gpui::WeakEntity::upgrade)
            .find_map(|editor| {
                let editor = editor.read(cx);
                if editor.relative() != front {
                    return None;
                }
                editor.structured()?.read(cx).sheet_selection(cx)
            })
    }

    /// Every document open in this window, whatever its kind: files by their
    /// project path, papers by their reading file.
    fn mcp_documents(&self, front: Option<&str>, cx: &App) -> Vec<OpenDocument> {
        let doc = self.document(cx);
        crate::shell::views::documents_of(&doc)
            .into_iter()
            .map(|key| {
                if super::super::papers::is_reader_key(&key) {
                    let path = self
                        .reader_of(&key, cx)
                        .map_or_else(|| key.clone(), |reader| reader.read(cx).path());
                    return OpenDocument {
                        front: Some(key.as_str()) == front,
                        path,
                        kind: "paper",
                    };
                }
                OpenDocument {
                    front: Some(key.as_str()) == front,
                    kind: kind_of(&key, false),
                    path: key,
                }
            })
            .collect()
    }

    /// The editor of the document in front: the one the writer was last in,
    /// else the open editor on the document in front, else the only one open.
    /// A window nobody has clicked yet — a scripted run, or a launch whose
    /// editor never took focus — still has one.
    fn editor_in_front(&self, cx: &App) -> Option<Entity<EditorPanel>> {
        if let Some(editor) = self.active_editor() {
            return Some(editor);
        }
        let editors: Vec<Entity<EditorPanel>> = self
            .editors
            .iter()
            .filter_map(gpui::WeakEntity::upgrade)
            .collect();
        let front = self.active_document(cx);
        editors
            .iter()
            .find(|editor| Some(editor.read(cx).relative().to_string()) == front)
            .cloned()
            .or_else(|| (editors.len() == 1).then(|| editors[0].clone()))
    }

    /// Whether this window shows the project at `root`: a call never
    /// switches tabs or opens a file of another project.
    pub(crate) fn ensure_shows(&self, root: &std::path::Path, cx: &App) -> Result<(), String> {
        let shown = self.root(cx).ok_or("That window shows no project.")?;
        let same = shown == root
            || matches!((shown.canonicalize(), root.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if !same {
            return Err(format!(
                "{} is not the project on screen in its window, so Lattice does not open files in it.",
                root.display()
            ));
        }
        Ok(())
    }

    /// Open `path` of the project at `root` in this window and put the caret
    /// at `line`. The window must still show that project: a reveal never
    /// switches tabs or opens a file of another project.
    pub(crate) fn reveal_in_window(
        &mut self,
        root: &std::path::Path,
        path: &str,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.ensure_shows(root, cx)?;
        self.open_path(root.join(path), Some(line), window, cx);
        Ok(())
    }
}
