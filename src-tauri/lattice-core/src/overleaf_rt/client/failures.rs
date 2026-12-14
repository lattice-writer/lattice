//! Why each project's newest realtime connect failed, kept until one
//! succeeds, so an upload that needs what the join would have said can name
//! the cause instead of a vague "still preparing".

use super::lock;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn failures() -> &'static Mutex<HashMap<String, String>> {
    static FAILURES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    FAILURES.get_or_init(Default::default)
}

/// The reason the last realtime connect of `project_id` failed, if it did.
pub fn last_connect_failure(project_id: &str) -> Option<String> {
    lock(failures()).get(project_id.trim()).cloned()
}

/// Keep how the newest connect of `project_id` (trimmed) ended: its failure's
/// reason, or nothing once one succeeds.
pub(super) fn record(project_id: String, failure: Option<&String>) {
    let mut failures = lock(failures());
    match failure {
        None => {
            failures.remove(&project_id);
        }
        Some(reason) => {
            failures.insert(project_id, reason.clone());
        }
    }
}
