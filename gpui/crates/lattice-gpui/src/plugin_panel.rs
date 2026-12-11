//! A plugin's panel (docs/plugins.md, "Panels"): a page of the plugin's own
//! folder in a webview island, in a workspace panel that docks, floats,
//! hides and is saved with the layout like any other.
//!
//! The island serves that one folder on an origin of its own, under the
//! policy lattice-core builds from the plugin's manifest and grant
//! ([`lattice_core::plugins::panels::policy`]), so the page can load nothing
//! and reach nothing else. What it learns of the app it learns here, through
//! `window.lattice` ([`PAGE_CLIENT`]): `read(topic)` and `subscribe(topic,
//! callback)`, each answered by [`PluginHost::panel_read`], which refuses any
//! topic the manifest does not declare or the writer did not grant.
//!
//! A panel never takes the window down with it. Every way a page can fail
//! shows the same placeholder, with Reload and Show error: a page that
//! throws while it loads, never reports ready, is missing, stops answering,
//! or whose webview cannot be built. A hidden panel's page is torn down like
//! any island's. A plugin installed from a folder reloads its panel when a
//! file in the folder changes.

use std::{
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use futures::{channel::oneshot, future::Either};
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Task, WeakEntity, Window, div, px,
};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use lattice_core::plugins::{
    PluginHost, ProjectInput,
    panels::{PanelData, PanelEntry, PanelError, Topic, policy},
    protocol::AppRead,
};
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Icon, TextRole, TextRoleStyle as _, components::Button, icons::LUCIDE,
};
use lattice_webview::{
    Bundle, FileScope, Island, IslandConfig, IslandEvent, IslandState, IslandTheme, Sandbox,
};
use serde_json::{Value, json};

use crate::{agent_panels::console, shell::Shell};

/// How often a shown panel looks at its plugin: still installed, still
/// granted, files changed, and the data its page subscribed to.
const TICK: Duration = Duration::from_secs(2);
/// How long a page may take to report ready.
const LOAD_LIMIT: Duration = Duration::from_secs(10);
/// How long a page that was ready may leave a trivial script unanswered
/// before it counts as hung.
const HANG_LIMIT: Duration = Duration::from_secs(8);

/// The view kind of every plugin panel; the plugin and the panel are its
/// parameters.
pub const VIEW_KIND: &str = "plugin-panel";

/// The id of the view that shows panel `panel` of plugin `plugin`.
pub fn view_id(plugin: &str, panel: &str) -> String {
    format!("plugin:{plugin}:{panel}")
}

/// What the page's script calls: `window.lattice`, over the island bridge.
/// Run in the main frame after the bridge, before the page's own scripts.
pub const PAGE_CLIENT: &str = r#"
(() => {
  const host = window.latticeHost;
  const failure = (error) => {
    let code = "failed";
    let message = String((error && error.message) || error);
    try {
      const parsed = JSON.parse(message);
      if (parsed && parsed.code) {
        code = parsed.code;
        message = parsed.message || message;
      }
    } catch (_) {}
    const out = new Error(message);
    out.code = code;
    return out;
  };
  const text = (value) => {
    if (value instanceof Error) return value.stack || value.message;
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };
  for (const level of ["log", "info", "warn", "error"]) {
    const original = console[level].bind(console);
    console[level] = (...args) => {
      original(...args);
      try { host.post("panel:log", { level, message: args.map(text).join(" ") }); } catch (_) {}
    };
  }
  window.addEventListener("unhandledrejection", (event) => {
    host.post("panel:log", { level: "error", message: "Unhandled rejection: " + text(event.reason) });
  });
  const listeners = new Map();
  host.on("lattice:topic", (update) => {
    for (const listener of [...(listeners.get(update.topic) || [])]) {
      try {
        listener(update.value, update.error ? failure(JSON.stringify(update.error)) : undefined);
      } catch (error) {
        console.error(error);
      }
    }
  });
  let loaded = false;
  Object.defineProperty(window, "lattice", {
    configurable: false,
    writable: false,
    value: Object.freeze({
      read(topic) {
        return host.request("lattice:read", { topic: String(topic) }).catch((error) => {
          throw failure(error);
        });
      },
      subscribe(topic, listener) {
        topic = String(topic);
        if (!listeners.has(topic)) listeners.set(topic, new Set());
        listeners.get(topic).add(listener);
        host
          .request("lattice:subscribe", { topic })
          .then((value) => listener(value, undefined))
          .catch((error) => listener(undefined, failure(error)));
        return () => {
          const set = listeners.get(topic);
          if (!set || !set.delete(listener)) return;
          if (set.size === 0) {
            listeners.delete(topic);
            host.post("lattice:unsubscribe", { topic });
          }
        };
      },
    }),
  });
  window.addEventListener("error", (event) => {
    host.post(loaded ? "panel:log" : "panel:error", { level: "error", message: String(event.message || "error") });
  });
  const ready = () => {
    loaded = true;
    host.ready();
  };
  if (document.readyState === "complete") ready();
  else window.addEventListener("load", ready, { once: true });
})();
"#;

