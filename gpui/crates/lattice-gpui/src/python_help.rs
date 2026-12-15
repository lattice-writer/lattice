//! Python code help in the project window: the `ty` language server, which
//! interpreter it reads packages from, and what the status bar says of both.
//!
//! One server runs per project window. It starts when the first `.py` file
//! opens and stops with the project (`LspHost`). Which interpreter it reads
//! follows the Run button (`lattice_core::python_env`): the writer's own
//! choice, kept in the app's settings by project folder, else a uv project's
//! environment, `.venv`, `venv`, or the login shell's `python3`.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Task};
use lattice_core::{
    commands::{PAPER_TOOLS_MISSING, python_server_launch},
    python_env::login_shell_python_environment,
    python_env::{PythonEnv, Search, discover, pick},
};
use lattice_editor::lsp::{
    document::Docs,
    host::{LaunchError, LspHost, Server, Settings},
};
use serde_json::{Value, json};

/// The file types the server reads.
pub fn is_python_path(path: &str) -> bool {
    path.ends_with(".py") || path.ends_with(".pyi")
}

struct PythonServer;

impl Server for PythonServer {
    fn name(&self) -> &'static str {
        "ty"
    }

    fn language_id(&self) -> &'static str {
        "python"
    }

    fn launch(&self) -> Result<lattice_core::commands::ServerLaunch, LaunchError> {
        python_server_launch(&login_shell_python_environment()).map_err(|error| {
            if error == PAPER_TOOLS_MISSING {
                LaunchError::Missing(error)
            } else {
                LaunchError::Failed(error)
            }
        })
    }

    fn options(&self, settings: &Settings) -> Value {
        match &settings.python {
            Some(python) => json!({
                "configuration": { "environment": { "python": python } }
            }),
            None => json!({}),
        }
    }
}

pub struct PythonChanged;

pub struct PythonProject {
    root: PathBuf,
    host: Entity<LspHost>,
    envs: Vec<PythonEnv>,
    current: Option<PythonEnv>,
    _looking: Option<Task<()>>,
}

impl EventEmitter<PythonChanged> for PythonProject {}

impl PythonProject {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let host = cx.new(|cx| LspHost::new(root.clone(), Arc::new(PythonServer), cx));
        let mut this = Self {
            root,
            host,
            envs: Vec::new(),
            current: None,
            _looking: None,
        };
        // What the project folder alone shows costs a few file reads, so the
        // server never starts with no interpreter when the project has one.
        this.settle(
            discover(&Search {
                root: this.root.clone(),
                ..Search::default()
            }),
            cx,
        );
        this.look(cx);
        this
    }

    pub fn host(&self) -> &Entity<LspHost> {
        &self.host
    }

    pub fn environments(&self) -> &[PythonEnv] {
        &self.envs
    }

    pub fn current(&self) -> Option<&PythonEnv> {
        self.current.as_ref()
    }

    /// Look for every environment again, including the ones outside the
    /// project that only the login shell's variables point to.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let looking = cx.background_spawn(async move {
            let login = login_shell_python_environment();
            discover(&Search {
                root,
                login_path: login.get("PATH").cloned(),
                home: std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from),
                conda_prefix: login.get("CONDA_PREFIX").map(PathBuf::from),
            })
        });
        self._looking = Some(cx.spawn(async move |this, cx| {
            let found = looking.await;
            this.update(cx, |this, cx| this.settle(found, cx)).ok();
        }));
    }

    fn settle(&mut self, found: Vec<PythonEnv>, cx: &mut Context<Self>) {
        let chosen = crate::settings::get(cx)
            .python_environment(&self.root.to_string_lossy())
            .map(PathBuf::from);
        let current = pick(&found, chosen.as_deref()).cloned();
        let changed = current != self.current || found != self.envs;
        self.envs = found;
        self.current = current;
        let python = self.current.as_ref().map(|env| env.python.clone());
        self.host.update(cx, |host, cx| host.set_python(python, cx));
        if changed {
            cx.emit(PythonChanged);
            cx.notify();
        }
    }

    /// The writer chose `python` for this project.
    pub fn choose(&mut self, python: PathBuf, cx: &mut Context<Self>) {
        let root = self.root.to_string_lossy().into_owned();
        crate::settings::update(cx, |settings| {
            settings.set_python_environment(&root, Some(python.to_string_lossy().into_owned()))
        });
        let found = self.envs.clone();
        self.settle(found, cx);
    }

    /// Turn the help on or off with the setting.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.host
            .update(cx, |host, cx| host.set_enabled(enabled, cx));
    }
}

/// Markdown in the app's own look, for the hover and signature cards.
pub fn docs() -> Docs {
    Rc::new(|markdown: &str, cx: &mut App| {
        let blocks = crate::plugins::markdown::parse(markdown);
        crate::plugins::markdown::render("python-help-docs", &blocks, cx)
    })
}
