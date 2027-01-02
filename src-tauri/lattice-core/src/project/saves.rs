//! One lock per project, held across a write of the writer's files, so a write
//! that first checks what is on disk is not overtaken by a save: the editors'
//! saves, the annotations' and the formula repair's take it. Another project's
//! saves never wait on it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

static PROJECTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
    LazyLock::new(Default::default);

/// The lock of `root`'s saves.
pub(crate) fn saves_lock(root: &Path) -> Arc<Mutex<()>> {
    let mut projects = PROJECTS.lock().unwrap_or_else(PoisonError::into_inner);
    projects.entry(root.to_path_buf()).or_default().clone()
}