/// Where a panel's page is.
#[derive(Clone, Debug, PartialEq)]
enum Health {
    /// Built, not yet ready.
    Loading {
        since: std::time::Instant,
    },
    Running,
    /// The page failed; the words say how.
    Failed(String),
    /// The plugin is gone, off, or no longer granted what it asks.
    Unavailable,
}

/// What the app can tell a panel, read on the main thread and answered from
/// anywhere.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub project: Option<ProjectInput>,
    pub build: Value,
    pub usage: Value,
}

impl PanelData for Snapshot {
    fn project(&self) -> Option<ProjectInput> {
        self.project.clone()
    }

    fn app(&self, read: AppRead) -> Value {
        match read {
            AppRead::BuildStatus => self.build.clone(),
            AppRead::AgentUsage => self.usage.clone(),
        }
    }
}

/// What one look at the plugin found.
struct Look {
    entry: Option<PanelEntry>,
    /// A change in the plugin's folder shows as a different stamp.
    stamp: Option<u128>,
    page_exists: bool,
    values: Vec<(Topic, Result<Value, PanelError>)>,
}

pub struct PluginPanel {
    focus_handle: FocusHandle,
    shell: WeakEntity<Shell>,
    plugin: String,
    panel: String,
    entry: Option<PanelEntry>,
    island: Option<Entity<Island>>,
    health: Health,
    shown: bool,
    show_error: bool,
    stamp: Option<u128>,
    /// The topics the page subscribed to, with what it was last told.
    subscribed: HashMap<Topic, Option<Value>>,
    /// When a hang probe was last sent, so one runs at a time.
    probing: bool,
    ticker: Option<Task<()>>,
    _island_events: Option<Subscription>,
}

impl EventEmitter<PanelEvent> for PluginPanel {}

impl Focusable for PluginPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for PluginPanel {
    fn panel_name(&self) -> &'static str {
        "PluginPanel"
    }

    fn closable(&self, _: &App) -> bool {
        true
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        // The page loads only while shown, so the load limit counts from
        // when it is shown, not from when it was hibernated or installed.
        if active && let Health::Loading { .. } = self.health {
            self.health = Health::Loading {
                since: std::time::Instant::now(),
            };
        }
        self.sync_island(cx);
        if active {
            self.start_ticker(window, cx);
        } else {
            self.ticker = None;
        }
        cx.notify();
    }

    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = false;
        self.ticker = None;
        self.sync_island(cx);
    }
}

