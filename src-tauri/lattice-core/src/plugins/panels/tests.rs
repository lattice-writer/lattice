//! The panel broker's one rule and the listing around it.

use super::*;
use crate::plugins::{broker::tests::MemorySecrets, protocol::AppRead};
use crate::test_support::TempDir;

/// The four things a panel can ask for, as (topic, manifest line).
const THINGS: [(Topic, &str, bool); 4] = [
    (Topic::Context, "context", true),
    (Topic::Bibliography, "bibliography", true),
    (Topic::App(AppRead::BuildStatus), "build-status", false),
    (Topic::App(AppRead::AgentUsage), "agent-usage", false),
];

/// The permissions that hold exactly the topics `bits` selects.
fn permissions(bits: u8) -> Permissions {
    let mut held = Permissions::default();
    for (index, (topic, _, _)) in THINGS.iter().enumerate() {
        if bits & (1 << index) == 0 {
            continue;
        }
        match topic {
            Topic::Context => held.project_read.push(ProjectRead::Context),
            Topic::Bibliography => held.project_read.push(ProjectRead::Bibliography),
            Topic::App(read) => held.app_read.push(*read),
        }
    }
    held
}

/// The manifest's `[permissions]` lines for the topics `bits` selects.
fn manifest_permissions(bits: u8) -> String {
    let project: Vec<_> = THINGS
        .iter()
        .enumerate()
        .filter(|(i, (_, _, project))| bits & (1 << i) != 0 && *project)
        .map(|(_, (_, name, _))| format!("\"{name}\""))
        .collect();
    let app: Vec<_> = THINGS
        .iter()
        .enumerate()
        .filter(|(i, (_, _, project))| bits & (1 << i) != 0 && !*project)
        .map(|(_, (_, name, _))| format!("\"{name}\""))
        .collect();
    format!("project-read = [{}]\napp-read = [{}]", project.join(", "), app.join(", "))
}

fn bit(bits: u8, index: usize) -> bool {
    bits & (1 << index) != 0
}

/// The rule: a request succeeds exactly when the manifest declares the data
/// and the writer granted it. Every pair of declared and granted sets of the
/// four topics (16 x 16) against every topic, the answer worked out from the
/// two bit sets alone.
#[test]
fn a_request_succeeds_exactly_when_declared_and_granted() {
    for declared in 0..16u8 {
        for granted in 0..16u8 {
            for (index, (topic, _, _)) in THINGS.iter().enumerate() {
                let outcome = allowed(&permissions(declared), &permissions(granted), *topic);
                let expected_ok = bit(declared, index) && bit(granted, index);
                assert_eq!(
                    outcome.is_ok(),
                    expected_ok,
                    "declared {declared:04b} granted {granted:04b} {}",
                    topic.name()
                );
                if !expected_ok {
                    // The answer says which half was missing.
                    let missing_declared = !bit(declared, index);
                    assert_eq!(
                        matches!(outcome, Err(PanelError::NotDeclared { .. })),
                        missing_declared
                    );
                }
            }
        }
    }
}

#[test]
fn topics_have_one_name_each_and_unknown_names_are_refused() {
    for (topic, _, _) in THINGS {
        assert_eq!(Topic::parse(topic.name()), Some(topic));
    }
    for name in ["", "app.secrets", "project.files", "build-status", "PROJECT.CONTEXT"] {
        assert_eq!(Topic::parse(name), None, "{name}");
    }
}

#[test]
fn the_policy_names_only_the_granted_origins() {
    let origin = "lattice://p-0123";
    let none = policy(origin, &[]);
    assert!(none.starts_with("default-src 'none'"), "{none}");
    assert!(none.contains("connect-src lattice://p-0123;"), "{none}");
    assert!(none.contains("frame-src 'none'") && none.contains("form-action 'none'"));
    let some = policy(origin, &["https://api.example.org".into()]);
    assert!(some.contains("connect-src lattice://p-0123 https://api.example.org;"), "{some}");
    assert!(!none.contains("api.example.org"));
}

