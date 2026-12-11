//! Lattice's workspace tools, declared once, and the local MCP host that a
//! native CLI in the terminal reaches them through (lattice#1454).
//!
//! The Agent's own path to these tools is Synara's: the panel's page asks the
//! app's commands (`agent/commands.rs`) and Synara declares what the model
//! sees. A native CLI (`claude`, `codex`, `agy`) runs its own agent loop and
//! its own TUI, so it cannot be handed Synara's tool catalog; it speaks MCP
//! instead. [`tools`] is where a tool is described — its name, description,
//! input schema and what it does — and [`protocol`] serves that registry as an
//! MCP server over the Unix socket [`server`] binds, for several clients at
//! once. The stdio bridge a CLI launches (`src/bin/lattice-mcp-bridge.rs`)
//! only carries bytes between its stdin/stdout and that socket, and finds the
//! socket through the session file [`session`] writes, so one registration
//! outlives a restart.
//!
//! What a call can see is a [`world::World`]: every window, the projects in
//! each, and for the one on screen its document, caret and selections
//! ([`sheet`] reads a sheet's). Every tool takes an optional `project`;
//! [`annotations`] answers `list_annotations` from the project's file, which
//! a background tab has as much as the one on screen.
//!
//! What is *not* shared yet: Synara's tool declarations live in the fork's
//! TypeScript (`scripts/synara-runtime.json`), and this change cannot reach
//! into that pin. The three bibliography tools reuse lattice-core's
//! implementation (`agent_literature::LiteratureRequest`) rather than a
//! second copy of it, but their declarations are still written twice — once
//! in Synara's catalog and once here. `docs/guide/agent-cli.md` says so.

pub mod agents;
pub mod annotations;
pub mod discussion;
pub mod protocol;
pub mod server;
// The bridge binary includes this file as well and is the one that reads it:
// the half it uses is dead code in the app, and the app's half in the bridge.
#[allow(dead_code)]
pub mod session;
pub mod sheet;
pub mod tools;
pub mod world;

/// The name a client registers Lattice under.
pub const SERVER_NAME: &str = "lattice";
