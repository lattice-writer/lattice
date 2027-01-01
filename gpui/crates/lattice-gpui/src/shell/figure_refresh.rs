//! Figures follow their files on disk, as the classic app's do
//! (`figure-source-refresh.ts`): a changed drawing is rendered again, a
//! changed entry brings its needs into the preamble (`figure_needs.rs`), and
//! what the write entry refused runs once it allows it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{AppContext as _, Context, EntityId, Task};
use lattice_core::project::{self as core_project, RefreshPlan};
use lattice_editor::write::{self, disk};
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::{
    Shell, drawing_drop,
    parts::{self, Part},
    pdf_figure::figure_source_path,
};
use crate::{
    insert::figure_held::{Held, Job},
    notices::{self, Notice, NoticeAction},
};

/// A file is read once its writes pause this long.
const PAUSE: Duration = Duration::from_millis(800);
const PAGE_HEADER: &str = "% editable-figure page: ";

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(FigureRefresh::default()),
    views: &[],
    actions: |element, _| element,
    commands: parts::no_commands,
};

#[derive(Default)]
struct FigureRefresh {
    /// The project whose files `waits` and `held` name.
    project: Option<(EntityId, PathBuf)>,
    /// Each job waiting or running, the latest request winning: a render that
    /// a newer save overtakes is dropped before it is installed. The flag
    /// keeps a retry from replacing a change still waiting, whose page line
    /// it does not read.
    waits: HashMap<(Job, bool), Task<()>>,
    held: Held,
}

/// The drawing an entry with a page line renders: changing the number there
/// chooses another page (`pagedDrawingOf`).
fn paged_drawing(entry_path: &str, entry_text: &str) -> Option<String> {
    if !entry_text.split('\n').nth(1)?.starts_with(PAGE_HEADER) {
        return None;
    }
    figure_source_path(entry_path, entry_text)
        .filter(|source| drawing_drop::is_drawing(Path::new(source)))
}

/// A drawing's notices, by its project, so leaving that project takes them down.
fn notice_prefix(folder: &Path) -> String {
    format!("figure-refresh:{}:", folder.display())
}

impl Shell {
    /// A project was entered: what was waiting belongs to the one before.
    pub(super) fn figure_project_entered(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let folder = self.root(cx);
        let state = self.parts.get_mut::<FigureRefresh>();
        if state.project.as_ref().is_some_and(|(old, _)| *old == id) {
            return;
        }
        state.waits.clear();
        state.held.clear();
        let left = std::mem::replace(&mut state.project, folder.map(|folder| (id, folder)));
        if let Some((_, folder)) = left {
            notices::dismiss_prefixed(&notice_prefix(&folder), cx);
        }
    }

    /// The watcher reported `paths` of the open project.
    pub(super) fn figure_files_changed(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let Some(folder) = self.root(cx) else {
            return;
        };
        for path in paths {
            if drawing_drop::is_drawing(Path::new(path)) {
                // A drawing deleted or renamed away has nothing to render.
                if folder.join(path).exists() {
                    let job = Job::Drawing {
                        path: path.clone(),
                        unattended: true,
                    };
                    self.run_figure_job(job, false, cx);
                }
            } else if path.to_ascii_lowercase().ends_with(".tex") {
                self.run_figure_job(Job::Entry(path.clone()), true, cx);
            }
        }
    }

    /// Runs what the write entry refused and now allows.
    pub(super) fn retry_held_figures(&mut self, cx: &mut Context<Self>) {
        if self.parts.get::<FigureRefresh>().held.is_empty() {
            return;
        }
        let Some(folder) = self.root(cx) else {
            return;
        };
        let mut held = std::mem::take(&mut self.parts.get_mut::<FigureRefresh>().held);
        let due = held.due(|files| write::permit_files(&folder, files.to_vec(), cx).is_ok());
        self.parts.get_mut::<FigureRefresh>().held = held;
        for job in due {
            self.run_figure_job(job, false, cx);
        }
    }

    /// Keeps what `job` was refused, and runs it at once should the refusal
    /// have lifted while it ran.
    pub(super) fn hold_figure_job(
        &mut self,
        job: Job,
        refused: Vec<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        self.parts
            .get_mut::<FigureRefresh>()
            .held
            .keep(job, refused);
        self.retry_held_figures(cx);
    }

