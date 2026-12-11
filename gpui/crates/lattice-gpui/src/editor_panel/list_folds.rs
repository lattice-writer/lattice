//! The list items a Markdown file's visual editor has folded (the arrow-less
//! bullet click or ⌘. in `list-folds.ts` in the engine), kept across launches
//! and never in the file: per project, by the file's project-relative path, a
//! list of folded items, each named by a signature (its first line of text,
//! a hash of its ancestors' text and its place among items with the same
//! two). Which item of the open text takes which entry is the page's to
//! decide, and an entry no item matches is dropped there; the host keeps the
//! list the page last handed over (`md:list-folds`) and gives it back when
//! the file opens (`doc:open`'s `listFolds`).
//!
//! The file touched last is kept newest, as many files as [`MAX_FILES`] per
//! project and as many projects as [`MAX_ROOTS`]; a file deleted from a
//! project still on disk is forgotten when the folds are next read in. A
//! rename or move, of the file or a folder holding it, carries its folds to
//! the new path, as the editors' places go (`place_memory.rs`).
//!
//! The item a file is zoomed into (`list-zoom.ts`, ⌘]) is kept the same way,
//! in the same file: a signature of that one item beside the folds, written
//! as the bare list of folds while a file is not zoomed.
//!
//! One JSON file in the app's state directory (`markdown-list-folds.json`),
//! beside the table widths, written 250 ms after the last change or as an
//! editor closes or the app quits; a scripted run keeps them in memory unless
//! `LATTICE_GPUI_STATE_DIR` names a directory.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::place_memory::{state_dir, write_json};

/// How many files' folds a project keeps.
pub const MAX_FILES: usize = 200;
/// How many projects' folds are kept.
pub const MAX_ROOTS: usize = 64;
/// How many folded items a file keeps (the page's `MAX_FOLDS`).
const MAX_FOLDS: usize = 2000;
/// The most characters of an item's first line a signature keeps.
const MAX_TEXT_CHARS: usize = 200;
/// The longest ancestors' hash kept, in bytes.
const MAX_HASH: usize = 32;

const WRITE_AFTER: Duration = Duration::from_millis(250);

/// One folded item and what names it: its first line's text, a hash of its
/// ancestors' text, and which of the items sharing both it is, in reading
/// order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedFold {
    pub text: String,
    pub ancestors: String,
    pub n: u32,
}

impl SavedFold {
    fn valid(&self) -> bool {
        self.text.chars().count() <= MAX_TEXT_CHARS && self.ancestors.len() <= MAX_HASH
    }
}

/// What a file keeps: its folded items and the item it is zoomed into. A
/// file not zoomed is written as the bare list of folds.
#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    folds: Vec<SavedFold>,
    zoom: Option<SavedFold>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    Folds(Vec<SavedFold>),
    Zoomed {
        folds: Vec<SavedFold>,
        zoom: Option<SavedFold>,
    },
}

impl Serialize for Kept {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.zoom {
            None => self.folds.serialize(serializer),
            Some(zoom) => Stored::Zoomed {
                folds: self.folds.clone(),
                zoom: Some(zoom.clone()),
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Kept {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Folds(folds) => Kept { folds, zoom: None },
            Stored::Zoomed { folds, zoom } => Kept { folds, zoom },
        })
    }
}

/// Every project's files' folded items, by project-relative path, the most
/// recent last at both levels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListFolds(IndexMap<PathBuf, IndexMap<String, Kept>>);

impl ListFolds {
    pub fn of(&self, root: &Path, file: &str) -> Option<&[SavedFold]> {
        self.0
            .get(root)?
            .get(file)
            .map(|kept| kept.folds.as_slice())
    }

    /// The item `file` is zoomed into.
    pub fn zoom_of(&self, root: &Path, file: &str) -> Option<&SavedFold> {
        self.0.get(root)?.get(file)?.zoom.as_ref()
    }

