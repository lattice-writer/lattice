//! `open_project` on the window's side: the projects Lattice knows go to
//! `lattice_mcp::open_project`, which decides the folder, and a project no
//! window holds opens in a window of its own behind the one in front,
//! without activating the app.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures::FutureExt as _;
use gpui::{App, AppContext as _, AsyncApp, Entity, Global};
use lattice_mcp::open_project::{Known, may_open, resolve, same_folder, shared_folders};
use serde_json::{Value, json};

use super::runtime;
use crate::{
    mcp::tools::project::OpenCall,
    project::Project,
    recents::RecentProjects,
    shell::{Shell, leave_behind, windows},
};

/// How long a project may take to load before the call is told it has not.
const LOAD_DEADLINE: Duration = Duration::from_secs(30);

const WAIT: Duration = Duration::from_millis(50);

/// The folders being loaded for a call, so that two calls for one project
/// load it once and open one window.
#[derive(Default)]
struct Opening(Vec<PathBuf>);

impl Global for Opening {}

pub(super) async fn run(call: OpenCall, cx: &mut AsyncApp) -> Result<Value, String> {
    let known = cx.update(known);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let folder = cx
        .background_spawn(async move { resolve(&call.project, &known, &shared_folders(), now) })
        .await?;
    while cx.update(|cx| cx.default_global::<Opening>().0.contains(&folder)) {
        cx.background_executor().timer(WAIT).await;
    }
    if let Some(answer) = cx.update(|cx| held(&folder, cx)) {
        return Ok(answer);
    }
    // `resolve` passes a shared folder only while a window holds it, and that
    // window can have closed since.
    may_open(&folder, &shared_folders())?;
    cx.update(|cx| cx.default_global::<Opening>().0.push(folder.clone()));
    let opened = open(&folder, cx).await;
    cx.update(|cx| {
        cx.default_global::<Opening>()
            .0
            .retain(|loading| *loading != folder)
    });
    opened
}

async fn open(folder: &Path, cx: &mut AsyncApp) -> Result<Value, String> {
    let deadline = cx.background_executor().timer(LOAD_DEADLINE);
    let loaded = {
        let loading = crate::project::open(folder.to_path_buf(), cx).boxed_local();
        match futures::future::select(loading, deadline).await {
            futures::future::Either::Left((loaded, _)) => loaded,
            futures::future::Either::Right(_) => {
                return Err(format!(
                    "Lattice has not finished reading {} and opened nothing. Its drive may be \
                     slow or not connected.",
                    folder.display()
                ));
            }
        }
    };
    let project = loaded.map_err(|error| {
        cx.update(RecentProjects::check);
        format!(
            "Lattice could not open {}: {error}. Nothing was opened.",
            folder.display()
        )
    })?;
    cx.update(|cx| match held(folder, cx) {
        Some(answer) => Ok(answer),
        None => show_behind(project, cx),
    })
}

/// A window for `project` behind the one in front, the app left where it is.
fn show_behind(project: Entity<Project>, cx: &mut App) -> Result<Value, String> {
    let root = project.read(cx).root().to_path_buf();
    #[cfg(target_os = "macos")]
    let front = crate::native::front_window_number();
    #[cfg(target_os = "macos")]
    let before: Vec<_> = cx.windows();
    let (window, shell) = windows::open_window_behind(cx)
        .map_err(|error| format!("Lattice could not open a window: {error:#}"))?;
    leave_behind(cx, |cx| {
        window.update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.set_project(project, window, cx))
        })
    })
    .map_err(|error| format!("Lattice could not open a window: {error:#}"))?;
    // Not the window the writer used last, so calls that name no project
    // still go where they went.
    runtime::background(shell.entity_id(), cx);
    // The new window, and any the project's layout opened with it.
    #[cfg(target_os = "macos")]
    for handle in cx
        .windows()
        .into_iter()
        .filter(|handle| !before.contains(handle))
    {
        handle
            .update(cx, |_, window, _| {
                if let Ok(native) = crate::native::native(window) {
                    crate::native::order_behind(native, front);
                }
            })
            .ok();
    }
    // A launch that opened no window had nowhere to say it.
    crate::crash::announce_previous_crash(cx);
    Ok(answer(&windows::project_display_name(&root), &root, false))
}

/// Every project a window holds, then the recent ones.
fn known(cx: &mut App) -> Vec<Known> {
    let mut known: Vec<Known> = shells(cx)
        .iter()
        .flat_map(|shell| &shell.read(cx).projects)
        .map(|project| Known {
            name: project.name.to_string(),
            folder: project.root.clone(),
            open: true,
            opened_at: None,
        })
        .collect();
    known.extend(RecentProjects::list(cx).iter().map(|recent| Known {
        name: recent.name.clone(),
        folder: recent.path.clone(),
        open: false,
        opened_at: recent.opened_at,
    }));
    known
}

fn shells(cx: &mut App) -> Vec<Entity<Shell>> {
    cx.windows()
        .into_iter()
        .filter_map(|handle| windows::shell_of(handle, cx))
        .collect()
}

/// The answer for a project some window already holds.
fn held(folder: &Path, cx: &mut App) -> Option<Value> {
    shells(cx).iter().find_map(|shell| {
        let project = shell
            .read(cx)
            .projects
            .iter()
            .find(|held| same_folder(&held.root, folder))?;
        Some(answer(&project.name, &project.root, true))
    })
}

fn answer(name: &str, folder: &Path, already_open: bool) -> Value {
    json!({
        "project": name,
        "folder": folder,
        "alreadyOpen": already_open,
        "next": "Pass this folder as `project` in later calls.",
    })
}
