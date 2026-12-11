//! Intent: LATT-296 review answer on thread switches: the guard ends only when
//! the agent service names no live turn on the project. The thread and project
//! shapes are the fields of Synara's `OrchestrationShellSnapshot`.

use super::*;
use crate::test_support::TempDir;

fn snapshot(root: &Path, thread: Value) -> Value {
    json!({
        "projects": [
            {"id": "paper", "workspaceRoot": root.to_str().unwrap()},
            {"id": "other", "workspaceRoot": "/another/project"},
        ],
        "threads": [thread],
    })
}

fn thread(project: &str, session: Option<&str>, turn: Option<&str>) -> Value {
    json!({
        "id": "thread-1",
        "projectId": project,
        "worktreePath": null,
        "workingDirectory": null,
        "session": session.map(|status| json!({"status": status})),
        "latestTurn": turn.map(|state| json!({"turnId": "turn-1", "state": state})),
        "pendingBackgroundTaskCount": 0,
    })
}

#[test]
fn only_a_working_thread_of_the_project_keeps_the_guard() {
    let root = TempDir::new("live-turns");
    let live = |thread| any_live(&snapshot(&root, thread), &root);
    assert!(live(thread("paper", Some("running"), Some("running"))));
    assert!(live(thread("paper", Some("starting"), None)));
    // The turn finished but the session still works through its tail.
    assert!(live(thread("paper", Some("running"), Some("completed"))));
    assert!(live(thread("paper", None, Some("running"))));
    assert!(!live(thread("paper", Some("ready"), Some("completed"))));
    // A turn left "running" by a provider that died cannot write any more.
    assert!(!live(thread("paper", Some("error"), Some("running"))));
    assert!(!live(thread("other", Some("running"), Some("running"))));
    assert!(!any_live(&json!({"projects": [], "threads": []}), &root));

    let mut waiting = thread("paper", Some("ready"), Some("completed"));
    waiting["pendingBackgroundTaskCount"] = json!(1);
    assert!(live(waiting));
    // A thread another project holds that works in this folder.
    let mut here = thread("other", Some("running"), Some("running"));
    here["workingDirectory"] = json!(root.to_str().unwrap());
    assert!(live(here));
}

#[test]
fn a_service_that_is_not_running_has_no_live_turn() {
    assert_eq!(SynaraRuntime::default().has_live_turn(Path::new("/paper")), Ok(false));
}

/// Against a built Synara at the pinned revision: set `LATTICE_SYNARA_ORIGIN`
/// and `LATTICE_SYNARA_TOKEN` to a service started for the purpose.
#[test]
#[ignore = "needs a running agent service"]
fn the_pinned_service_answers_the_shell_snapshot() {
    let origin = std::env::var("LATTICE_SYNARA_ORIGIN").unwrap();
    let token = std::env::var("LATTICE_SYNARA_TOKEN").unwrap();
    let snapshot = shell_snapshot(&origin, &token).unwrap();
    println!("{snapshot}");
    assert!(snapshot["threads"].is_array() && snapshot["projects"].is_array(), "{snapshot}");
}
