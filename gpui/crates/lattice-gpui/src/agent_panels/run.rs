//! The app's side of the panel tools: write the folder, install it as a
//! plugin, turn it on as the writer's consent setting says, dock it, wait for
//! the page to load, and answer with the page's console and a picture of the
//! window, so the agent can look at what it made and fix it.
//!
//! One path serves both agents: an outside agent's call arrives on the MCP
//! host (`shell/mcp_host/runtime.rs`) and the Agent panel's through
//! `agent/surface/interface.rs`, and both end here.

use std::{path::PathBuf, time::Duration};

use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity};
use lattice_core::plugins::{PluginInfo, manifest};
use lattice_settings::PanelConsent;
use serde_json::{Value, json};

use super::{
    console,
    spec::{self, Facts, Files, PANEL},
};
use crate::{
    confirm::{self, Confirm},
    mcp::tools::panel::{PanelCall, PanelPatch},
    plugin_panel::{PluginPanel, view_id},
    plugins::{self, text},
    shell::Shell,
    structured::resources,
};

/// How long a page is given to load before the answer says it has not.
const LOAD: Duration = Duration::from_secs(14);
const POLL: Duration = Duration::from_millis(150);
/// How long the page must stay settled before the picture is taken: a
/// reload by the folder's watcher, which follows a write, lands inside it.
const SETTLED: Duration = Duration::from_millis(750);

/// The window an agent's panel is shown in.
pub type Window = (Entity<Shell>, AnyWindowHandle);

/// What a panel call answers: the words, and a picture of the window.
pub struct Reply {
    pub value: Value,
    /// A PNG, base64-encoded.
    pub picture: Option<String>,
}

impl Reply {
    /// The answer for a caller whose result is data only (the Agent panel's
    /// relay): the picture rides in the value as a base64 PNG.
    pub fn into_value(self) -> Value {
        let mut value = self.value;
        if let Some(png) = self.picture {
            value["picture"] = json!({ "mimeType": "image/png", "base64": png });
        }
        value
    }
}

/// Whether Lattice asks the writer before turning on `info`, a panel an
/// agent wrote that is not yet on. `Always` asks about every new panel,
/// `NewAccess` only when it needs what Settings › Plugins asks about
/// (network, the bibliography, secrets), `Never` never.
pub fn asks(consent: PanelConsent, info: &PluginInfo) -> bool {
    match consent {
        PanelConsent::Never => false,
        PanelConsent::Always => true,
        PanelConsent::NewAccess => crate::settings::plugins_pane::asks_before_turning_on(info),
    }
}

fn dev_dir(id: &str) -> PathBuf {
    spec::dev_root(&resources::app_dirs().data).join(id)
}

fn refused(reason: impl Into<String>) -> String {
    reason.into()
}

/// Perform one panel call as `by`.
pub async fn perform(
    call: PanelCall,
    by: &str,
    window: Option<Window>,
    cx: &mut AsyncApp,
) -> Result<Reply, String> {
    log::info!("panel tool: {by} calls {}", call.id());
    let Some(window) = window else {
        return Err(refused("No Lattice window is open to show the panel in."));
    };
    match call {
        PanelCall::Create(panel) => {
            let dir = dev_dir(&panel.id);
            if dir.exists() {
                return Err(refused(format!(
                    "A panel called {} exists; change it with panel_update, or remove it first.",
                    panel.id
                )));
            }
            let facts = Facts::new(&panel);
            let text = spec::checked_manifest(&facts)?;
            let files = Files {
                html: Some(panel.html),
                extra: panel
                    .files
                    .into_iter()
                    .map(|(path, content)| (path, Some(content)))
                    .collect(),
            };
            let info = install(dir.clone(), text, files, true, cx).await?;
            finish(&facts.id, info, false, window, cx).await
        }
        PanelCall::Update(patch) => update(patch, window, cx).await,
        PanelCall::Remove { id } => remove(&id, window, cx).await,
    }
}

/// Write the folder and install it; a new folder that does not install is
/// taken away again, so a refused call leaves nothing behind.
#[allow(clippy::disallowed_methods, reason = "a panel's own folder")]
async fn install(
    dir: PathBuf,
    manifest_text: String,
    files: Files,
    new: bool,
    cx: &mut AsyncApp,
) -> Result<PluginInfo, String> {
    let host = cx.update(plugins::host);
    cx.background_spawn(async move {
        let outcome =
            spec::write(&dir, &manifest_text, &files).and_then(|()| host.install_folder(&dir));
        if outcome.is_err() && new {
            let _ = std::fs::remove_dir_all(&dir);
        }
        outcome
    })
    .await
}