impl Panel for PluginPanel {
    fn tab_name(&self, _: &App) -> Option<SharedString> {
        Some(self.title().into())
    }

    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        PluginPanel::title(self)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

/// The icon a manifest names, or the plugin mark.
pub fn icon_of(name: Option<&str>) -> Icon {
    name.and_then(|name| {
        LUCIDE
            .iter()
            .find(|(_, lucide)| *lucide == name)
            .map(|(icon, _)| *icon)
    })
    .unwrap_or(Icon::PUZZLE)
}

/// A host label for `plugin`'s origin, apart from every other plugin's.
fn origin_host(plugin: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in plugin.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("p-{hash:016x}")
}

/// The newest change in `dir`, as a number that differs after any edit,
/// addition or removal: the newest modification time in nanoseconds, with
/// the file count mixed in. Skips what a plugin's tooling leaves.
fn folder_stamp(dir: &Path) -> u128 {
    fn walk(dir: &Path, depth: usize, newest: &mut u128, count: &mut u128) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "node_modules" || name == ".git" {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            *count += 1;
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or(0, |since| since.as_nanos());
            *newest = (*newest).max(modified);
            if meta.is_dir() && depth < 4 && *count < 2000 {
                walk(&entry.path(), depth + 1, newest, count);
            }
        }
    }
    let (mut newest, mut count) = (0, 0);
    walk(dir, 0, &mut newest, &mut count);
    newest ^ (count << 100)
}

/// A refusal as the page reads it: its code and the words to show.
fn failure_json(error: &PanelError) -> Value {
    let code = serde_json::to_value(error)
        .ok()
        .and_then(|value| value.get("code").cloned())
        .unwrap_or_else(|| json!("failed"));
    json!({ "code": code, "message": error.to_string() })
}

