//! `open_project`: the one tool that opens a project that is not open. On a
//! Mac the stdio bridge also starts Lattice for it (`lattice-mcp`
//! `bridge_launch.rs`); the folder it opens is decided there too
//! (`open_project.rs`), and `shell/mcp_host/open_project.rs` opens it.

use serde_json::{Value, json};

use lattice_mcp::tools::{Answer, HostCall, Tool};

/// The [`HostCall`] kind.
pub const KIND: &str = "open_project";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCall {
    /// A project's name, or its folder.
    pub project: String,
}

pub const TOOLS: &[Tool] = &[Tool {
    name: "open_project",
    description: "Open a project in Lattice by its name or folder, starting Lattice in \
        the background if it is not running. It opens in a new window behind the current \
        one; a project that is already open is answered without changing the screen. \
        Answers the project's name and folder once it is loaded.",
    schema: || {
        json!({
            "type": "object",
            "properties": { "project": {
                "type": "string",
                "description": "The name of an open or recent project, or the absolute \
                    path (or ~/ path) of any project folder."
            } },
            "required": ["project"]
        })
    },
    handler: open_project,
}];

fn open_project(_: &lattice_mcp::tools::World, arguments: &Value) -> Result<Answer, String> {
    let project = arguments["project"]
        .as_str()
        .filter(|project| !project.trim().is_empty())
        .ok_or("Give the project's name or its folder as `project`.")?
        .to_string();
    Ok(Answer::Host(HostCall::new(KIND, OpenCall { project })))
}
