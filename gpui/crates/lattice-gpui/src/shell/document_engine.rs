//! The LaTeX engine a main document keeps for itself on this computer
//! (lattice-core `project/document_engine.rs`): the editor menu's submenu,
//! and what its choices and the diagnostics card's buttons do.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, Window};
use lattice_core::{
    latex,
    project::{self, DocumentEngineEntry, DocumentEngineState},
};
use lattice_i18n::t;
use lattice_ui::components::{Menu, MenuAction, ToastLevel};

use super::{Shell, build::BuildRequest, views::root_pdf_id};
use crate::{
    build_panel::{BuildAction, BuildPanel},
    notices::{self, Notice, NoticeAction},
};

const ENGINES: [&str; 3] = ["pdf", "xelatex", "lualatex"];

pub(crate) fn engine_name(engine: &str) -> &'static str {
    match engine {
        "xelatex" => "XeLaTeX",
        "lualatex" => "LuaLaTeX",
        _ => "pdfLaTeX",
    }
}

/// `menu` with "Engine for this main file" while `open` (a `.tex` of the
/// project at `root`) is in front. Its choices go out as the build panel's
/// actions, which the shell handles.
pub(crate) fn engine_submenu(
    menu: Menu,
    build: &Entity<BuildPanel>,
    root: PathBuf,
    open: &str,
) -> Menu {
    if !open.to_ascii_lowercase().ends_with(".tex") {
        return menu;
    }
    let Ok(state) = latex::document_engine_state(&root, Some(open)) else {
        return menu;
    };
    let label = match &state.target.choice {
        Some(chosen) => t!(
            "Engine for this main file: {chosen}",
            chosen = engine_name(chosen)
        ),
        None => t!("Engine for this main file").to_string(),
    };
    let build = build.clone();
    menu.submenu(label, None, move |menu, _, _| {
        engine_entries(menu, &build, &root, &state)
    })
}

fn engine_entries(
    menu: Menu,
    build: &Entity<BuildPanel>,
    root: &Path,
    state: &DocumentEngineState,
) -> Menu {
    let act = |label: String, action: Box<dyn Fn() -> BuildAction>| {
        let build = build.clone();
        MenuAction::new(label, move |_, cx| {
            build.update(cx, |build, cx| build.act(action(), cx));
        })
    };
    let section = |mut menu: Menu, entry: &DocumentEngineEntry| {
        let source = match entry.choice {
            Some(_) => t!("Chosen for this file"),
            None => t!("Follows the project default"),
        };
        menu = menu.label(t!(
            "{name} · {source}",
            name = entry.document,
            source = source
        ));
        for engine in std::iter::once(None).chain(ENGINES.map(Some)) {
            let label = match engine {
                Some(engine) => engine_name(engine).to_string(),
                None => t!(
                    "Follow the project default ({projectEngine})",
                    projectEngine = engine_name(&state.project_engine)
                ),
            };
            let (root, document) = (root.to_path_buf(), entry.document.clone());
            let choose = move || BuildAction::ChooseEngine {
                root: root.clone(),
                document: document.clone(),
                engine: engine.map(str::to_string),
            };
            menu =
                menu.item(act(label, Box::new(choose)).checked(entry.choice.as_deref() == engine));
        }
        menu
    };
    let mut menu = section(menu, &state.target);
    if let Some(current) = &state.current {
        menu = menu.separator().label(t!("For Build current document"));
        menu = section(menu, current);
    }
    if state.latexmkrc {
        menu = menu
            .separator()
            .label(t!("The project's latexmkrc may override this choice."));
    }
    for lost in &state.unmatched {
        let (root, from) = (root.to_path_buf(), lost.document.clone());
        let forget = move || BuildAction::ForgetEngine {
            root: root.clone(),
            document: from.clone(),
        };
        menu = menu
            .separator()
            .label(t!(
                "{name} was chosen for the file that was at {from}.",
                name = engine_name(&lost.engine),
                from = lost.document
            ))
            .item(act(t!("Forget this choice").to_string(), Box::new(forget)));
    }
    menu
}