async fn update(patch: PanelPatch, window: Window, cx: &mut AsyncApp) -> Result<Reply, String> {
    let dir = dev_dir(&patch.id);
    let old = manifest::read(&dir)
        .ok()
        .and_then(|manifest| Facts::of(&manifest))
        .ok_or_else(|| {
            refused(format!(
                "There is no panel called {} that you made; make it with panel_create.",
                patch.id
            ))
        })?;
    let facts = old.patched(&patch);
    let text = spec::checked_manifest(&facts)?;
    let files = Files {
        html: patch.html,
        extra: patch.files,
    };
    let info = install(dir, text, files, false, cx).await?;
    finish(&facts.id, info, true, window, cx).await
}

#[allow(clippy::disallowed_methods, reason = "a panel's own folder")]
async fn remove(id: &str, window: Window, cx: &mut AsyncApp) -> Result<Reply, String> {
    let dir = dev_dir(id);
    if Facts::of(
        &manifest::read(&dir)
            .map_err(|_| refused(format!("There is no panel called {id} that you made.")))?,
    )
    .is_none()
    {
        return Err(refused(format!("{id} is not a panel you made.")));
    }
    let plugin = spec::plugin_id(id);
    let host = cx.update(plugins::host);
    let removed = {
        let (plugin, dir) = (plugin.clone(), dir.clone());
        cx.background_spawn(async move {
            // Not installed is as good as removed; the folder goes either way.
            let _ = host.remove(&plugin);
            std::fs::remove_dir_all(&dir).map_err(|error| error.to_string())
        })
        .await
    };
    removed?;
    let (shell, handle) = window;
    cx.update(|cx| {
        console::forget(&plugin, cx);
        let _ = cx.update_window(handle, |_, _, cx| {
            shell.update(cx, |shell, cx| shell.close_plugin_panel(&plugin, PANEL, cx))
        });
    });
    cx.update(plugins::refresh).await;
    let picture = picture(handle, cx).await;
    Ok(Reply {
        value: json!({
            "status": "removed",
            "panel": id,
            "note": "The panel and its title bar button are gone and its folder is deleted.",
        }),
        picture: picture.ok(),
    })
}

/// Turn the panel on as consent says, show it, wait for its page and answer.
async fn finish(
    id: &str,
    info: PluginInfo,
    reload: bool,
    window: Window,
    cx: &mut AsyncApp,
) -> Result<Reply, String> {
    let plugin = spec::plugin_id(id);
    let before = cx.update(|cx| console::read(&plugin, PANEL, cx).generation);
    let host = cx.update(plugins::host);
    let mut access = text::permission_lines(&info.permissions);
    if !info.enabled {
        // Turned off by the writer, and the agent asks for nothing more than
        // they approved: theirs to turn on again, not the agent's.
        if info.granted.is_some() && !info.needs_review {
            return Ok(Reply {
                value: json!({
                    "status": "off",
                    "panel": id,
                    "note": "The writer turned this panel off in Settings > Plugins, so it stays off. Tell them it is updated and they can turn it on there.",
                }),
                picture: None,
            });
        }
        let consent = cx.update(|cx| crate::settings::get(cx).agent_panel_consent);
        if asks(consent, &info) {
            access.retain(|line| !line.is_empty());
            cx.update(|cx| ask_writer(&info, access.clone(), window.clone(), cx));
            return Ok(Reply {
                value: json!({
                    "status": "waiting_for_writer",
                    "panel": id,
                    "needs": access,
                    "note": "The panel is written and Lattice is asking the writer to turn it on. Tell them to answer the question in the window, then call panel_update with only the id to see the panel.",
                }),
                picture: None,
            });
        }
        let on = plugin.clone();
        cx.background_spawn(async move { host.set_enabled(&on, true) })
            .await?;
    }
    cx.update(plugins::refresh).await;
    show(&plugin, reload, &window, cx);
    let state = settle(&plugin, before, cx).await;
    let picture = picture(window.1, cx).await;
    let loaded = state.health == "running";
    let mut value = json!({
        "status": if loaded { "running" } else if state.health == "failed" { "failed" } else { "not_loaded" },
        "panel": { "id": id, "title": info.name, "plugin": plugin },
        "console": state.console(),
        "note": "A picture of the window follows, with the panel in it. Look at it and the console; fix what is wrong with panel_update. panel_remove takes the panel away.",
    });
    if let Some(error) = &state.error {
        value["error"] = json!(error);
    }
    if !loaded && state.health != "failed" {
        value["error"] = json!("The page did not finish loading in time.");
    }
    if let Err(reason) = &picture {
        value["picture"] = json!(format!("not captured: {reason}"));
    }
    Ok(Reply {
        value,
        picture: picture.ok(),
    })
}