    /// Runs `job` once its files' writes pause; a click's render starts at
    /// once. `changed` is an entry the watcher reported, whose page line may
    /// ask for another page; a retry only owes the preamble.
    fn run_figure_job(&mut self, job: Job, changed: bool, cx: &mut Context<Self>) {
        let Some(project) = &self.project else {
            return;
        };
        let id = project.entity_id();
        let folder = project.read(cx).root().to_path_buf();
        let run = job.clone();
        let task = cx.spawn(async move |this, cx| {
            if !matches!(
                run,
                Job::Drawing {
                    unattended: false,
                    ..
                }
            ) {
                cx.background_executor().timer(PAUSE).await;
            }
            // Another project may be open by now.
            let open = |this: &Shell| {
                this.project
                    .as_ref()
                    .is_some_and(|project| project.entity_id() == id)
            };
            match run {
                Job::Entry(entry) => {
                    this.update(cx, |this, cx| {
                        if open(this) {
                            this.complete_figure_entry(entry.clone(), cx);
                        }
                    })
                    .ok();
                    if !changed {
                        return;
                    }
                    let source = cx
                        .background_spawn(async move {
                            let text = core_project::read_file(&folder, &entry).ok()?;
                            paged_drawing(&entry, &text)
                        })
                        .await;
                    if let Some(path) = source {
                        this.update(cx, |this, cx| {
                            if open(this) {
                                let job = Job::Drawing {
                                    path,
                                    unattended: true,
                                };
                                this.run_figure_job(job, false, cx);
                            }
                        })
                        .ok();
                    }
                }
                Job::Drawing { path, unattended } => {
                    let plan = {
                        let (folder, path) = (folder.clone(), path.clone());
                        cx.background_spawn(async move {
                            core_project::prepare_figure_refresh(&folder, &path, unattended)
                        })
                        .await
                    };
                    let prepared = match plan {
                        Ok(RefreshPlan::Ready(prepared)) => prepared,
                        Ok(RefreshPlan::NoFigure) => return,
                        Ok(RefreshPlan::AwaitingConsent) => {
                            this.update(cx, |this, cx| {
                                if open(this) {
                                    this.ask_to_render(id, &folder, path, cx);
                                }
                            })
                            .ok();
                            return;
                        }
                        Err(error) => {
                            this.update(cx, |_, cx| {
                                notices::error(t!("Could not update the figure"), error, cx)
                            })
                            .ok();
                            return;
                        }
                    };
                    let outputs: Vec<PathBuf> = prepared
                        .outputs()
                        .iter()
                        .map(|output| folder.join(output))
                        .collect();
                    let leave = this.update(cx, |this, cx| {
                        if !open(this) {
                            return None;
                        }
                        match write::permit_files(&folder, outputs.clone(), cx) {
                            Ok(permit) => Some(permit),
                            Err(_) => {
                                let job = Job::Drawing { path, unattended };
                                this.hold_figure_job(job, vec![outputs], cx);
                                None
                            }
                        }
                    });
                    let Ok(Some(permit)) = leave else {
                        return;
                    };
                    let installed = cx
                        .background_spawn(async move {
                            disk::install_figure_refresh(&permit, &folder, &prepared)
                        })
                        .await;
                    if let Err(error) = installed {
                        this.update(cx, |_, cx| {
                            notices::error(t!("Could not update the figure"), error, cx)
                        })
                        .ok();
                    }
                }
            }
        });
        self.parts
            .get_mut::<FigureRefresh>()
            .waits
            .insert((job, changed), task);
    }

    /// A drawing changed that no one here vouches for: render it on a click.
    fn ask_to_render(&mut self, id: EntityId, folder: &Path, path: String, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let key = format!("{}{path}", notice_prefix(folder));
        let title = t!("A drawing changed: {path}", path = path);
        let detail = t!(
            "A drawing can come from anyone, so Lattice runs the drawing program only when you ask. Turn on Allow shell escape in this project's settings to update its figures as their drawings change."
        );
        let update = NoticeAction::new(t!("Update figure"), move |_, cx| {
            shell
                .update(cx, |this, cx| {
                    if this
                        .project
                        .as_ref()
                        .is_some_and(|project| project.entity_id() == id)
                    {
                        let job = Job::Drawing {
                            path: path.clone(),
                            unattended: false,
                        };
                        this.run_figure_job(job, false, cx);
                    }
                })
                .ok();
        });
        let notice = Notice::new(ToastLevel::Info, title)
            .source(t!("Figures"))
            .detail(detail)
            .action(update)
            .key(key)
            .persistent();
        notices::show(notice, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::paged_drawing;

    // `pagedDrawingOf` (figure-converters-actions.ts): only an entry with a
    // page line on its second line renders its drawing again when edited.
    #[test]
    fn only_a_paged_entry_renders_its_drawing_again() {
        let paged = "% editable-figure source: flow.drawio\r\n% editable-figure page: 2 (of 3: a, b, c)\r\n\\includegraphics{flow.pdf}\r\n";
        assert_eq!(
            paged_drawing("figures/flow.tex", paged).as_deref(),
            Some("figures/flow.drawio")
        );
        for entry in [
            "% editable-figure source: flow.drawio\n\\includegraphics{flow.pdf}\n",
            "% editable-figure source: scheme.reactio\n% editable-figure page: 1 (of 2: a, b)\n",
            "% editable-figure source: flow.drawio\n\n% editable-figure page: 1 (of 2: a, b)\n",
            "\\section{Intro}\n% editable-figure page: 1 (of 2: a, b)\n",
        ] {
            assert_eq!(paged_drawing("figures/flow.tex", entry), None, "{entry}");
        }
    }
}
