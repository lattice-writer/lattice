//! A path an `#include`, an `#import` or a call such as `image` or `json`
//! writes, as a project path.

use crate::latex::definition::{fold_case, normalize_project_path};

/// `path` as a project path, spelled as the project's own file is spelled:
/// from the writer's folder, or from the project's when it starts with `/`.
pub(super) fn resolve(path: &str, document_path: &str, project_paths: &[String]) -> Option<String> {
    let path = path.trim();
    // A URL names no file in the project, and neither does a package
    // (`@local/satz:0.2.1`): Typst reads that from its own package folder,
    // which is not the project's.
    if path.is_empty() || path.starts_with('@') || path.contains("://") {
        return None;
    }
    let joined = match path.strip_prefix('/') {
        Some(from_project) => from_project.to_string(),
        None => match document_path.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{path}"),
            None => path.to_string(),
        },
    };
    let wanted = normalize_project_path(&joined)?;
    if let Some(known) = project_paths.iter().find(|known| **known == wanted) {
        return Some(known.clone());
    }
    let folded = fold_case(&wanted);
    // A file the project does not list is still what the writer named: the
    // open goes on and says it is missing, as the LaTeX lookup does.
    project_paths
        .iter()
        .find(|known| fold_case(known) == folded)
        .cloned()
        .or(Some(wanted))
}
