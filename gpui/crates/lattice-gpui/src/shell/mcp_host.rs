//! The MCP host on the window's side (lattice#1454): the window's part, and
//! the small API Settings and the e2e use.
//!
//! The registry (`crate::mcp::tools`) decides what a call means; the Unix
//! half (`runtime.rs`) gathers the [`Survey`] it is answered from and runs
//! the action it asks for, over a socket only the writer's account can reach.
//! Windows has no Unix socket, so it compiles this part and nothing behind
//! it, and Settings says the host is not there.

use std::any::Any;

use gpui::{Context, Window};

use crate::shell::{
    Shell,
    parts::{self, Part},
};

#[cfg(unix)]
mod runtime;
#[cfg(unix)]
pub use runtime::{session, set_enabled};

// Nothing behind the part on Windows: Settings draws the note about Unix
// sockets and its switch is disabled, so no setting reaches a listener.

pub(super) const PART: Part = Part {
    install,
    views: &[],
    actions: |element, _| element,
    commands: parts::no_commands,
};

/// A window that may answer a call, remembered for the app's host.
fn install(window: &mut Window, cx: &mut Context<Shell>) -> Box<dyn Any> {
    #[cfg(unix)]
    runtime::register(window, cx);
    #[cfg(not(unix))]
    let _ = (window, cx);
    Box::new(())
}
