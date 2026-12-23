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

use super::{Shell, build::BuildRequest};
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
                rebuild: false,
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
        menu = menu.separator().label(t!(
            "{name} was chosen for {from}, which is no longer there.",
            name = engine_name(&lost.engine),
            from = lost.document
        ));
        for (label, to) in [
            (
                t!("Use it for {to}", to = state.target.document),
                Some(state.target.document.clone()),
            ),
            (t!("Forget this choice").to_string(), None),
        ] {
            let (root, from) = (root.to_path_buf(), lost.document.clone());
            let relink = move || BuildAction::RelinkEngine {
                root: root.clone(),
                from: from.clone(),
                to: to.clone(),
            };
            menu = menu.item(act(label, Box::new(relink)));
        }
    }
    menu
}

impl Shell {
    /// Keep `engine` for `document` alone (`None`: follow the project), with
    /// an Undo. `rebuild` builds that document again, whatever tab is in
    /// front, as the card's buttons ask.
    pub(super) fn choose_engine(
        &mut self,
        root: PathBuf,
        document: String,
        engine: Option<String>,
        rebuild: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(previous) =
            self.keep_engine(&root, &document, engine.as_deref(), rebuild, window, cx)
        else {
            return;
        };
        let title = match &engine {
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
                    let previous = previous.as_deref();
                    shell.keep_engine(&root, &document, previous, rebuild, window, cx);
                })
                .ok();
        });
        notices::show(Notice::new(ToastLevel::Success, title).action(undo), cx);
    }

    /// Returns the choice it had, or `None` when nothing was saved: another
    /// project is in the window now, or the write failed.
    fn keep_engine(
        &mut self,
        root: &Path,
        document: &str,
        engine: Option<&str>,
        rebuild: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Option<String>> {
        // A card or an Undo of the project switched away from must not reach
        // a same-named file of this one.
        if self.root(cx).as_deref() != Some(root) {
            return None;
        }
        match project::set_document_engine(root, document, engine) {
            Ok(previous) => {
                self.engine_choices_changed(cx);
                if rebuild {
                    self.build_once = None;
                    self.build_target = Some(document.to_string());
                    self.show_project_pdf(window, cx);
                    self.run_build(BuildRequest::requested(), window, cx);
                }
                Some(previous)
            }
            Err(error) => {
                notices::error(t!("Couldn’t change the engine"), error, cx);
                None
            }
        }
    }

    /// Give the choice an outside rename left behind to `to`, or forget it.
    pub(super) fn relink_engine(
        &mut self,
        root: &Path,
        from: &str,
        to: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.root(cx).as_deref() != Some(root) {
            return;
        }
        let relinked = match to {
            Some(to) => project::relink_document_engine(root, from, to),
            None => project::forget_document_engines(root, from),
        };
        match relinked {
            Ok(()) => self.engine_choices_changed(cx),
            Err(error) => notices::error(t!("Couldn’t change the engine"), error, cx),
        }
    }

    /// The live preview runs under LuaLaTeX alone, so a choice can start or
    /// stop it.
    fn engine_choices_changed(&mut self, cx: &mut Context<Self>) {
        self.live_preview
            .update(cx, |live, cx| live.reconfigure(cx));
        cx.notify();
    }
}
