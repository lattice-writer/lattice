//! Lattice's workspace tools, declared once, and the local MCP host that a
//! native CLI in the terminal reaches them through (lattice#1454).
//!
//! The Agent's own path to these tools is Synara's: the panel's page asks the
//! app's commands (`agent/commands.rs`) and Synara declares what the model
//! sees. A native CLI (`claude`, `codex`, `agy`) runs its own agent loop and
//! its own TUI, so it cannot be handed Synara's tool catalog; it speaks MCP
//! instead. [`tools`] is where a tool is described — its name, description,
//! input schema and what it does — and [`protocol`] serves that registry as an
//! MCP server over the Unix socket [`server`] binds. The stdio bridge a CLI
//! launches (`src/bin/lattice-mcp-bridge.rs`) only carries bytes between its
//! stdin/stdout and that socket.
//!
//! What is *not* shared yet: Synara's tool declarations live in the fork's
//! TypeScript (`scripts/synara-runtime.json`), and this change cannot reach
//! into that pin. The three bibliography tools reuse lattice-core's
//! implementation (`agent_literature::LiteratureRequest`) rather than a
//! second copy of it, but their declarations are still written twice — once
//! in Synara's catalog and once here. `docs/guide/agent-cli.md` says so.

pub mod protocol;
pub mod server;
pub mod tools;

/// The name a client registers Lattice under.
pub const SERVER_NAME: &str = "lattice";
