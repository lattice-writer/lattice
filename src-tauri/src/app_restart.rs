//! What restarting Lattice would stop: terminal commands, builds and agent
//! turns. The window offering a restart or a change that needs one asks
//! `restart_impact` first and warns about what is running. Terminals and
//! builds are the backend's own; an agent turn runs in a window's agent
//! panel, which reports it (`set_agent_turn_running`).

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use tauri::{State, WebviewWindow};

use crate::app_state::AppState;

#[derive(Default)]
pub struct AppRestart {
    /// Windows whose agent panel has a turn running or waiting on the writer.
    agent_turns: Mutex<HashSet<String>>,
}

impl AppRestart {
    fn set_agent_turn(&self, label: &str, running: bool) {
        let mut turns = self.agent_turns.lock().unwrap_or_else(PoisonError::into_inner);
        if running {
            turns.insert(label.to_string());
        } else {
            turns.remove(label);
        }
    }

    fn agent_turns(&self) -> usize {
        self.agent_turns.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// The window's page went away, and its agent panel with it.
    pub fn forget(&self, label: &str) {
        self.set_agent_turn(label, false);
    }
}

/// What restarting Lattice now would stop, across every window.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartImpact {
    terminal_commands: usize,
    builds: usize,
    agent_turns: usize,
}

/// The window's agent panel started or ended a turn.
#[tauri::command]
pub fn set_agent_turn_running(window: WebviewWindow, state: State<'_, AppRestart>, running: bool) {
    state.set_agent_turn(window.label(), running);
}

#[tauri::command]
pub fn restart_impact(restart: State<'_, AppRestart>, app: State<'_, AppState>) -> RestartImpact {
    RestartImpact {
        terminal_commands: app.terminals.running_commands(),
        builds: app.running_builds(),
        agent_turns: restart.agent_turns(),
    }
}

#[cfg(test)]
mod tests {
    use super::AppRestart;

    #[test]
    fn agent_turns_are_counted_per_window_until_the_page_goes() {
        let restart = AppRestart::default();
        restart.set_agent_turn("main", true);
        restart.set_agent_turn("main", true);
        restart.set_agent_turn("project-2", true);
        assert_eq!(restart.agent_turns(), 2);
        restart.set_agent_turn("project-2", false);
        restart.forget("main");
        assert_eq!(restart.agent_turns(), 0);
    }
}
