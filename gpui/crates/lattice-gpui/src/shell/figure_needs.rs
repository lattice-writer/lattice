//! A figure's entry file changed on disk (its drawing was saved with compound
//! numbers, say): the root documents that include it get what it now needs
//! (`insert/figure_needs.rs`), as the classic app does
//! (`figure-needs-actions.ts`). `figure_refresh.rs` watches, and runs this
//! again for a root the write entry refused.

use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context};
use lattice_editor::write;
use lattice_i18n::t;
use lattice_ui::components::ToastLevel;

use super::{
    Shell,
    parts::{self, Part},
};
use crate::{
    insert::{
        figure_held::Job,
        figure_needs::{Completion, Shown, complete_figure_needs},
    },
    notices::{self, Notice},
};

pub(super) const PART: Part = Part {
    install: |_, _| Box::new(FigureNeedsWatch::default()),
    views: &[],
    actions: |element, _| element,
    commands: parts::no_commands,
};

#[derive(Default)]
struct FigureNeedsWatch {
    shown: Shown,
}

impl Shell {
    pub(super) fn complete_figure_entry(&mut self, entry: String, cx: &mut Context<Self>) {
        let Some(project) = &self.project else {
            return;
        };
        let id = project.entity_id();
        let project = project.read(cx);
        let folder = project.root().to_path_buf();
        let paths: Vec<String> = project
            .manifest()
            .root_documents
            .iter()
            .map(|document| document.path.clone())
            .collect();
        // Writing a root is a command of the writer's: a draft or a read-only
        // role holds it back.
        let roots: Vec<_> = paths
            .into_iter()
            .map(|path| {
                let leave = write::permit_files(&folder, vec![folder.join(&path)], cx);
                (path, leave)
            })
            .collect();
        let done = cx.background_spawn(async move {
            let done = complete_figure_needs(&folder, &entry, &roots);
            (folder, entry, done)
        });
        cx.spawn(async move |this, cx| {
            let (folder, entry, (done, error)) = done.await;
            this.update(cx, |this, cx| {
                let refused: Vec<Vec<PathBuf>> = done
                    .iter()
                    .filter(|(_, completion)| completion.refused.is_some())
                    .map(|(root, _)| vec![folder.join(root)])
                    .collect();
                for (root, completion) in done {
                    this.tell_figure_needs(&folder, &entry, &root, completion, cx);
                }
                if let Some(error) = error {
                    notices::error(t!("Could not update the figure"), error, cx);
                }
                // Another project may be open by now.
                if this
                    .project
                    .as_ref()
                    .is_some_and(|project| project.entity_id() == id)
                {
                    this.hold_figure_job(Job::Entry(entry), refused, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn tell_figure_needs(
        &mut self,
        folder: &Path,
        entry: &str,
        root: &str,
        completion: Completion,
        cx: &mut Context<Self>,
    ) {
        let info = |message| Notice::new(ToastLevel::Info, message).source(t!("Figures"));
        if completion.text.is_some() {
            // The notice saying this root was held is out of date.
            notices::dismiss(&format!("figure-needs:{root}:{entry}"), cx);
            let message = t!(
                "Added what {entryPath} now needs to the preamble of {rootPath}",
                entryPath = entry,
                rootPath = root
            );
            notices::show(info(message).detail(completion.added.join("\n")), cx);
        }
        if let Some(unlisted) = completion.unlisted {
            let command = "\\graphicspath";
            let message = t!(
                "Add {unlisted} to the {command} in the preamble of {rootPath}",
                unlisted = unlisted,
                command = command,
                rootPath = root
            );
            let detail = t!(
                "{entryPath} finds its drawing there. {command} is set in a file the preamble loads, so Lattice does not add a second one, which would replace it.",
                entryPath = entry,
                command = command
            );
            let notice = info(message)
                .detail(detail)
                .key(format!("figure-needs-path:{entry}"))
                .persistent();
            notices::show(notice, cx);
        }
        let shown = &mut self.parts.get_mut::<FigureNeedsWatch>().shown;
        // The refusal counts as part of what was shown: once the root may be
        // written again, lines Lattice does not add are shown with the reason.
        let lacking: Vec<String> = completion
            .refused
            .iter()
            .chain(&completion.withheld)
            .cloned()
            .collect();
        if !shown.is_news(folder, root, entry, &lacking) {
            return;
        }
        let key = format!("figure-needs:{root}:{entry}");
        if let Some(refused) = completion.refused {
            let later = t!("Lattice adds these lines once the file can be written:");
            let notice = Notice::new(ToastLevel::Warning, refused)
                .source(t!("Figures"))
                .detail(format!("{later}\n\n{}", completion.withheld.join("\n")))
                .key(key)
                .persistent();
            notices::show(notice, cx);
        } else {
            let message = t!(
                "{entryPath} asks for lines in the preamble of {rootPath}",
                entryPath = entry,
                rootPath = root
            );
            let why = t!(
                "They do more than define commands, so Lattice does not add them. Add them yourself if you trust the figure:"
            );
            let notice = info(message)
                .detail(format!("{why}\n\n{}", completion.withheld.join("\n")))
                .key(key)
                .persistent();
            notices::show(notice, cx);
        }
    }
}
