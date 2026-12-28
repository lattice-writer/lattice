//! The real bridge inside a scratch app, with a scratch `HOME`: what
//! `open_project` reads to find the app and its MCP switch.
#![cfg(target_os = "macos")]

use std::{os::unix::fs::PermissionsExt as _, process::Command};

/// The captain's rule: with the MCP switch off no call starts Lattice, and
/// the answer says where to turn it on. The switch on is asked too, so that
/// reading the wrong file or key cannot pass as "off".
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
</dict></plist>
"#,
    )
    .unwrap();
    // An app that leaves a mark and quits, should the bridge start it.
    let started = home.join("started");
    let app = contents.join("MacOS/Lattice Beta");
    std::fs::write(&app, format!("#!/bin/sh\ntouch '{}'\n", started.display())).unwrap();
    std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bridge = contents.join("MacOS/lattice-mcp-bridge");
    std::fs::copy(env!("CARGO_BIN_EXE_lattice-mcp-bridge"), &bridge).unwrap();
    let data = home.join("Library/Application Support/lattice-gpui");
    std::fs::create_dir_all(&data).unwrap();

    let call = |switch: bool| {
        std::fs::write(data.join("settings.json"), format!(r#"{{"mcpHost":{switch}}}"#)).unwrap();
        let answer = Command::new(&bridge)
            .args(["call", "open_project", r#"{"project":"x"}"#])
            .env("HOME", &home)
            .env_remove("LATTICE_MCP_SESSION")
            .output()
            .unwrap();
        assert!(!answer.status.success(), "{answer:?}");
        String::from_utf8_lossy(&answer.stderr).into_owned()
    };

    let off = call(false);
    assert!(off.contains("MCP host is off, so it was not started"), "{off}");
    assert!(off.contains("Settings › Agent › MCP"), "{off}");
    assert!(!started.exists(), "the app was started with the switch off");

    let on = call(true);
    assert!(
        on.contains("Lattice was started") || on.contains("Lattice could not be started"),
        "{on}"
    );
}
