//! The interface config at work: one user-level file, `interface.json`
//! beside `settings.json`, says which named places of the window are
//! hidden and which regions are recolored, and every window follows it as
//! it changes (`docs/interface.md`).
//!
//! The model, its files and the rules that must hold in every case are
//! `lattice_settings::interface`; this module holds it in a GPUI global,
//! applies it (the regions' colors to the palette, the hidden places to
//! the title bar, the status bar and the panel headers, which ask
//! [`is_hidden`] as they draw), watches the file as the settings are
//! watched, and keeps its history across restarts. The Title bar tools
//! switches of Settings › Appearance stay in `settings.json`, where a
//! writer's earlier choices already are, and join the map through the same
//! calls, so a change made there is in the history too.
//!
//! The ways back are never hidden: Settings (⌘,), the command palette (⌘K)
//! and the menu bar's Reset Interface are anchors the map refuses to hide,
//! whatever the file names. Holding Shift while Lattice starts, or View ▸
//! Default Interface for This Session, shows the default interface until
//! the app quits, leaving the file as it is.
//!
//! Nothing here reads a project folder: the config is the writer's, in the
//! app's state directory.

mod actions;
pub mod agent;
pub mod capture;
mod change;
mod names;

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{App, Global};
use lattice_i18n::t;
use lattice_settings::{
    TitlebarTool,
    catalog::Kept,
    interface::{self, Actor, Interface, RegionColor, Setting, color_target, hide_target},
};
use lattice_ui::{LatticeTheme, Pick, Region, RegionPicks};

pub(crate) use actions::{
    DefaultInterface, ResetInterface, UndoInterfaceChange, default_interface_checked,
};
pub use change::{agent_change, project_value, take_back, writer_chose, writer_chose_project};
pub use names::{actor_label, ago, describe_change, describe_delta, kept_sentence, name_of};

/// How often the file is checked for an edit made outside this app.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

pub struct InterfaceState {
    model: Interface,
    /// The state directory, or none for a run that keeps nothing.
    dir: Option<PathBuf>,
    seen: Option<SystemTime>,
    /// Showing the default interface until the app quits.
    session_default: bool,
}

impl Global for InterfaceState {}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

/// Read the interface (or find none), carry the Title bar tools over, and
/// start watching the file; before the first window opens, after the
/// settings and the theme. `LATTICE_GPUI_DEFAULT_INTERFACE` or Shift held at
/// launch starts with the default interface.
pub fn init(scripted: bool, cx: &mut App) {
    let dir = crate::shell::workspaces::state_dir(scripted);
    let (mut model, problem) = match &dir {
        Some(dir) => Interface::load(dir),
        None => (Interface::default(), None),
    };
    if let Some(problem) = problem {
        log::warn!("{problem}; showing the default interface until it reads again");
    }
    model.tools = crate::settings::get(cx)
        .appearance
        .hidden_titlebar_tools
        .clone();
    let seen = dir
        .as_ref()
        .and_then(|dir| modified(&dir.join(interface::CONFIG_FILE)));
    let session_default = std::env::var_os("LATTICE_GPUI_DEFAULT_INTERFACE").is_some()
        || (!scripted && crate::native::shift_held());
    if session_default {
        log::info!("starting with the default interface, once");
    }
    cx.set_global(InterfaceState {
        model,
        dir,
        seen,
        session_default,
    });
    apply_regions(cx);
    actions::register(cx);
    watch(cx);
}

fn state(cx: &App) -> Option<&InterfaceState> {
    cx.try_global::<InterfaceState>()
}

/// The interface as it is, for the lists in Settings.
pub fn model(cx: &App) -> &Interface {
    &cx.global::<InterfaceState>().model
}

/// Whether the window leaves `id` out now.
pub fn is_hidden(id: &str, cx: &App) -> bool {
    state(cx).is_some_and(|state| !state.session_default && state.model.hidden(id))
}

/// Whether the default interface shows for this session.
pub fn session_default(cx: &App) -> bool {
    state(cx).is_some_and(|state| state.session_default)
}

pub fn set_session_default(on: bool, cx: &mut App) {
    let Some(state) = cx.try_global::<InterfaceState>() else {
        return;
    };
    if state.session_default == on {
        return;
    }
    cx.global_mut::<InterfaceState>().session_default = on;
    apply_regions(cx);
    crate::shell::menus::refresh(cx);
    cx.refresh_windows();
}

fn picks(model: &Interface) -> RegionPicks {
    let mut picks = RegionPicks::default();
    for region in Region::ALL {
        let color = model.color(region.id());
        picks.set(
            region,
            Pick {
                light: color.light,
                dark: color.dark,
            },
        );
    }
    picks
}

fn apply_regions(cx: &mut App) {
    let picks = match state(cx) {
        Some(state) if !state.session_default => picks(&state.model),
        _ => RegionPicks::default(),
    };
    LatticeTheme::set_regions(picks, cx);
}