    /// Keep `folds` as `file`'s (none forgets the file); the file and its
    /// project become the newest, and the oldest go past [`MAX_FILES`] and
    /// [`MAX_ROOTS`]. An entry that is not a fold is left out on
    /// its own, and past [`MAX_FOLDS`] the first entries go. Whether
    /// anything changed.
    pub fn set(&mut self, root: &Path, file: &str, folds: Vec<SavedFold>) -> bool {
        let zoom = self.zoom_of(root, file).cloned();
        self.set_state(root, file, folds, zoom)
    }

    /// [`Self::set`] with the item the file is zoomed into (none when it is
    /// not zoomed); a file with neither is forgotten.
    pub fn set_state(
        &mut self,
        root: &Path,
        file: &str,
        mut folds: Vec<SavedFold>,
        zoom: Option<SavedFold>,
    ) -> bool {
        folds.retain(SavedFold::valid);
        let zoom = zoom.filter(SavedFold::valid);
        if folds.len() > MAX_FOLDS {
            folds.drain(..folds.len() - MAX_FOLDS);
        }
        let mut files = self.0.shift_remove(root).unwrap_or_default();
        let before = files.shift_remove(file);
        let kept = Kept { folds, zoom };
        let empty = kept.folds.is_empty() && kept.zoom.is_none();
        let changed = before.as_ref() != Some(&kept) && !(before.is_none() && empty);
        if !empty {
            files.insert(file.to_string(), kept);
        }
        while files.len() > MAX_FILES {
            files.shift_remove_index(0);
        }
        if !files.is_empty() {
            self.0.insert(root.to_path_buf(), files);
        }
        while self.0.len() > MAX_ROOTS {
            self.0.shift_remove_index(0);
        }
        changed
    }

    /// Files of `root` were renamed or moved, each to where `moved` says it
    /// went (`None` for one that stayed): their folds go with them, as
    /// recent as they were, over any left at the new path. Whether anything
    /// changed.
    pub fn remap(&mut self, root: &Path, moved: impl Fn(&str) -> Option<String>) -> bool {
        let Some(files) = self.0.get_mut(root) else {
            return false;
        };
        let moves: Vec<_> = files.keys().map(|file| moved(file)).collect();
        if moves.iter().all(Option::is_none) {
            return false;
        }
        let arrived: HashSet<String> = moves.iter().flatten().cloned().collect();
        *files = std::mem::take(files)
            .into_iter()
            .zip(moves)
            .filter_map(|((file, folds), to)| match to {
                Some(to) => Some((to, folds)),
                None => (!arrived.contains(&file)).then_some((file, folds)),
            })
            .collect();
        true
    }

    /// Forget the files `exists` says are gone, in the projects
    /// `root_exists` says are there (a project on a drive not mounted keeps
    /// its own). Whether anything changed.
    pub fn prune(
        &mut self,
        root_exists: impl Fn(&Path) -> bool,
        exists: impl Fn(&Path, &str) -> bool,
    ) -> bool {
        let mut changed = false;
        for (root, files) in &mut self.0 {
            if !root_exists(root) {
                continue;
            }
            let before = files.len();
            files.retain(|file, _| exists(root, file));
            changed |= files.len() != before;
        }
        self.0.retain(|_, files| !files.is_empty());
        changed
    }
}

struct Store {
    file: Option<PathBuf>,
    folds: ListFolds,
    unwritten: bool,
    changes: u64,
}

fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        let file = state_dir().map(|dir| dir.join("markdown-list-folds.json"));
        let mut folds: ListFolds = file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let unwritten = folds.prune(Path::is_dir, |root, file| root.join(file).is_file());
        Mutex::new(Store {
            file,
            folds,
            unwritten,
            changes: 0,
        })
    })
}

/// `file`'s folded items as the page reads them.
pub fn page_folds(root: &Path, file: &str) -> Value {
    store()
        .lock()
        .ok()
        .and_then(|store| store.folds.of(root, file).map(|folds| json!(folds)))
        .unwrap_or_else(|| json!([]))
}

