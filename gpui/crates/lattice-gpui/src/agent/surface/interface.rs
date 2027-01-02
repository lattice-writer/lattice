//! The Agent's page on Lattice itself: `interface_tool` runs one of the
//! conversation's app or panel tools (relayed by the runtime and handed here
//! by `agent-interface-tools.ts`) as the Agent. `app_map` and `app_change`
//! are the tools an outside agent has (`mcp::tools::app`), for the project
//! this panel is in, so a change lands in the same history, under the name
//! Agent. The panel tools (`panel_create`, `panel_update`, `panel_remove`)
//! answer once the panel's page has loaded (`crate::agent_panels::run`).

use gpui::Context;
use serde_json::Value;

use super::SynaraSurface;
use crate::mcp::{
    tools::{self, Answer, Native},
    world::World,
};

/// The name the history shows for a change made from the Agent's panel.
const ACTOR: &str = "Agent";

impl SynaraSurface {
    pub(super) fn interface_tool(&mut self, id: u64, args: &Value, cx: &mut Context<Self>) {
        let tool = args.get("tool").and_then(Value::as_str).unwrap_or_default();
        let arguments = args
            .get("args")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        // Both kinds answer later: a compile ends, or a panel's page loads.
        if tools::app::TOOLS.iter().any(|known| known.name == tool) {
            let tool = tool.to_string();
            let root = self.root.clone();
            cx.spawn(async move |this, cx| {
                let outcome =
                    crate::shell::mcp_host::panel_app(&tool, arguments, root, ACTOR, cx).await;
                this.update(cx, |this, cx| this.respond(id, outcome, cx))
                    .ok();
            })
            .detach();
            return;
        }
        match tools::call(&World::default(), tool, &arguments) {
            Ok(Answer::Host(call)) => match Native::of(&call) {
                Some(Native::Panel(call)) => {
                    let window = crate::shell::mcp_host::last_window(cx);
                    cx.spawn(async move |this, cx| {
                        let outcome = crate::agent_panels::run::perform(call, ACTOR, window, cx)
                            .await
                            .map(|reply| reply.into_value());
                        this.update(cx, |this, cx| this.respond(id, outcome, cx))
                            .ok();
                    })
                    .detach();
                }
                _ => self.respond(id, Err(format!("{tool} is not a tool of this panel.")), cx),
            },
            Ok(_) => self.respond(id, Err(format!("{tool} is not a tool of this panel.")), cx),
            Err(reason) => self.respond(id, Err(reason), cx),
        }
    }
}
