//! The real bridge inside a scratch app, with a scratch `HOME`: what
//! `open_project` reads to find the app and its MCP switch.
#![cfg(target_os = "macos")]

use std::{
    io::Write as _,
    os::unix::fs::PermissionsExt as _,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

/// The captain's rule: with the MCP switch off no call starts Lattice, and
/// the answer says where to turn it on. The switch on is asked too, so that
/// reading the wrong file or key cannot pass as "off". The plan's rule with
/// it: each request gets exactly one answer. Calls with the switch off leave
/// it off, and the calling agent's provider key is not handed to the app.
#[test]
fn the_bridge_reads_the_apps_own_switch_before_it_starts_anything() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().canonicalize().unwrap();
    let contents = home.join("Lattice Beta.app/Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    std::fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>app.leo1oel.lattice-beta</string>
<key>CFBundleExecutable</key><string>Lattice Beta</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
<key>LSArchitecturePriority</key><array><string>arm64</string><string>x86_64</string></array>
</dict></plist>
"#,
    )
    .unwrap();
    // An app that writes down its environment and quits, should the bridge
    // start it.
    let started = home.join("started");
    let app = contents.join("MacOS/Lattice Beta");
    let writes = format!(
        "#!/bin/sh\n/usr/bin/env > '{0}.part' && /bin/mv '{0}.part' '{0}'\n",
        started.display()
    );
    std::fs::write(&app, writes).unwrap();
    std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bridge = contents.join("MacOS/lattice-mcp-bridge");
    std::fs::copy(env!("CARGO_BIN_EXE_lattice-mcp-bridge"), &bridge).unwrap();
    let data = home.join("Library/Application Support/lattice-gpui");
    std::fs::create_dir_all(&data).unwrap();

    // Two calls on one stdio session, and every line it writes back.
    let call = |switch: bool| {
        std::fs::write(data.join("settings.json"), format!(r#"{{"mcpHost":{switch}}}"#)).unwrap();
        let mut running = Command::new(&bridge)
            .env("HOME", &home)
            // An agent's own key, which must not become the app's.
            .env("ANTHROPIC_API_KEY", "not-a-real-key")
            .env_remove("LATTICE_MCP_SESSION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = running.stdin.take().unwrap();
        for id in [1, 2] {
            let request = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": "open_project", "arguments": { "project": "x" } },
            });
            writeln!(stdin, "{request}").unwrap();
        }
        drop(stdin);
        let said = running.wait_with_output().unwrap();
        let answers: Vec<Value> = String::from_utf8(said.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let ids: Vec<&Value> = answers.iter().map(|answer| &answer["id"]).collect();
        assert_eq!(ids, [1, 2], "{answers:?}");
        answers.iter().map(Value::to_string).collect::<Vec<_>>()
    };

    for off in call(false) {
        assert!(off.contains("MCP host is off, so it was not started"), "{off}");
        assert!(off.contains("Settings › Agent › MCP"), "{off}");
    }
    assert!(!started.exists(), "the app was started with the switch off");
    let left = std::fs::read_to_string(data.join("settings.json")).unwrap();

    for on in call(true) {
        assert!(on.contains("Lattice was started"), "{on}");
    }
    let environment = std::fs::read_to_string(&started).expect("the scratch app was started");
    // One assertion, so that a failure shows both.
    assert_eq!(
        (left.as_str(), environment.contains("ANTHROPIC_API_KEY")),
        (r#"{"mcpHost":false}"#, false),
        "the settings left by calls with the switch off; whether the app got the caller's key"
    );
}