/// Bring the panel forward (docked where its manifest puts it the first
/// time), and build its page again when `reload`.
fn show(plugin: &str, reload: bool, (shell, handle): &Window, cx: &mut AsyncApp) {
    let plugin = plugin.to_string();
    let (shell, handle) = (shell.clone(), *handle);
    cx.update(|cx| show_now(&plugin, reload, &shell, handle, cx));
}

fn show_now(
    plugin: &str,
    reload: bool,
    shell: &Entity<Shell>,
    handle: AnyWindowHandle,
    cx: &mut App,
) {
    let _ = cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_plugin_panel(plugin, PANEL, window, cx);
        });
        if reload {
            let id = view_id(plugin, PANEL);
            let panel = shell
                .read(cx)
                .panel_of_view(&id)
                .and_then(|panel| panel.view().downcast::<PluginPanel>().ok());
            if let Some(panel) = panel {
                panel.update(cx, |panel, cx| panel.reload(window, cx));
            }
        }
    });
}

/// Lattice's own permission question, in the window, for a panel that needs
/// more than the writer's consent setting lets through. The writer's yes
/// turns it on and shows it.
fn ask_writer(info: &PluginInfo, access: Vec<String>, (shell, handle): Window, cx: &mut App) {
    let plugin = info.id.clone();
    let title = lattice_i18n::t!("Turn on {name}?", name = info.name.clone());
    cx.update_window(handle, |_, _, cx| {
        confirm::ask(
            Confirm::new(title)
                .body(lattice_i18n::t!(
                    "An agent wrote this panel for you. It will be able to:"
                ))
                .list(access)
                .confirm_label(lattice_i18n::t!("Turn on"))
                .on_confirm(move |_, cx| {
                    let host = plugins::host(cx);
                    if let Err(error) = host.set_enabled(&plugin, true) {
                        crate::notices::warning(error, cx);
                        return;
                    }
                    let (shell, plugin) = (shell.clone(), plugin.clone());
                    let refreshed = plugins::refresh(cx);
                    cx.spawn(async move |cx| {
                        refreshed.await;
                        cx.update(|cx| show_now(&plugin, false, &shell, handle, cx));
                    })
                    .detach();
                }),
            cx,
        )
    })
    .ok();
}

/// Wait until the panel's page, built after `before`, has loaded or failed
/// and stayed so a moment.
async fn settle(plugin: &str, before: u64, cx: &mut AsyncApp) -> console::State {
    let started = std::time::Instant::now();
    let mut quiet_since: Option<(std::time::Instant, u64)> = None;
    loop {
        let state = cx.update(|cx| console::read(plugin, PANEL, cx));
        let new_page = state.generation > before;
        if new_page && state.settled() {
            match quiet_since {
                Some((since, generation)) if generation == state.generation => {
                    if since.elapsed() >= SETTLED {
                        return state;
                    }
                }
                _ => quiet_since = Some((std::time::Instant::now(), state.generation)),
            }
        } else {
            quiet_since = None;
        }
        if started.elapsed() >= LOAD {
            return state;
        }
        cx.background_executor().timer(POLL).await;
    }
}

async fn picture(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Result<String, String> {
    crate::interface::capture::window_png(handle, cx).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use lattice_core::plugins::{Permissions, Runtime, Source, protocol::AppRead};

    fn info(permissions: Permissions) -> PluginInfo {
        PluginInfo {
            id: "dev.lattice-agent.p".into(),
            name: "P".into(),
            version: "0.1.0".into(),
            description: None,
            license: "MIT".into(),
            repository: None,
            runtime: Runtime::None,
            source: Source::Folder { path: "/p".into() },
            enabled: false,
            permissions,
            granted: None,
            needs_review: false,
            commands: Vec::new(),
            panels: vec![
                serde_json::from_value(json!({
                    "id": "main", "title": "P", "entry": "panel/index.html", "place": "left"
                }))
                .unwrap(),
            ],
            titlebar: Vec::new(),
            secrets: Vec::new(),
            error: None,
            blocked: None,
        }
    }

    /// The captain's `panel_consent` answer on LATT-138: `new-access` asks
    /// only for network, secrets or the bibliography, and runs a panel that
    /// reads the app's data or the project's context at once; `always` asks
    /// for every new panel; `never` for none.
    #[test]
    fn consent_follows_the_writers_choice() {
        let app_only = info(Permissions {
            app_read: vec![AppRead::AgentUsage],
            ..Permissions::default()
        });
        let network = info(Permissions {
            network: vec!["https://api.example.org".into()],
            ..Permissions::default()
        });
        assert!(!asks(PanelConsent::NewAccess, &app_only));
        assert!(asks(PanelConsent::NewAccess, &network));
        assert!(asks(PanelConsent::Always, &app_only));
        assert!(asks(PanelConsent::Always, &network));
        assert!(!asks(PanelConsent::Never, &app_only));
        assert!(!asks(PanelConsent::Never, &network));
    }
}
