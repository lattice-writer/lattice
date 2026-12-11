use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// A scratch account: a home, a folder of commands, and the stable link.
struct Scratch {
    dir: tempfile::TempDir,
    env: Env,
}

fn scratch() -> Scratch {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let bridge = dir.path().join("data/bin").join(BRIDGE);
    let env = Env {
        home: home.clone(),
        path: vec![bin],
        app_dirs: vec![dir.path().join("Applications")],
        claude_dir: None,
        codex_home: None,
        bridge,
    };
    Scratch { dir, env }
}

fn script(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A `claude` that keeps its servers in `$HOME/.claude.json` the way the
/// real one does for `--scope user`, and logs each call.
fn fake_claude(scratch: &Scratch) {
    script(
        &scratch.env.path[0],
        "claude",
        r#"echo "$@" >> "$HOME/calls"
case "$2" in
add) printf '{"mcpServers":{"lattice":{"type":"stdio","command":"%s","args":[]}}}' "$7" > "$HOME/.claude.json";;
remove) printf '{"mcpServers":{}}' > "$HOME/.claude.json";;
esac"#,
    );
}

fn calls(scratch: &Scratch) -> usize {
    fs::read_to_string(scratch.env.home.join("calls")).map_or(0, |text| text.lines().count())
}

// The plan's done criteria: Connect registers at user scope, a second Connect
// changes nothing and runs nothing, and Remove takes it back out.
#[test]
fn an_agents_own_command_connects_once_and_removes() {
    let scratch = scratch();
    fake_claude(&scratch);
    let claude = find("claude").unwrap();
    assert!(claude.found(&scratch.env));
    assert_eq!(claude.status(&scratch.env), Status::NotConnected);
    claude.connect(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::Connected);
    assert_eq!(calls(&scratch), 1);
    let first = fs::read(scratch.env.home.join(".claude.json")).unwrap();
    claude.connect(&scratch.env).unwrap();
    assert_eq!(calls(&scratch), 1, "connecting twice ran the command again");
    assert_eq!(fs::read(scratch.env.home.join(".claude.json")).unwrap(), first);
    claude.remove(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::NotConnected);
    claude.remove(&scratch.env).unwrap();
    assert_eq!(calls(&scratch), 2, "removing what is not there ran the command");
    let line = fs::read_to_string(scratch.env.home.join("calls")).unwrap();
    assert!(line.starts_with("mcp add --scope user lattice -- "), "{line}");
}

// A registration an older Lattice made, naming a path inside the app, is
// shown as pointing elsewhere and replaced by Connect.
#[test]
fn a_registration_pointing_elsewhere_is_replaced() {
    let scratch = scratch();
    fake_claude(&scratch);
    fs::write(
        scratch.env.home.join(".claude.json"),
        r#"{"mcpServers":{"lattice":{"command":"/Applications/Lattice.app/Contents/MacOS/lattice-mcp-bridge"}}}"#,
    )
    .unwrap();
    let claude = find("claude").unwrap();
    assert!(matches!(claude.status(&scratch.env), Status::Elsewhere(_)));
    claude.connect(&scratch.env).unwrap();
    assert_eq!(claude.status(&scratch.env), Status::Connected);
}

// A command that fails says why and leaves the agent unconnected.
#[test]
fn a_failing_command_is_reported() {
    let scratch = scratch();
    script(&scratch.env.path[0], "codex", "echo 'no such option' >&2; exit 2");
    let error = find("codex").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("no such option"), "{error}");
}

#[test]
fn an_agent_that_is_not_installed_is_not_found() {
    let scratch = scratch();
    assert!(!find("claude").unwrap().found(&scratch.env));
    fs::create_dir_all(scratch.dir.path().join("Applications/Cursor.app")).unwrap();
    assert!(find("cursor").unwrap().found(&scratch.env));
    assert!(!find("zed").unwrap().found(&scratch.env));
}

// A config-file agent: its other settings, comments included, are untouched,
// a copy of the file is left beside it, and Remove gives the file back.
#[test]
fn a_config_file_agent_is_edited_in_place_and_restored() {
    let scratch = scratch();
    let zed = find("zed").unwrap();
    let path = scratch.env.home.join(".config/zed/settings.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "// Zed settings\n{\n  \"theme\": \"One Dark\", // mine\n  \"context_servers\": {\n    \"other\": { \"command\": \"x\" }\n  }\n}\n";
    fs::write(&path, original).unwrap();
    assert!(zed.found(&scratch.env));
    zed.connect(&scratch.env).unwrap();
    let connected = fs::read_to_string(&path).unwrap();
    assert!(connected.contains("// mine") && connected.contains("// Zed settings"));
    assert!(connected.contains(&*scratch.env.bridge.to_string_lossy()));
    assert_eq!(
        fs::read_to_string(path.with_file_name("settings.json.lattice-backup")).unwrap(),
        original
    );
    zed.connect(&scratch.env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), connected);
    zed.remove(&scratch.env).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

// Zed's file with something the editor cannot read is refused, not rewritten.
#[test]
fn a_config_file_that_cannot_be_read_is_left_alone() {
    let scratch = scratch();
    let path = scratch.env.home.join(".kiro/settings/mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ \"mcpServers\": [").unwrap();
    let error = find("kiro").unwrap().connect(&scratch.env).unwrap_err();
    assert!(error.contains("can't be edited safely"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ \"mcpServers\": [");
}

#[test]
fn a_missing_config_file_is_created_with_its_folders() {
    let scratch = scratch();
    fs::create_dir_all(scratch.env.home.join(".cursor")).unwrap();
    let cursor = find("cursor").unwrap();
    cursor.connect(&scratch.env).unwrap();
    assert_eq!(cursor.status(&scratch.env), Status::Connected);
    cursor.remove(&scratch.env).unwrap();
    assert_eq!(cursor.status(&scratch.env), Status::NotConnected);
}

// The link is repointed when the app moves, and left alone when it did not.
#[test]
fn the_link_follows_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a/bridge"), dir.path().join("b/bridge"));
    for bridge in [&first, &second] {
        fs::create_dir_all(bridge.parent().unwrap()).unwrap();
        fs::write(bridge, "").unwrap();
    }
    let data = dir.path().join("data");
    repoint(&data, &first).unwrap();
    assert_eq!(fs::read_link(link_path(&data)).unwrap(), first);
    repoint(&data, &second).unwrap();
    assert_eq!(fs::read_link(link_path(&data)).unwrap(), second);
    assert_eq!(
        data_folder_for(&second, dir.path()),
        None,
        "a data folder is found only under a known app folder name"
    );
    let known = dir.path().join(DATA_FOLDERS[0]);
    repoint(&known, &second).unwrap();
    assert_eq!(data_folder_for(&second, dir.path()), Some(known));
}
