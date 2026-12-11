//! Panels an agent builds from a chat (LATT-138, agent-builds-panels): the
//! tools `panel_create`, `panel_update` and `panel_remove`
//! (`mcp/tools/panel.rs`) write a web page into
//! `<app data>/plugins/dev/<id>/`, install it as a folder plugin, turn it on
//! as Settings › Plugins › When an agent adds a panel says, dock it and
//! answer with a picture of the window and the page's console.
//!
//! - `spec`: the folder and manifest an agent's fields make;
//! - `console`: what each panel's page said, kept for the answer;
//! - `run`: installing, consent, docking and answering.

pub mod console;
pub mod run;
pub mod spec;
