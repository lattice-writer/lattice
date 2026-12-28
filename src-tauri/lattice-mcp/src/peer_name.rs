//! The name of the computer at an address, for the list of connected programs.
//! Tailscale knows its computers by the names their owners gave them, and an
//! address on a tailnet often has no name in DNS. Elsewhere there is no name,
//! and the address is shown.

use std::{
    io::Read as _,
    net::IpAddr,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;

/// Where Tailscale's command is. An app opened from the Dock has a `PATH`
/// without Homebrew, so each is named.
const TAILSCALE: [&str; 4] = [
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/local/bin/tailscale",
    "/usr/bin/tailscale",
];

const PATIENCE: Duration = Duration::from_secs(3);

/// Blocks for up to [`PATIENCE`], so never on a window's thread.
pub fn machine_name(address: IpAddr) -> Option<String> {
    let program = TAILSCALE.iter().find(|program| std::path::Path::new(program).exists())?;
    let mut child = Command::new(program)
        .args(["whois", "--json", &address.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    // Read beside the wait: an answer longer than the pipe holds would
    // otherwise keep the command from ending.
    let read = std::thread::spawn(move || {
        let mut said = Vec::new();
        out.read_to_end(&mut said).ok().map(|_| said)
    });
    let asked = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if asked.elapsed() >= PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    name_in(&read.join().ok()??)
}

/// The computer's name in `tailscale whois --json`: what its owner calls it,
/// else its name on the tailnet.
fn name_in(whois: &[u8]) -> Option<String> {
    let whois: Value = serde_json::from_slice(whois).ok()?;
    let node = &whois["Node"];
    [&node["Hostinfo"]["Hostname"], &node["ComputedName"]]
        .into_iter()
        .filter_map(Value::as_str)
        .map(|name| name.chars().filter(|c| !c.is_control()).take(48).collect::<String>())
        .find(|name| !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    // LATT-959: a connection says which computer it came from. The reply is
    // the shape `tailscale whois --json` gives, trimmed to the fields read.
    #[test]
    fn a_computer_is_named_as_its_owner_named_it() {
        let whois = br#"{"Node":{"Name":"studio.example.ts.net.","ComputedName":"studio",
            "Hostinfo":{"OS":"macOS","Hostname":"Ana's Mac mini"}},"UserProfile":{}}"#;
        assert_eq!(name_in(whois).as_deref(), Some("Ana's Mac mini"));
        let bare = br#"{"Node":{"ComputedName":"studio","Hostinfo":{}}}"#;
        assert_eq!(name_in(bare).as_deref(), Some("studio"));
        assert_eq!(name_in(b"peer not found"), None);
    }
}
