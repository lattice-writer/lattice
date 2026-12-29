//! Lattice's script for the Agent's Synara page (`src/agent/synara-frame.js`),
//! in every frame of the app's web views: the page is a frame of another
//! origin, which the app's own frontend cannot reach into.

pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("agent-frame")
        .js_init_script_on_all_frames(include_str!("../../src/agent/synara-frame.js"))
        .build()
}
