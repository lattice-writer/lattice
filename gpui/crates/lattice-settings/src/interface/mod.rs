//! The interface config: hide or show any named place in the window and
//! recolor its regions, as one user-level file beside `settings.json`
//! (`interface.json`, schema 1) with the history of every change. The
//! window's side is `lattice-gpui`'s `interface` module; this is the model
//! and its files, free of any window.
//!
//! Two rules hold for every config, and `rules_tests` checks them:
//! a change followed by its undo leaves the config file as it was, byte for
//! byte; and Settings, the command palette and Reset interface are never
//! hidden, whatever the file names.

mod config;
mod registry;
mod state;

pub use config::{InterfaceConfig, RegionColor, SCHEMA, hex, parse_hex};
pub use registry::{
    ANCHORS, Anchor, Kind, PLUGIN_BUTTON_PREFIX, REGIONS, anchor, anchor_of_tool, is_region,
    may_hide, plugin_button_id, plugin_button_of,
};
pub use state::{
    Actor, CONFIG_FILE, Delta, Entry, HISTORY_FILE, HISTORY_LIMIT, Interface, Setting,
    color_target, hide_target,
};

#[cfg(test)]
mod rules_tests;