struct Data {
    root: std::path::PathBuf,
}

impl PanelData for Data {
    fn project(&self) -> Option<ProjectInput> {
        Some(ProjectInput {
            root: self.root.clone(),
            name: "Paper".into(),
            main_document: Some("main.tex".into()),
            ..Default::default()
        })
    }
    fn app(&self, read: AppRead) -> Value {
        json!({ "read": read.name() })
    }
}

/// A panel-only plugin, as a manifest.
fn plugin(permissions: &str, extra: &str) -> String {
    format!(
        "schema = 1\nid = \"dev.lattice.panel\"\nname = \"Panel\"\nversion = \"1.0.0\"\napi = 2\nlicense = \"MIT\"\nruntime = \"none\"\n\n[permissions]\n{permissions}\n\n[[panels]]\nid = \"main\"\ntitle = \"Main\"\nentry = \"panel.html\"\n\n[[titlebar]]\nid = \"open\"\nicon = \"gauge\"\ntooltip = \"Open\"\nopens = \"main\"\n{extra}"
    )
}

struct World {
    _root: TempDir,
    _project: crate::project::test_support::Fixture,
    dir: std::path::PathBuf,
    host: PluginHost,
    data: Data,
}

fn world(bits: u8) -> World {
    let root = TempDir::new("plugin-panels");
    let dir = root.join("plugin");
    root.write("plugin/panel.html", "<!doctype html><title>x</title>");
    root.write("plugin/lattice-plugin.toml", plugin(&manifest_permissions(bits), ""));
    let fixture = crate::project::test_support::Fixture::project("plugin-panels-project");
    fixture.write("refs.bib", "@book{knuth84, title = {Literate Programming}}\n");
    let project = fixture.root.clone();
    let host = PluginHost::with(
        root.join("store"),
        "node".into(),
        Vec::new(),
        Box::new(MemorySecrets::default()),
    );
    host.install_folder(&dir).unwrap();
    World { _root: root, _project: fixture, dir, host, data: Data { root: project } }
}

