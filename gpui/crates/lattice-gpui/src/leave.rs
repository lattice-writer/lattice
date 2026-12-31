//! Leave to change project files ([`lattice_editor::write`]) as a command
//! takes it here, where a refusal has a notice to go to.

use std::path::{Path, PathBuf};

use gpui::App;
use lattice_editor::write::{self, Permit, Refusal};
use lattice_ui::components::ToastLevel;

use crate::notices::{self, Notice};

/// Leave for a command of the writer's in `project` that changes the files
/// `touches` accepts, or a notice saying why it has to wait.
pub(crate) fn permit_or_say(
    project: &Path,
    touches: impl Fn(&Path) -> bool + Send + Sync + 'static,
    cx: &mut App,
) -> Option<Permit> {
    said(write::permit(project, touches, cx), cx)
}

/// [`permit_or_say`] for a command that only adds files
/// ([`write::permit_new`]).
pub(crate) fn permit_new_or_say(
    project: &Path,
    touches: impl Fn(&Path) -> bool + Send + Sync + 'static,
    cx: &mut App,
) -> Option<Permit> {
    said(write::permit_new(project, touches, cx), cx)
}

/// [`permit_or_say`] for a command that writes `files`
/// ([`write::permit_files`]).
pub(crate) fn permit_files_or_say(
    project: &Path,
    files: Vec<PathBuf>,
    cx: &mut App,
) -> Option<Permit> {
    said(write::permit_files(project, files, cx), cx)
}

/// [`permit_or_say`] where the draft and read-only limits reach differently
/// ([`write::permit_for`]).
pub(crate) fn permit_for_or_say(
    project: &Path,
    rewrites: impl Fn(&Path) -> bool + Send + Sync + 'static,
    changes: impl Fn(&Path) -> bool,
    cx: &mut App,
) -> Option<Permit> {
    said(write::permit_for(project, rewrites, changes, cx), cx)
}

fn said(leave: Result<Permit, Refusal>, cx: &mut App) -> Option<Permit> {
    leave.map_err(|refusal| say(&refusal, cx)).ok()
}

pub(crate) fn say(refusal: &Refusal, cx: &mut App) {
    notices::show(Notice::new(ToastLevel::Warning, refusal.message()), cx);
}

/// For a command that picks which files of the project at `root` it writes
/// only as it runs: whether `file` is one of these kinds there.
pub(crate) fn of_kind(file: &Path, root: &Path, extensions: &[&str]) -> bool {
    file.starts_with(root)
        && file.extension().is_some_and(|own| {
            extensions
                .iter()
                .any(|extension| own.eq_ignore_ascii_case(extension))
        })
}
