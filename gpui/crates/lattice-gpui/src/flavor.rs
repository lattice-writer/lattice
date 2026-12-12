//! Which app this binary is, read from its bundle's identifier
//! (`scripts/gpui-bundle.mjs --flavor`):
//!
//! - **Lattice Beta** (`app.leo1oel.lattice-beta`), installed beside the
//!   Tauri Lattice: its own name, data folder (`lattice-gpui`) and release
//!   channel, which it reads only once the writer turns on Beta updates. A
//!   binary outside a bundle (a build tree, the e2e) is this one too.
//! - **Lattice** (`app.leo1oel.researchwriter`, the Tauri app's own
//!   identifier), the native Lattice, which from 0.20.0 is the only app on a
//!   Mac: the Tauri app's feed hands every Mac its archive, so the Tauri
//!   app's updater installs it in place of the Tauri app (and a Tauri copy
//!   of 0.20.0 or later installs it at launch). It has the Tauri app's name
//!   and its own feed beside the Tauri app's (`latest-native.json`), with
//!   updates always on as the Tauri app has them. Its data folder is new, so
//!   the carry-over from the Tauri app (`lattice_settings::migrate`) runs on
//!   its first launch even after Lattice Beta ran it into `lattice-gpui`,
//!   and the Tauri app's own folder (`app.leo1oel.researchwriter`) is only
//!   ever read.

use std::sync::OnceLock;

pub struct Flavor {
    /// The name the app shows for itself: its window titles, the app menu's
    /// About, Hide and Quit, the About panel, and what it says is not there
    /// yet.
    pub name: &'static str,
    /// Its folder under the user's data and cache folders.
    pub folder: &'static str,
    /// The release manifest its updater reads (`crate::updater`), asked in
    /// order: the repository's home in the lattice-writer organization, then
    /// its address before the move, which GitHub redirects only while nobody
    /// recreates it.
    pub endpoints: &'static [&'static str],
    /// Whether it is the native Lattice, installed in the Tauri app's place:
    /// its updater is always on, as the Tauri app's is; the launch that
    /// first carries the Tauri app's state over announces the update (What's
    /// new); and a launch after the Tauri app ran again (a writer who had
    /// switched back before 0.20.0) carries what changed there
    /// (`crate::settings::migrate_from_tauri`).
    pub native_lattice: bool,
}

pub const BETA: Flavor = Flavor {
    name: "Lattice Beta",
    folder: "lattice-gpui",
    // The `lattice-beta` prerelease, which only Lattice Beta builds are
    // published to; a prerelease is never GitHub's latest release, so the
    // Tauri app's feed never sees it.
    endpoints: &[
        "https://github.com/lattice-writer/lattice/releases/download/lattice-beta/latest.json",
        "https://github.com/leo1oel/lattice/releases/download/lattice-beta/latest.json",
    ],
    native_lattice: false,
};

pub const MAIN: Flavor = Flavor {
    name: "Lattice",
    folder: "app.leo1oel.lattice",
    // Its own manifest beside the Tauri app's `latest.json` in every release
    // (`plugins.updater.endpoints` in tauri.conf.json), which carries this
    // app's Mac archives; from 0.20.0 the Tauri app's feed names the same
    // archives for every Mac.
    endpoints: &[
        "https://github.com/lattice-writer/lattice/releases/latest/download/latest-native.json",
        "https://github.com/leo1oel/lattice/releases/latest/download/latest-native.json",
    ],
    native_lattice: true,
};

/// The bundle identifier this app ships as when it is Lattice itself.
const MAIN_IDENTIFIER: &str = lattice_settings::import::TAURI_BUNDLE_ID;

/// Whether the page views trace the input method's calls to the app's log
/// (`lattice_webview::ime_trace`): Lattice Beta only, and never in a
/// scripted run, whose log its assertions read.
pub fn traces_input_method(flavor: &Flavor, scripted: bool) -> bool {
    !flavor.native_lattice && !scripted
}

pub fn current() -> &'static Flavor {
    static CURRENT: OnceLock<&'static Flavor> = OnceLock::new();
    CURRENT.get_or_init(|| match bundle_identifier().as_deref() {
        Some(MAIN_IDENTIFIER) => &MAIN,
        _ => &BETA,
    })
}

#[cfg(target_os = "macos")]
fn bundle_identifier() -> Option<String> {
    use core_foundation::{bundle::CFBundle, string::CFString};
    CFBundle::main_bundle()
        .info_dictionary()
        .find(CFString::from_static_string("CFBundleIdentifier"))
        .and_then(|identifier| identifier.downcast::<CFString>())
        .map(|identifier| identifier.to_string())
}

#[cfg(not(target_os = "macos"))]
fn bundle_identifier() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unscripted_beta_traces_the_input_method() {
        assert!(traces_input_method(&BETA, false));
        assert!(!traces_input_method(&BETA, true));
        assert!(!traces_input_method(&MAIN, false));
        assert!(!traces_input_method(&MAIN, true));
    }

    #[test]
    fn lattice_has_the_tauri_apps_identifier_and_a_feed_beside_its() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../../src-tauri/tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], MAIN_IDENTIFIER);
        assert_eq!(config["productName"], MAIN.name);
        let classic: Vec<String> = config["plugins"]["updater"]["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|endpoint| {
                endpoint
                    .as_str()
                    .unwrap()
                    .replace("/latest.json", "/latest-native.json")
            })
            .collect();
        assert_eq!(classic, MAIN.endpoints);
    }

    #[test]
    fn each_feed_asks_the_new_home_before_the_old_address() {
        for flavor in [&BETA, &MAIN] {
            let [home, old] = flavor.endpoints else {
                panic!("{} has two feed addresses", flavor.name);
            };
            assert!(home.starts_with("https://github.com/lattice-writer/lattice/"));
            assert_eq!(*old, home.replace("/lattice-writer/", "/leo1oel/"));
        }
    }

    #[test]
    fn neither_app_keeps_its_data_in_the_tauri_apps_folder() {
        for flavor in [&BETA, &MAIN] {
            assert_ne!(flavor.folder, MAIN_IDENTIFIER);
        }
        assert_ne!(BETA.folder, MAIN.folder);
        assert!(
            BETA.endpoints
                .iter()
                .all(|endpoint| !endpoint.contains("/latest/download/"))
        );
    }

    #[test]
    fn a_binary_outside_a_bundle_is_lattice_beta() {
        assert_eq!(current().name, BETA.name);
    }
}