/// The item `file` is zoomed into as the page reads it (`null` when none).
pub fn page_zoom(root: &Path, file: &str) -> Value {
    store()
        .lock()
        .ok()
        .and_then(|store| store.folds.zoom_of(root, file).map(|zoom| json!(zoom)))
        .unwrap_or(Value::Null)
}

/// The page's `md:list-folds`: `{ folds, zoom }`, the file's whole list and
/// the item it is zoomed into (`null` for none; a payload without the key
/// leaves the zoom as it was).
pub fn page_changed(root: &Path, file: &str, payload: &Value, cx: &mut gpui::App) {
    let folds = payload
        .get("folds")
        .and_then(|folds| serde_json::from_value::<Vec<SavedFold>>(folds.clone()).ok());
    let zoom = payload
        .get("zoom")
        .map(|zoom| serde_json::from_value::<Option<SavedFold>>(zoom.clone()).ok());
    match (folds, zoom) {
        (Some(folds), Some(Some(zoom))) => update(|all| all.set_state(root, file, folds, zoom), cx),
        (Some(folds), None) => update(|all| all.set(root, file, folds), cx),
        (None, Some(Some(zoom))) => update(
            |all| {
                let folds = all.of(root, file).unwrap_or_default().to_vec();
                all.set_state(root, file, folds, zoom)
            },
            cx,
        ),
        _ => {}
    }
}

/// Files of `root` were renamed or moved (see [`ListFolds::remap`]).
pub fn paths_moved(root: &Path, moved: impl Fn(&str) -> Option<String>, cx: &mut gpui::App) {
    update(|all| all.remap(root, moved), cx);
}

fn update(change: impl FnOnce(&mut ListFolds) -> bool, cx: &mut gpui::App) {
    let Ok(mut store) = store().lock() else {
        return;
    };
    if !change(&mut store.folds) {
        return;
    }
    store.unwritten = true;
    store.changes += 1;
    let change = store.changes;
    drop(store);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(WRITE_AFTER).await;
        if self::store()
            .lock()
            .is_ok_and(|store| store.changes == change)
        {
            flush();
        }
    })
    .detach();
}