/// What the files hold now: write them.
fn persist(cx: &mut App) {
    let state = cx.global_mut::<InterfaceState>();
    let Some(dir) = state.dir.clone() else {
        return;
    };
    if let Err(error) = state.model.save_config(&dir) {
        log::warn!("could not save the interface config: {error}");
    }
    if let Err(error) = state.model.save_history(&dir) {
        log::warn!("could not save the interface history: {error}");
    }
    state.seen = modified(&dir.join(interface::CONFIG_FILE));
}

/// A change was made to the model: save it, carry the Title bar tools into
/// `settings.json`, recolor and redraw every window.
fn changed(cx: &mut App) {
    persist(cx);
    let tools = cx.global::<InterfaceState>().model.tools.clone();
    if crate::settings::get(cx).appearance.hidden_titlebar_tools != tools {
        crate::settings::update_appearance(cx, |appearance| {
            appearance.hidden_titlebar_tools = tools
        });
    }
    apply_regions(cx);
    cx.refresh_windows();
}

/// Take in a change made to the Title bar tools outside these calls (a hand
/// edit of `settings.json`, another copy of the app), so it is in the history.
pub fn sync_tools(cx: &mut App) {
    if state(cx).is_none() {
        return;
    }
    let tools = crate::settings::get(cx)
        .appearance
        .hidden_titlebar_tools
        .clone();
    let recorded = cx
        .global_mut::<InterfaceState>()
        .model
        .adopt_tools(&tools, now());
    if recorded.is_some() {
        persist(cx);
        cx.refresh_windows();
    }
}

/// Make these changes as one history entry, and apply them everywhere.
pub fn edit(by: Actor, edits: Vec<(String, Setting)>, cx: &mut App) -> Option<u64> {
    state(cx)?;
    sync_tools(cx);
    let id = cx
        .global_mut::<InterfaceState>()
        .model
        .apply(by, now(), &edits);
    if id.is_some() {
        changed(cx);
    }
    id
}

/// Hide or show a place.
pub fn set_hidden(id: &str, hidden: bool, by: Actor, cx: &mut App) -> Option<u64> {
    edit(by, vec![(hide_target(id), Setting::Hidden(hidden))], cx)
}

/// Give a region this color for light and dark (each `None` for the
/// theme's own).
pub fn set_color(region: &str, color: RegionColor, by: Actor, cx: &mut App) -> Option<u64> {
    edit(by, vec![(color_target(region), Setting::Color(color))], cx)
}

/// Put the places back as the app starts (two hidden by default) and take
/// every color off, as one change.
pub fn reset_all(by: Actor, cx: &mut App) -> Option<u64> {
    state(cx)?;
    sync_tools(cx);
    let id = cx.global_mut::<InterfaceState>().model.reset_all(by, now());
    if id.is_some() {
        changed(cx);
    }
    id
}

/// Take back one change in the history, as the writer: what it leaves as it
/// is, or why it cannot, shows in a notice.
pub fn revert(id: u64, cx: &mut App) -> bool {
    use crate::notices::{self, Notice};
    match take_back(id, cx) {
        Ok(kept) => {
            if let Some(sentence) = kept_sentence(&kept) {
                notices::show(
                    Notice::new(lattice_ui::components::ToastLevel::Info, sentence)
                        .key("interface-kept"),
                    cx,
                );
            }
            true
        }
        Err(error) => {
            notices::error(t!("Couldn’t take the change back"), error, cx);
            false
        }
    }
}

/// Take back the latest change not taken back: which, and what it left.
pub fn undo(cx: &mut App) -> Result<Option<(u64, Vec<Kept>)>, String> {
    if state(cx).is_none() {
        return Ok(None);
    }
    sync_tools(cx);
    let latest = model(cx)
        .history
        .iter()
        .rev()
        .find(|entry| !entry.reverted)
        .map(|entry| entry.id);
    latest
        .map(|id| take_back(id, cx).map(|kept| (id, kept)))
        .transpose()
}

/// Check the file every second, and take in an edit made outside the app.
fn watch(cx: &mut App) {
    if cx.global::<InterfaceState>().dir.as_ref().is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(WATCH_INTERVAL).await;
            let seen = cx.update(|cx| {
                let state = cx.global::<InterfaceState>();
                let path = state.dir.as_ref()?.join(interface::CONFIG_FILE);
                let now = modified(&path);
                (now != state.seen).then_some((path, now))
            });
            let Some((path, now_modified)) = seen else {
                continue;
            };
            let text = cx
                .background_executor()
                .spawn(async move { std::fs::read_to_string(&path).ok() })
                .await;
            cx.update(|cx| {
                let state = cx.global_mut::<InterfaceState>();
                state.seen = now_modified;
                if state.model.adopt_file(text.as_deref(), now()).is_some() {
                    persist(cx);
                }
                apply_regions(cx);
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// The Title bar tool a legacy anchor stands for, for the switches in
/// Settings that name tools.
pub fn anchor_of(tool: TitlebarTool) -> Option<&'static str> {
    interface::anchor_of_tool(tool).map(|anchor| anchor.id)
}
