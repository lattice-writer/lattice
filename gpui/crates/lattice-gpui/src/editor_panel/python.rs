//! Python code help in a `.py` or `.pyi` file's editor: the project's `ty`
//! server's completions, hover, signatures, errors and go to definition
//! (`lattice_editor::lsp`), switched by Settings › Editor.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui::{App, Context, Entity, Window};
use lattice_editor::lsp::document::LspDocument;
use lattice_i18n::t;

use super::{BuildPanel, EditorPanel, Project};
use crate::python_help::{docs, is_python_path};

impl EditorPanel {
    pub fn project(&self) -> &Entity<Project> {
        &self.project
    }

    /// A file outside the project, to read only: `origin` says where it is
    /// from, and is in its tab's name.
    pub fn open_external(
        path: PathBuf,
        origin: String,
        project: Entity<Project>,
        build: Entity<BuildPanel>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("could not read {}", path.display()))?;
        // The path as the server knows it: joined to the root, an absolute
        // path stays itself.
        let relative = path.to_string_lossy().replace('\\', "/");
        Ok(cx.new(|cx| {
            let mut this = Self::new(path, relative, text, None, project, build, window, cx);
            this.origin = Some(origin);
            this.editor
                .update(cx, |editor, _| editor.set_read_only(true));
            this
        }))
    }

    /// Where the file is from, when it is outside the project.
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    pub fn python_menu_open(&self) -> bool {
        self.python_menu
    }

    pub(crate) fn toggle_python_menu(&mut self, cx: &mut Context<Self>) {
        self.python_menu = !self.python_menu;
        cx.notify();
    }

    pub(crate) fn close_python_menu(&mut self, cx: &mut Context<Self>) {
        if self.python_menu {
            self.python_menu = false;
            cx.notify();
        }
    }

    /// Give a Python file the server's features, when they are on.
    pub(super) fn attach_python(&mut self, cx: &mut Context<Self>) {
        let on = crate::settings::get(cx).appearance.python_code_help;
        let python = self.project.read(cx).python().clone();
        python.update(cx, |python, cx| python.set_enabled(on, cx));
        if !on || !is_python_path(&self.relative) || self.python.is_some() {
            return;
        }
        let host = python.read(cx).host().clone();
        self.python = Some(LspDocument::attach(
            &self.lattice,
            host,
            self.relative.clone(),
            docs(),
            cx,
        ));
    }

    /// The setting changed: the help starts or stops with it.
    pub(super) fn refresh_python(&mut self, cx: &mut Context<Self>) {
        let on = crate::settings::get(cx).appearance.python_code_help;
        if !on {
            self.python = None;
            self.lattice.update(cx, |lattice, cx| {
                lattice.set_marks(lattice_editor::lsp::document::LAYER, Vec::new(), cx)
            });
        }
        self.attach_python(cx);
    }

    /// The file moved: the server's copy follows it, or the help starts or
    /// stops once its name says Python or not.
    pub(super) fn python_moved(&mut self, cx: &mut Context<Self>) {
        let relative = self.relative.clone();
        match (&self.python, is_python_path(&relative)) {
            (Some(document), true) => {
                document.update(cx, |document, cx| document.set_path(relative, cx))
            }
            (Some(_), false) => self.python = None,
            (None, true) => self.attach_python(cx),
            (None, false) => {}
        }
    }

    /// The server's go to definition for `offset`, opened when it answers:
    /// a place in the project opens at its line, one outside (the standard
    /// library, a package) in a read-only tab named for where it is from.
    pub(super) fn python_definition(&mut self, offset: usize, cx: &mut Context<Self>) -> bool {
        let Some(document) = self.python.clone() else {
            return false;
        };
        let host = self.project.read(cx).python().read(cx).host().clone();
        let task = document.read(cx).definition(offset, cx);
        cx.spawn(async move |this, cx| {
            let targets = task.await;
            let Some(target) = targets.into_iter().next() else {
                return;
            };
            this.update(cx, |_, cx| {
                let line = target.range.start.line + 1;
                match host.read(cx).path_of(&target.uri) {
                    Some(path) => cx.emit(super::EditorPanelEvent::OpenLocation { path, line }),
                    None => {
                        if let Ok(file) = target.uri.to_file_path() {
                            let origin = origin_of(&file);
                            cx.emit(super::EditorPanelEvent::OpenExternal {
                                path: file,
                                line,
                                origin,
                            });
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
        true
    }
}

/// Where a file outside the project is from, for its tab: a package's name,
/// the standard library, or the folder it is in.
fn origin_of(path: &std::path::Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    if let Some(at) = parts.iter().position(|part| part == "site-packages") {
        if let Some(package) = parts.get(at + 1) {
            return package.trim_end_matches(".py").to_string();
        }
    }
    if parts
        .iter()
        .any(|part| part == "typeshed" || part == "stdlib")
    {
        return t!("Python standard library").to_string();
    }
    path.parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}