impl Shell {
    /// Keep `engine` for `document` alone (`None`: follow the project) and
    /// build that document again, whatever tab is in front, with an Undo.
    pub(super) fn choose_engine(
        &mut self,
        root: PathBuf,
        document: String,
        engine: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(made) = self.keep_engine(&root, cx, |root| {
            project::set_document_engine(root, &document, engine.as_deref())
        }) else {
            return;
        };
        let change = made.change;
        self.engine_kept(&document, change, window, cx);
        // With an rc file the choice is kept, and what builds is the file's say.
        let title = match &engine {
            _ if project::runs_latexmkrc(&root) => t!(
                "Saved for {document}. The project's latexmkrc may override it.",
                document = document
            ),
            Some(engine) => t!(
                "{document} now builds with {name}.",
                document = document,
                name = engine_name(engine)
            ),
            None => t!(
                "{document} now follows the project's engine.",
                document = document
            ),
        };
        let shell = cx.entity().downgrade();
        let undo = NoticeAction::new(t!("Undo"), move |window, cx| {
            shell
                .update(cx, |shell, cx| {
                    let undone = shell.keep_engine(&root, cx, |root| {
                        project::undo_document_engine(root, &document, change)
                    });
                    if let Some(restored) = undone {
                        shell.engine_kept(&document, restored, window, cx);
                    }
                })
                .ok();
        });
        notices::show(Notice::new(ToastLevel::Success, title).action(undo), cx);
    }

    /// Run `save` on the engine choices of `root`, or `None` when nothing was
    /// saved: another project is in the window now, or the write failed.
    fn keep_engine<T>(
        &mut self,
        root: &Path,
        cx: &mut Context<Self>,
        save: impl FnOnce(&Path) -> Result<T, String>,
    ) -> Option<T> {
        // A card or an Undo of the project switched away from must not reach
        // a same-named file of this one.
        if self.root(cx).as_deref() != Some(root) {
            return None;
        }
        save(root)
            .map_err(|error| notices::error(t!("Couldn’t change the engine"), error, cx))
            .ok()
    }

    fn engine_kept(
        &mut self,
        document: &str,
        change: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.engine_choices_changed(window, cx);
        // That file and no other, whatever the main document is.
        self.build_once.retry(document, change);
        self.show_project_pdf(window, cx);
        self.run_build(BuildRequest::once(), window, cx);
    }

    /// Forget the choice an outside rename left behind.
    pub(super) fn forget_engine(
        &mut self,
        root: &Path,
        document: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let forgotten = self.keep_engine(root, cx, |root| {
            project::forget_unmatched_document_engine(root, document)
        });
        if forgotten.is_some() {
            self.engine_choices_changed(window, cx);
        }
    }

    /// A choice holds back the PDF made before it, and can start or stop the
    /// live preview, which runs under LuaLaTeX alone.
    pub(super) fn engine_choices_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The marked PDF first: it gives the live panel back to the paper's.
        self.sync_marked_pdf(window, cx);
        self.close_held_back_pdfs(window, cx);
        self.live_preview
            .update(cx, |live, cx| live.reconfigure(cx));
        cx.notify();
    }

    /// Take each PDF awaiting a rebuild off the screen and the tabs.
    fn close_held_back_pdfs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(root), Some(project)) = (self.root(cx), self.project.clone()) else {
            return;
        };
        let held: Vec<String> = self
            .root_pdfs
            .iter()
            .filter(|(document, _)| project::pdf_awaits_rebuild(&root, document))
            .map(|(document, _)| document.clone())
            .collect();
        for document in &held {
            self.root_pdfs.retain(|(open, _)| open != document);
            let id = root_pdf_id(document);
            self.engine_do(cx, |engine| engine.close(&id));
        }
        if !held.is_empty() {
            self.label_pdfs(cx);
        }
        let live = self
            .live_document
            .clone()
            .or_else(|| project.read(cx).main_document().map(str::to_string));
        if live.is_some_and(|live| project::pdf_awaits_rebuild(&root, &live))
            && !self.shows_marked_pdf()
        {
            self.pdf.update(cx, |panel, cx| panel.close(window, cx));
            project.update(cx, |project, _| project.forget_compiled());
        }
    }
}