impl PluginPanel {
    pub fn new(
        shell: WeakEntity<Shell>,
        plugin: String,
        panel: String,
        entry: Option<PanelEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            shell,
            plugin,
            panel,
            entry: None,
            island: None,
            health: Health::Unavailable,
            shown: false,
            show_error: false,
            stamp: None,
            subscribed: HashMap::new(),
            probing: false,
            ticker: None,
            _island_events: None,
        };
        if entry.is_none() {
            // The window's plugin list may not have been read yet (a saved
            // layout brings its panels back before the first read lands), so
            // an unknown panel is loading, never "off", until the store has
            // been asked once, shown or not.
            this.health = Health::Loading {
                since: std::time::Instant::now(),
            };
            this.look_up(window, cx);
        } else {
            this.install(entry, window, cx);
        }
        this
    }

    /// Ask the plugin store for this panel once, off the main thread.
    fn look_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host: Arc<PluginHost> = crate::plugins::host(cx);
        let (plugin, panel) = (self.plugin.clone(), self.panel.clone());
        cx.spawn_in(window, async move |this, cx| {
            let entry = cx
                .background_executor()
                .spawn(async move {
                    host.panels()
                        .into_iter()
                        .find(|entry| entry.plugin_id == plugin && entry.id == panel)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.island.is_none() {
                    this.install(entry, window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn icon(&self) -> Icon {
        icon_of(self.entry.as_ref().and_then(|entry| entry.icon.as_deref()))
    }

    pub fn island(&self) -> Option<&Entity<Island>> {
        self.island.as_ref()
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.health, Health::Failed(_))
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self.health, Health::Unavailable)
    }

    pub fn is_running(&self) -> bool {
        matches!(self.health, Health::Running)
    }

    /// The tab's words: the manifest's title, else the panel's id.
    fn title(&self) -> String {
        self.entry
            .as_ref()
            .map_or_else(|| self.panel.clone(), |entry| entry.title.clone())
    }

    /// Show `entry`'s page in a new island (or none, when the plugin has no
    /// such panel now).
    fn install(&mut self, entry: Option<PanelEntry>, window: &mut Window, cx: &mut Context<Self>) {
        console::begin(&self.plugin, &self.panel, cx);
        self.island = None;
        self._island_events = None;
        self.subscribed.clear();
        self.probing = false;
        self.show_error = false;
        self.entry = entry.clone();
        let Some(entry) = entry else {
            self.health = Health::Unavailable;
            return;
        };
        if !entry.dir.join(&entry.entry).is_file() {
            self.health = Health::Failed(
                t!(
                    "The page {entry} is not in the plugin’s folder.",
                    entry = entry.entry
                )
                .to_string(),
            );
            return;
        }
        let files = match FileScope::new(&entry.dir) {
            Ok(files) => files,
            Err(error) => {
                self.health = Health::Failed(format!("{error:#}"));
                return;
            }
        };
        let host = origin_host(&entry.plugin_id);
        let origin = lattice_webview::protocol::origin_of_host(&host);
        let config = IslandConfig {
            name: format!("plugin-panel {}", entry.plugin_id).into(),
            entry: entry.entry.clone().into(),
            bundle: Bundle::Directory(files),
            files: None,
            ground: Some(|palette| palette.panel),
            reveal_on_ready: true,
            theme: IslandTheme::Variables,
            hibernates: true,
            prewarm: false,
            replenish: false,
            sandbox: Some(Sandbox {
                host,
                policy: policy(&origin, &entry.network),
                script: Arc::from(PAGE_CLIENT),
            }),
        };
        let island = cx.new(|cx| Island::new(config, window, cx));
        self._island_events = Some(cx.subscribe_in(&island, window, Self::on_island));
        self.health = Health::Loading {
            since: std::time::Instant::now(),
        };
        self.island = Some(island);
        self.sync_island(cx);
    }

    /// The island runs while the panel is shown and the page is not failed.
    fn sync_island(&mut self, cx: &mut Context<Self>) {
        let live = self.shown && matches!(self.health, Health::Loading { .. } | Health::Running);
        if let Some(island) = &self.island {
            island.update(cx, |island, cx| island.set_active(live, cx));
        }
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        if matches!(self.health, Health::Failed(_)) {
            return;
        }
        log::warn!("plugin panel {}/{}: {message}", self.plugin, self.panel);
        console::push(&self.plugin, &self.panel, "error", &message, cx);
        self.health = Health::Failed(message);
        self.show_error = false;
        self.sync_island(cx);
        cx.notify();
    }

    /// Reload and Show error's first half: build the page again.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // From the store, not the window's list, which may be a moment old.
        let (plugin, panel) = (self.plugin.clone(), self.panel.clone());
        let fresh = crate::plugins::host(cx)
            .panels()
            .into_iter()
            .find(|entry| entry.plugin_id == plugin && entry.id == panel);
        self.install(fresh, window, cx);
        self.stamp = self
            .entry
            .as_ref()
            .filter(|e| e.folder)
            .map(|e| folder_stamp(&e.dir));
        cx.notify();
    }

    fn on_island(
        &mut self,
        island: &Entity<Island>,
        event: &IslandEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            IslandEvent::Ready => {
                if matches!(self.health, Health::Loading { .. }) {
                    self.health = Health::Running;
                }
                // Not cleared here: a page subscribes while it loads, before
                // it is ready. A rebuilt page's subscriptions are cleared
                // when it is torn down.
                cx.notify();
            }
            IslandEvent::Message { kind, payload } => match kind.as_str() {
                "panel:error" => {
                    let message = payload
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("The page raised an error while loading.")
                        .to_string();
                    self.fail(message, cx);
                }
                "panel:log" => {
                    let level = payload.get("level").and_then(Value::as_str).unwrap_or("error");
                    let message = payload.get("message").and_then(Value::as_str).unwrap_or("");
                    console::push(&self.plugin, &self.panel, level, message, cx);
                }
                "lattice:unsubscribe" => {
                    if let Some(topic) = topic_of(payload) {
                        self.subscribed.remove(&topic);
                    }
                }
                _ => {}
            },
            IslandEvent::Request { id, kind, payload } => {
                self.on_request(*id, kind, payload, island.clone(), window, cx);
            }
            IslandEvent::Hibernated => {
                self.subscribed.clear();
                if matches!(self.health, Health::Running) {
                    self.health = Health::Loading {
                        since: std::time::Instant::now(),
                    };
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The page asked for data: answered from the host's rule on a
    /// background thread, from what the app held when it asked.
    fn on_request(
        &mut self,
        id: u64,
        kind: &str,
        payload: &Value,
        island: Entity<Island>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let subscribing = kind == "lattice:subscribe";
        if kind != "lattice:read" && !subscribing {
            island.update(cx, |island, _| {
                island.respond(id, Err(format!("unknown request {kind}")))
            });
            return;
        }
        let name = payload
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let snapshot = self.snapshot(name.starts_with("project."), cx);
        let host = crate::plugins::host(cx);
        let plugin = self.plugin.clone();
        let answer = cx.background_spawn(async move { host.panel_read(&plugin, &name, &snapshot) });
        let topic = topic_of(payload);
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                if let (true, Ok(value), Some(topic)) = (subscribing, &result, topic) {
                    this.subscribed.insert(topic, Some(value.clone()));
                }
                let reply = match result {
                    Ok(value) => Ok(value),
                    Err(error) => Err(failure_json(&error).to_string()),
                };
                island.update(cx, |island, _| island.respond(id, reply));
            })
            .ok();
        })
        .detach();
    }

    /// `project` says whether the topics asked for read the project: its
    /// open document's text is copied only then.
    fn snapshot(&self, project: bool, cx: &App) -> Snapshot {
        self.shell
            .upgrade()
            .map(|shell| shell.read(cx).panel_snapshot(project, cx))
            .unwrap_or_default()
    }

    fn start_ticker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn_in(window, async move |this, cx| {
            // The first look is at once: the window's plugin list may not
            // have been read yet when a saved layout brings the panel back.
            let mut first = true;
            loop {
                if !std::mem::take(&mut first) {
                    cx.background_executor().timer(TICK).await;
                }
                let Ok(Some(look)) = this.update_in(cx, |this, _, cx| this.begin_look(cx)) else {
                    break;
                };
                let look = look.await;
                if this
                    .update_in(cx, |this, window, cx| this.apply(look, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Start one look at the plugin, off the main thread.
    fn begin_look(&mut self, cx: &mut Context<Self>) -> Option<Task<Look>> {
        if !self.shown {
            return None;
        }
        let topics: Vec<Topic> = self.subscribed.keys().copied().collect();
        let project = topics
            .iter()
            .any(|topic| matches!(topic, Topic::Context | Topic::Bibliography));
        let snapshot = self.snapshot(project, cx);
        let host: Arc<PluginHost> = crate::plugins::host(cx);
        let (plugin, panel) = (self.plugin.clone(), self.panel.clone());
        self.probe(cx);
        Some(cx.background_spawn(async move {
            let entry = host
                .panels()
                .into_iter()
                .find(|entry| entry.plugin_id == plugin && entry.id == panel);
            let stamp = entry
                .as_ref()
                .filter(|entry| entry.folder)
                .map(|entry| folder_stamp(&entry.dir));
            let page_exists = entry
                .as_ref()
                .is_some_and(|entry| entry.dir.join(&entry.entry).is_file());
            let values = topics
                .into_iter()
                .map(|topic| (topic, host.panel_read(&plugin, topic.name(), &snapshot)))
                .collect();
            Look {
                entry,
                stamp,
                page_exists,
                values,
            }
        }))
    }

    fn apply(&mut self, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = look.entry else {
            if !self.is_unavailable() {
                self.install(None, window, cx);
                cx.notify();
            }
            return;
        };
        let changed_entry = self.entry.as_ref() != Some(&entry);
        let changed_files = self.stamp.is_some() && look.stamp != self.stamp;
        self.stamp = look.stamp;
        if changed_entry && !self.is_failed() || self.is_unavailable() {
            self.install(Some(entry), window, cx);
            cx.notify();
            return;
        }
        if changed_files {
            // The writer saved a file of their own plugin: show it again.
            self.install(Some(entry), window, cx);
            cx.notify();
            return;
        }
        if !look.page_exists && !self.is_failed() {
            self.fail(t!("The plugin’s page is missing.").to_string(), cx);
            return;
        }
        if let Health::Loading { since } = self.health
            && since.elapsed() > LOAD_LIMIT
            && self
                .island
                .as_ref()
                .is_some_and(|island| matches!(island.read(cx).state(), IslandState::Loading))
        {
            self.fail(
                t!("The page did not report that it was ready.").to_string(),
                cx,
            );
            return;
        }
        if let Some(island) = self.island.clone()
            && let IslandState::Failed(error) = island.read(cx).state().clone()
        {
            self.fail(error, cx);
            return;
        }
        for (topic, result) in look.values {
            let value = match &result {
                Ok(value) => value.clone(),
                Err(error) => failure_json(error),
            };
            let Some(last) = self.subscribed.get_mut(&topic) else {
                continue;
            };
            if last.as_ref() == Some(&value) {
                continue;
            }
            *last = Some(value.clone());
            let update = match result {
                Ok(value) => json!({ "topic": topic.name(), "value": value }),
                Err(_) => json!({ "topic": topic.name(), "error": value }),
            };
            if let Some(island) = &self.island {
                island.update(cx, |island, _| island.post("lattice:topic", update));
            }
        }
    }

    /// Ask a ready page to answer a trivial script: one that never does has
    /// hung.
    fn probe(&mut self, cx: &mut Context<Self>) {
        if self.probing || !matches!(self.health, Health::Running) {
            return;
        }
        let Some(island) = self.island.clone() else {
            return;
        };
        let answer: oneshot::Receiver<String> = island.read(cx).evaluate("1", cx);
        self.probing = true;
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().timer(HANG_LIMIT);
            let answered = match futures::future::select(answer, timer).await {
                Either::Left((Ok(_), _)) => Some(true),
                // The page went away under the probe (a reload, a hibernation).
                Either::Left((Err(_), _)) => None,
                Either::Right(_) => Some(false),
            };
            this.update(cx, |this, cx| {
                this.probing = false;
                if answered == Some(false) && matches!(this.health, Health::Running) {
                    this.fail(t!("The page stopped responding.").to_string(), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn placeholder(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let palette = cx.palette().clone();
        let (title, detail, failed) = match &self.health {
            Health::Failed(error) => (t!("This panel stopped"), Some(error.clone()), true),
            _ => (t!("This panel is not available"), None, false),
        };
        let body = if failed {
            t!("The rest of Lattice is unaffected. Reload runs the page again.")
        } else {
            t!("Its plugin is off, removed or waiting for you to review what it asks for.")
        };
        div()
            .id("plugin-panel-placeholder")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .text_color(palette.text_secondary)
            .child(
                div()
                    .text_role(TextRole::Body, cx)
                    .text_color(palette.text)
                    .child(title),
            )
            .child(
                div()
                    .text_role(TextRole::Caption, cx)
                    .text_center()
                    .child(body),
            )
            .when(failed, |this| {
                this.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Button::new("plugin-panel-reload", t!("Reload")).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.reload(window, cx);
                            }),
                        ))
                        .child(
                            Button::new("plugin-panel-error", t!("Show error"))
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_error = !this.show_error;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(self.show_error, |this| {
                this.children(detail.map(|detail| {
                    div()
                        .max_w_full()
                        .p(px(8.))
                        .rounded(px(6.))
                        .bg(palette.raised)
                        .text_role(TextRole::Caption, cx)
                        .text_color(palette.danger)
                        .child(detail)
                }))
            })
            .into_any_element()
    }
}

use gpui::prelude::FluentBuilder as _;

fn topic_of(payload: &Value) -> Option<Topic> {
    payload
        .get("topic")
        .and_then(Value::as_str)
        .and_then(Topic::parse)
}

/// The panel `panel` of plugin `plugin`, if the window may show it now.
/// Read from what the window last listed, never from the plugin store, so
/// the main thread does no disk read.
pub fn plugin_entry(plugin: &str, panel: &str, cx: &mut App) -> Option<PanelEntry> {
    crate::plugins::panels(cx)
        .iter()
        .find(|entry| entry.plugin_id == plugin && entry.id == panel)
        .cloned()
}

impl Render for PluginPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette().clone();
        let (health, error) = match &self.health {
            Health::Loading { .. } => ("loading", None),
            Health::Running => ("running", None),
            Health::Failed(message) => ("failed", Some(message.as_str())),
            Health::Unavailable => ("unavailable", None),
        };
        console::set_health(&self.plugin, &self.panel, health, error, cx);
        let live = matches!(self.health, Health::Loading { .. } | Health::Running);
        let page = self.island.clone().filter(|_| live);
        div()
            .id("plugin-panel")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(palette.panel)
            .children(page)
            .when(!live, |this| this.child(self.placeholder(cx)))
    }
}

#[cfg(test)]
mod tests;