/// Through the host, with the grant taken when the plugin was enabled and
/// the manifest rewritten after (a plugin update): for every pair of grant
/// and manifest sets, a request succeeds exactly when the manifest declares
/// the data and the grant holds it; a manifest asking for more than the
/// grant turns the plugin off until it is reviewed, so it answers nothing.
#[cfg(target_os = "macos")]
#[test]
fn the_host_answers_only_what_is_declared_and_granted() {
    let w = world(0);
    for granted in 0..16u8 {
        std::fs::write(
            w.dir.join("lattice-plugin.toml"),
            plugin(&manifest_permissions(granted), ""),
        )
        .unwrap();
        w.host.install_folder(&w.dir).unwrap();
        w.host.set_enabled("dev.lattice.panel", true).unwrap();
        for declared in 0..16u8 {
            std::fs::write(
                w.dir.join("lattice-plugin.toml"),
                plugin(&manifest_permissions(declared), ""),
            )
            .unwrap();
            w.host.install_folder(&w.dir).unwrap();
            // Asking for more than was granted turns the plugin off.
            let running = declared & !granted == 0;
            for (index, (topic, _, _)) in THINGS.iter().enumerate() {
                let answer = w.host.panel_read("dev.lattice.panel", topic.name(), &w.data);
                let expected_ok = running && bit(declared, index);
                assert_eq!(
                    answer.is_ok(),
                    expected_ok,
                    "granted {granted:04b} declared {declared:04b} {}: {answer:?}",
                    topic.name()
                );
            }
            // Back to the granted manifest, enabled again for the next round.
            std::fs::write(
                w.dir.join("lattice-plugin.toml"),
                plugin(&manifest_permissions(granted), ""),
            )
            .unwrap();
            w.host.install_folder(&w.dir).unwrap();
            w.host.set_enabled("dev.lattice.panel", true).unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn answers_carry_the_data_and_a_page_cannot_name_other_plugins_or_topics() {
    let w = world(0b1111);
    w.host.set_enabled("dev.lattice.panel", true).unwrap();
    let get = |plugin: &str, topic: &str| w.host.panel_read(plugin, topic, &w.data);
    assert_eq!(
        get("dev.lattice.panel", "app.build-status").unwrap(),
        json!({ "read": "build-status" })
    );
    assert_eq!(
        get("dev.lattice.panel", "project.context").unwrap()["project"]["mainDocument"],
        "main.tex"
    );
    let bib = get("dev.lattice.panel", "project.bibliography").unwrap();
    let refs = bib["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "refs.bib")
        .expect("refs.bib");
    assert_eq!(refs["entries"][0]["key"], "knuth84");
    assert_eq!(get("dev.lattice.panel", "secrets/get"), Err(PanelError::UnknownTopic));
    assert_eq!(get("dev.lattice.other", "app.build-status"), Err(PanelError::Unavailable));
    // Turned off, it answers nothing.
    w.host.set_enabled("dev.lattice.panel", false).unwrap();
    assert_eq!(get("dev.lattice.panel", "app.build-status"), Err(PanelError::Unavailable));
}

#[cfg(target_os = "macos")]
#[test]
fn only_enabled_plugins_show_panels_and_buttons_and_only_those_that_can_act() {
    let w = world(0);
    assert!(w.host.panels().is_empty(), "installed but off");
    assert!(w.host.titlebar_buttons().is_empty());
    w.host.set_enabled("dev.lattice.panel", true).unwrap();
    let panels = w.host.panels();
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].id, "main");
    assert!(panels[0].folder && panels[0].network.is_empty());
    assert_eq!(w.host.titlebar_buttons()[0].button.opens.as_deref(), Some("main"));
    // A manifest that now asks for more is off until the writer reviews it.
    std::fs::write(w.dir.join("lattice-plugin.toml"), plugin("app-read = [\"build-status\"]", ""))
        .unwrap();
    w.host.install_folder(&w.dir).unwrap();
    assert!(w.host.panels().is_empty() && w.host.titlebar_buttons().is_empty());
}

/// Nothing in a project folder can add a panel: the host lists only what
/// the writer installed, whatever the open project holds.
#[cfg(target_os = "macos")]
#[test]
fn a_manifest_in_the_project_adds_no_panel() {
    let w = world(0);
    w.host.set_enabled("dev.lattice.panel", true).unwrap();
    let project_plugin = plugin("", "").replace("dev.lattice.panel", "dev.lattice.from-project");
    std::fs::write(w.data.root.join("lattice-plugin.toml"), &project_plugin).unwrap();
    std::fs::write(w.data.root.join("panel.html"), "<!doctype html>").unwrap();
    std::fs::create_dir_all(w.data.root.join(".lattice/plugins/from-project")).unwrap();
    std::fs::write(
        w.data.root.join(".lattice/plugins/from-project/lattice-plugin.toml"),
        &project_plugin,
    )
    .unwrap();
    let ids: Vec<String> = w.host.panels().into_iter().map(|p| p.plugin_id).collect();
    assert_eq!(ids, ["dev.lattice.panel"]);
    assert_eq!(w.host.titlebar_buttons().len(), 1);
    assert_eq!(
        w.host.panel_read("dev.lattice.from-project", "project.context", &w.data),
        Err(PanelError::Unavailable)
    );
}

/// The reference panel plugin in examples/plugins, as a writer would install
/// it: a level 2 manifest of one panel and one button, no process, and a page
/// that exists.
#[test]
fn the_build_status_example_is_a_valid_panel_plugin() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/build-status");
    let manifest = super::super::manifest::read(&dir).unwrap();
    assert_eq!(manifest.api, 2);
    assert_eq!(manifest.panels.len(), 1);
    assert_eq!(manifest.titlebar.len(), 1);
    assert_eq!(manifest.permissions().app_read, vec![AppRead::BuildStatus]);
    assert!(dir.join(&manifest.panels[0].entry).is_file());
}