/// Write the folds now, when they changed since they were last written.
pub fn flush() {
    let Ok(mut store) = store().lock() else {
        return;
    };
    if !std::mem::take(&mut store.unwritten) {
        return;
    }
    if let Some(file) = store.file.clone()
        && let Err(error) = write_json(&file, &store.folds)
    {
        log::warn!("could not save the Markdown lists' folds: {error:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(text: &str, n: u32) -> SavedFold {
        SavedFold {
            text: text.to_string(),
            ancestors: "00000000".to_string(),
            n,
        }
    }

    #[test]
    fn a_files_list_is_kept_as_handed_over_forgotten_when_empty_and_read_back_from_json() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        let list = vec![fold("Plan", 0), fold("Plan", 1)];
        assert!(all.set(root, "notes.md", list.clone()));
        assert!(
            !all.set(root, "notes.md", list.clone()),
            "the same list changes nothing"
        );
        assert_eq!(all.of(root, "notes.md"), Some(list.as_slice()));
        let json = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<ListFolds>(&json).unwrap(), all);
        assert!(all.set(root, "notes.md", Vec::new()));
        assert_eq!(all.of(root, "notes.md"), None);
        assert!(!all.set(root, "other.md", Vec::new()), "nothing to forget");
    }

    #[test]
    fn the_item_a_file_is_zoomed_into_is_kept_beside_its_folds_and_read_back_from_json() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        let zoom = fold("Plan", 1);
        assert!(all.set_state(root, "notes.md", Vec::new(), Some(zoom.clone())));
        assert_eq!(all.zoom_of(root, "notes.md"), Some(&zoom));
        assert!(
            all.set(root, "notes.md", vec![fold("Plan", 0)]),
            "a new list of folds"
        );
        assert_eq!(all.zoom_of(root, "notes.md"), Some(&zoom), "the zoom stays");
        let json = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<ListFolds>(&json).unwrap(), all);
        assert!(all.set_state(root, "notes.md", Vec::new(), None));
        assert_eq!(all.of(root, "notes.md"), None, "nothing kept, forgotten");
    }

    #[test]
    fn a_file_not_zoomed_is_written_as_the_bare_list_of_folds() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        all.set(root, "a.md", vec![fold("Plan", 0)]);
        let json: Value = serde_json::to_value(&all).unwrap();
        assert!(json["/p"]["a.md"].is_array());
        let old = r#"{"/p":{"a.md":[{"text":"Plan","ancestors":"00000000","n":0}]}}"#;
        assert_eq!(serde_json::from_str::<ListFolds>(old).unwrap(), all);
    }

    #[test]
    fn a_signature_longer_than_the_page_writes_is_left_out_on_its_own() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        let good = fold("Plan", 0);
        let long = fold(&"字".repeat(MAX_TEXT_CHARS + 1), 0);
        all.set(root, "a.md", vec![long, good.clone()]);
        assert_eq!(all.of(root, "a.md"), Some([good].as_slice()));
        let exact = fold(&"字".repeat(MAX_TEXT_CHARS), 0);
        all.set(root, "b.md", vec![exact.clone()]);
        assert_eq!(all.of(root, "b.md"), Some([exact].as_slice()));
    }

    #[test]
    fn past_the_cap_a_files_first_folds_go() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        let many: Vec<_> = (0..MAX_FOLDS as u32 + 2).map(|n| fold("x", n)).collect();
        all.set(root, "c.md", many.clone());
        assert_eq!(all.of(root, "c.md"), Some(&many[2..]));
    }

    #[test]
    fn the_file_and_the_project_touched_longest_ago_go_first() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        for file in 0..MAX_FILES {
            all.set(root, &format!("{file}.md"), vec![fold("a", 0)]);
        }
        all.set(root, "0.md", vec![fold("b", 0)]);
        all.set(root, "new.md", vec![fold("a", 0)]);
        assert!(all.of(root, "0.md").is_some(), "touched again, kept");
        assert_eq!(all.of(root, "1.md"), None);
        for project in 0..MAX_ROOTS {
            all.set(
                &PathBuf::from(format!("/r{project}")),
                "a.md",
                vec![fold("a", 0)],
            );
        }
        assert_eq!(all.of(root, "0.md"), None, "the oldest project went");
    }

    #[test]
    fn a_renamed_files_folds_follow_it() {
        let root = Path::new("/p");
        let mut all = ListFolds::default();
        let moved = vec![fold("Plan", 0)];
        all.set(root, "notes/a.md", moved.clone());
        all.set(root, "parts/notes/a.md", vec![fold("Old", 0)]);
        assert!(all.remap(root, |file| {
            file.strip_prefix("notes/")
                .map(|rest| format!("parts/notes/{rest}"))
        }));
        assert_eq!(all.of(root, "parts/notes/a.md"), Some(moved.as_slice()));
        assert_eq!(all.of(root, "notes/a.md"), None);
        assert!(!all.remap(root, |_| None));
    }

    #[test]
    fn deleted_files_are_forgotten_but_not_a_missing_projects() {
        let mut all = ListFolds::default();
        all.set(Path::new("/here"), "kept.md", vec![fold("a", 0)]);
        all.set(Path::new("/here"), "gone.md", vec![fold("a", 0)]);
        all.set(Path::new("/unmounted"), "a.md", vec![fold("a", 0)]);
        assert!(all.prune(
            |root| root == Path::new("/here"),
            |_, file| file == "kept.md"
        ));
        assert_eq!(all.of(Path::new("/here"), "gone.md"), None);
        assert!(all.of(Path::new("/unmounted"), "a.md").is_some());
    }
}
